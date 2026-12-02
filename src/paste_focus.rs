use std::{
    sync::mpsc::{self, Receiver, SyncSender, TryRecvError},
    thread,
    time::{Duration, Instant},
};

use windows::Win32::{
    Foundation::HWND,
    System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    },
    UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationTextEditPattern,
        IUIAutomationValuePattern, UIA_EditControlTypeId, UIA_TextEditPatternId,
        UIA_ValuePatternId,
    },
};

use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::IsWindowEnabled,
    WindowsAndMessaging::{ES_PASSWORD, ES_READONLY, GWL_STYLE, GetWindowLongPtrW},
};

use crate::platform::PasteTarget;

const CHECK_INTERVAL: Duration = Duration::from_millis(150);
type FocusIdentity = (usize, usize, u32, u32);
type CheckRequest = (FocusIdentity, SyncSender<bool>);

#[derive(Default)]
pub struct PasteDestination {
    confirmed: Option<PasteTarget>,
    check: Option<(PasteTarget, Receiver<bool>)>,
    retry_after: Option<Instant>,
}

impl PasteDestination {
    pub fn capture(&mut self, target: Option<PasteTarget>, checker: &mut TextInputChecker) {
        self.resolve_check();
        if self.confirmed.is_none()
            && let Some(target) = target
        {
            if target.has_native_caret() {
                self.confirmed = Some(target);
                self.check = None;
            } else {
                self.request_check(target, checker);
            }
        }
    }

    pub fn focused(&mut self, checker: &mut TextInputChecker) -> Option<PasteTarget> {
        let verified = self.resolve_check();
        let current = PasteTarget::foreground()?;
        if self.confirmed.is_some_and(|target| !target.is_foreground()) {
            return None;
        }
        if current.has_native_caret() || verified == Some(current.identity()) {
            self.confirmed = Some(current);
            return Some(current);
        }
        self.request_check(current, checker);
        None
    }

    fn resolve_check(&mut self) -> Option<FocusIdentity> {
        let (candidate, response) = self.check.as_ref()?;
        let result = match response.try_recv() {
            Ok(editable) => editable.then_some(*candidate),
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => None,
        };
        self.check = None;
        let verified = result?;
        self.confirmed.get_or_insert(verified);
        Some(verified.identity())
    }

    fn request_check(&mut self, target: PasteTarget, checker: &mut TextInputChecker) {
        let now = Instant::now();
        if self.check.is_some() || self.retry_after.is_some_and(|retry| now < retry) {
            return;
        }
        self.retry_after = Some(now + CHECK_INTERVAL);
        self.check = checker
            .request(target.identity())
            .map(|response| (target, response));
    }
}

#[derive(Default)]
pub struct TextInputChecker {
    requests: Option<SyncSender<CheckRequest>>,
}

impl TextInputChecker {
    fn request(&mut self, identity: FocusIdentity) -> Option<Receiver<bool>> {
        if self.requests.is_none() {
            let (send, receive) = mpsc::sync_channel(1);
            // UI Automation can wait for another application. Keep it off the UI thread
            // and cap the queue at a single request while the provider is busy.
            thread::Builder::new()
                .name("kiem-tra-o-nhap".into())
                .spawn(move || check_inputs(receive))
                .ok()?;
            self.requests = Some(send);
        }
        let (reply, response) = mpsc::sync_channel(1);
        self.requests.as_ref()?.try_send((identity, reply)).ok()?;
        Some(response)
    }
}

fn check_inputs(requests: Receiver<CheckRequest>) {
    // SAFETY: COM is initialized on this dedicated worker and uninitialized after its objects drop.
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return;
        }
        if let Ok(automation) =
            CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
        {
            while let Ok((identity, response)) = requests.recv() {
                let editable = focused_identity() == Some(identity)
                    && automation_reports_editable(&automation, identity)
                    && focused_identity() == Some(identity);
                let _ = response.send(editable);
            }
        }
        CoUninitialize();
    }
}

fn focused_identity() -> Option<FocusIdentity> {
    PasteTarget::foreground().map(PasteTarget::identity)
}

fn automation_reports_editable(automation: &IUIAutomation, identity: FocusIdentity) -> bool {
    // SAFETY: The worker owns the COM interface on its initialized thread. The
    // native handle came from GetGUIThreadInfo and is checked again after this call.
    unsafe {
        if let Ok(element) = automation.GetFocusedElement()
            && element
                .CurrentHasKeyboardFocus()
                .is_ok_and(|value| value.as_bool())
        {
            return element
                .CurrentIsEnabled()
                .is_ok_and(|value| value.as_bool())
                && element
                    .CurrentIsPassword()
                    .is_ok_and(|value| !value.as_bool())
                && element_is_editable(&element);
        }

        // Some providers expose the native edit control through its focused HWND
        // even when the global focused-element query only returns the host.
        let (_, focused_handle, _, _) = identity;
        let focus = focused_handle as windows_sys::Win32::Foundation::HWND;
        if focus.is_null()
            || IsWindowEnabled(focus) == 0
            || GetWindowLongPtrW(focus, GWL_STYLE) & (ES_PASSWORD | ES_READONLY) as isize != 0
        {
            return false;
        }
        automation
            .ElementFromHandle(HWND(focus))
            .is_ok_and(|element| {
                element
                    .CurrentControlType()
                    .is_ok_and(|kind| kind == UIA_EditControlTypeId)
                    && !element
                        .CurrentIsPassword()
                        .is_ok_and(|value| value.as_bool())
                    && element_is_editable(&element)
            })
    }
}

fn element_is_editable(element: &IUIAutomationElement) -> bool {
    // SAFETY: The element is used on the COM worker on which it was obtained.
    unsafe {
        if let Ok(value) =
            element.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
        {
            return value
                .CurrentIsReadOnly()
                .is_ok_and(|value| !value.as_bool());
        }
        element
            .GetCurrentPatternAs::<IUIAutomationTextEditPattern>(UIA_TextEditPatternId)
            .is_ok()
            || element
                .CurrentControlType()
                .is_ok_and(|kind| kind == UIA_EditControlTypeId)
    }
}
