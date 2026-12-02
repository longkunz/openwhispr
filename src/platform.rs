use std::{
    cell::Cell,
    io,
    os::windows::ffi::OsStrExt,
    ptr,
    time::{Duration, Instant},
};

use eframe::egui::{Context, ViewportId};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    Foundation::{GlobalFree, HGLOBAL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT},
    System::{
        DataExchange::{
            CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
            GetClipboardOwner, GetClipboardSequenceNumber, OpenClipboard, SetClipboardData,
        },
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
        Registry::{
            HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW,
            RegSetKeyValueW,
        },
    },
    UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
            KEYEVENTF_UNICODE, SendInput, VK_CONTROL, VK_LBUTTON, VK_LWIN, VK_MBUTTON, VK_MENU,
            VK_RBUTTON, VK_RWIN, VK_SHIFT, VK_V,
        },
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass, ShellExecuteW},
        WindowsAndMessaging::{
            GUITHREADINFO, GWL_EXSTYLE, GetCursorPos, GetForegroundWindow, GetGUIThreadInfo,
            GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, MA_NOACTIVATE,
            MB_ICONERROR, MessageBoxW, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
            SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, WA_INACTIVE, WM_ACTIVATE,
            WM_LBUTTONDOWN, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_NCDESTROY, WS_EX_NOACTIVATE,
        },
    },
};

const UNICODE_TEXT: u32 = 13;
const WM_MOUSELEAVE: u32 = 0x02A3;
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "OpenWhisprRust";
const RESTORE_DELAY: Duration = Duration::from_millis(500);
const MAX_CLIPBOARD_BYTES: usize = 32 * 1024 * 1024;
pub const CLIPBOARD_BUSY: &str = "Bộ nhớ tạm đang được ứng dụng khác sử dụng.";

pub fn icon() -> eframe::egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon-48.png"))
        .expect("Tài nguyên biểu tượng OpenWhispr không hợp lệ")
}

pub fn window_handle(window: &impl HasWindowHandle) -> HWND {
    match window.window_handle().map(|handle| handle.as_raw()) {
        Ok(RawWindowHandle::Win32(handle)) => handle.hwnd.get() as HWND,
        _ => ptr::null_mut(),
    }
}

pub struct WindowDrag {
    cursor: POINT,
    window: RECT,
}

impl WindowDrag {
    pub fn begin(hwnd: HWND, movement: eframe::egui::Vec2) -> Option<Self> {
        let mut cursor = POINT::default();
        let mut window = RECT::default();
        // SAFETY: Both outputs point to initialized structures on this UI thread.
        if unsafe { GetCursorPos(&mut cursor) == 0 || GetWindowRect(hwnd, &mut window) == 0 } {
            return None;
        }
        cursor.x -= movement.x.round() as i32;
        cursor.y -= movement.y.round() as i32;
        Some(Self { cursor, window })
    }

    pub fn move_window(&self, hwnd: HWND) -> Option<eframe::egui::Pos2> {
        let mut cursor = POINT::default();
        // SAFETY: The output pointer lives through the call. Moving the live root HWND
        // with SWP_NOACTIVATE keeps the keyboard in the external editor.
        unsafe {
            if GetCursorPos(&mut cursor) == 0 {
                return None;
            }
            let x = self.window.left + cursor.x - self.cursor.x;
            let y = self.window.top + cursor.y - self.cursor.y;
            (SetWindowPos(
                hwnd,
                ptr::null_mut(),
                x,
                y,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
            ) != 0)
                .then(|| eframe::egui::pos2(x as f32, y as f32))
        }
    }
}

pub struct OverlayInput {
    hwnd: HWND,
    pointer: Box<PointerTarget>,
}

#[derive(Default)]
struct PointerTarget {
    previous: Cell<Option<PasteTarget>>,
    hovered: Cell<Option<PasteTarget>>,
    pressed: Cell<Option<(PasteTarget, HWND)>>,
}

impl OverlayInput {
    pub fn new(hwnd: HWND) -> Self {
        let pointer = Box::<PointerTarget>::default();
        let id = ptr::from_ref(pointer.as_ref()) as usize;
        // SAFETY: This viewport belongs to this UI thread. The boxed callback state lives
        // until the subclass is removed.
        unsafe {
            if !hwnd.is_null() {
                let styles = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, styles | WS_EX_NOACTIVATE as isize);
                SetWindowSubclass(hwnd, Some(overlay_proc), id, id);
            }
        }
        Self { hwnd, pointer }
    }

    pub fn clicked_target(&self) -> Option<PasteTarget> {
        if let Some((target, displaced_by)) = self.pointer.pressed.take() {
            if !displaced_by.is_null() {
                target.restore_from_window(displaced_by);
            }
            Some(target)
        } else {
            PasteTarget::foreground()
        }
    }
}

impl Drop for OverlayInput {
    fn drop(&mut self) {
        // SAFETY: Removal occurs on the UI thread before the callback state is freed.
        unsafe {
            RemoveWindowSubclass(
                self.hwnd,
                Some(overlay_proc),
                ptr::from_ref(self.pointer.as_ref()) as usize,
            );
        }
    }
}

unsafe extern "system" fn overlay_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: OverlayInput registers this pointer and owns it until removal.
    let pointer = unsafe { &*(data as *const PointerTarget) };
    match message {
        WM_MOUSEACTIVATE => {
            if let Some(target) = PasteTarget::foreground() {
                pointer.hovered.set(Some(target));
            }
            return MA_NOACTIVATE as LRESULT;
        }
        WM_ACTIVATE => {
            let previous = if wparam as u16 == WA_INACTIVE as u16 {
                None
            } else {
                PasteTarget::from_window(lparam as HWND)
            };
            pointer.previous.set(previous);
        }
        WM_MOUSEMOVE => pointer.hovered.set(PasteTarget::foreground()),
        WM_MOUSELEAVE => pointer.hovered.set(None),
        WM_LBUTTONDOWN => {
            let previous = pointer.previous.take();
            let hovered = pointer.hovered.take();
            // SAFETY: The process output is valid for this call.
            let (foreground, process) = unsafe {
                let foreground = GetForegroundWindow();
                let mut process = 0;
                GetWindowThreadProcessId(foreground, &mut process);
                (foreground, process)
            };
            let pressed = if process == std::process::id() {
                // A click can activate our settings window before the pill receives it.
                // Retain the external target observed during this pointer interaction.
                previous.or(hovered).map(|target| (target, foreground))
            } else {
                PasteTarget::from_window(foreground).map(|target| (target, ptr::null_mut()))
            };
            pointer.pressed.set(pressed);
        }
        WM_NCDESTROY => {
            // SAFETY: This is the registered window and subclass ID.
            unsafe { RemoveWindowSubclass(hwnd, Some(overlay_proc), id) };
        }
        _ => {}
    }
    // SAFETY: Forward the unhandled message within the subclass chain.
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

#[derive(Clone, Copy)]
pub struct PasteTarget {
    window: HWND,
    focus: HWND,
    process: u32,
    thread: u32,
    has_caret: bool,
}

impl PasteTarget {
    pub fn foreground() -> Option<Self> {
        // SAFETY: GetForegroundWindow has no parameters.
        Self::from_window(unsafe { GetForegroundWindow() })
    }

    fn from_window(window: HWND) -> Option<Self> {
        let mut process = 0;
        // SAFETY: The output pointer is valid for this call.
        let thread = unsafe { GetWindowThreadProcessId(window, &mut process) };
        if thread == 0 || process == 0 || process == std::process::id() {
            return None;
        }
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: info is initialized with its structure size and valid for the call.
        let focus =
            if unsafe { GetGUIThreadInfo(thread, &mut info) } != 0 && info.hwndActive == window {
                info.hwndFocus
            } else {
                ptr::null_mut()
            };
        Some(Self {
            window,
            focus,
            process,
            thread,
            has_caret: !focus.is_null() && info.hwndCaret == focus,
        })
    }

    pub fn has_native_caret(self) -> bool {
        self.has_caret
    }

    pub fn identity(self) -> (usize, usize, u32, u32) {
        (
            self.window as usize,
            self.focus as usize,
            self.process,
            self.thread,
        )
    }

    pub fn is_foreground(self) -> bool {
        Self::foreground().is_some_and(|current| {
            current.window == self.window
                && current.process == self.process
                && current.thread == self.thread
                && (self.focus.is_null() || current.focus == self.focus)
        })
    }

    fn restore_from_window(self, own_window: HWND) -> bool {
        // SAFETY: Only return focus when our own window has it and the original
        // window still belongs to the same thread and process.
        unsafe {
            if !own_window.is_null() && GetForegroundWindow() == own_window {
                let mut process = 0;
                let thread = GetWindowThreadProcessId(self.window, &mut process);
                if process == self.process && thread == self.thread {
                    SetForegroundWindow(self.window);
                }
            }
        }
        self.is_foreground()
    }
}

pub fn modifiers_held() -> bool {
    [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN]
        .into_iter()
        .any(key_held)
}

pub fn key_held(key: u16) -> bool {
    // SAFETY: This queries the current state of a virtual key.
    unsafe { GetAsyncKeyState(i32::from(key)) < 0 }
}

pub fn mouse_button_held() -> bool {
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON]
        .into_iter()
        .any(key_held)
}

pub fn cursor_in_window(hwnd: HWND) -> Option<bool> {
    let mut cursor = POINT::default();
    let mut window = RECT::default();
    // SAFETY: Both output pointers are valid for these Win32 calls.
    unsafe {
        if GetCursorPos(&mut cursor) == 0 || GetWindowRect(hwnd, &mut window) == 0 {
            return None;
        }
    }
    Some(
        (window.left..window.right).contains(&cursor.x)
            && (window.top..window.bottom).contains(&cursor.y),
    )
}

fn ctrl_v() -> bool {
    fn input(key: u16, flags: u32) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: key,
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        }
    }
    let inputs = [
        input(VK_CONTROL, 0),
        input(VK_V, 0),
        input(VK_V, KEYEVENTF_KEYUP),
        input(VK_CONTROL, KEYEVENTF_KEYUP),
    ];
    send_input(&inputs)
}

fn type_unicode(text: &str) -> bool {
    let inputs: Vec<_> = text
        .encode_utf16()
        .flat_map(|code_unit| {
            [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP].map(|flags| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wScan: code_unit,
                        dwFlags: flags,
                        ..Default::default()
                    },
                },
            })
        })
        .collect();
    send_input(&inputs)
}

fn send_input(inputs: &[INPUT]) -> bool {
    // SAFETY: SendInput reads this slice of initialized INPUT structures synchronously.
    unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            size_of::<INPUT>() as i32,
        ) == inputs.len() as u32
    }
}

pub fn cue(recording: bool) {
    let wave: &[u8] = if recording {
        include_bytes!("../assets/dictation-start.wav")
    } else {
        include_bytes!("../assets/dictation-stop.wav")
    };
    // SAFETY: The in-memory WAV has static lifetime, including during async playback.
    unsafe {
        PlaySoundW(
            wave.as_ptr().cast(),
            ptr::null_mut(),
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        )
    };
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn show_startup_error(error: &impl std::fmt::Display) {
    let message = format!("Không mở được cửa sổ OpenWhispr.\n\nChi tiết kỹ thuật\n{error}");
    eprintln!("{message}");
    // SAFETY: The dialog reads these NUL-terminated strings during the call.
    unsafe {
        MessageBoxW(
            ptr::null_mut(),
            wide(&message).as_ptr(),
            wide("OpenWhispr").as_ptr(),
            MB_ICONERROR,
        );
    }
}

pub fn microphone_privacy() {
    let uri = wide("ms-settings:privacy-microphone");
    // SAFETY: All strings are NUL-terminated and live through the call.
    unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            ptr::null(),
            uri.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        );
    }
}

pub fn starts_at_login() -> bool {
    let mut bytes = 0u32;
    // SAFETY: The registry path and value are NUL-terminated. No data buffer is requested.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(RUN_KEY).as_ptr(),
            wide(RUN_VALUE).as_ptr(),
            RRF_RT_REG_SZ,
            ptr::null_mut(),
            ptr::null_mut(),
            &mut bytes,
        ) == 0
    }
}

pub fn set_start_at_login(enabled: bool) -> io::Result<()> {
    let executable = std::env::current_exe()?;
    let command: Vec<u16> = std::iter::once(u16::from(b'"'))
        .chain(executable.as_os_str().encode_wide())
        .chain("\" --background".encode_utf16())
        .chain([0])
        .collect();
    let key = wide(RUN_KEY);
    let name = wide(RUN_VALUE);
    // SAFETY: The registry path, value name and executable command are NUL-terminated.
    let status = unsafe {
        if enabled {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                command.as_ptr().cast(),
                (2 * command.len()) as u32,
            )
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr())
        }
    };
    if status == 0 || (!enabled && status == 2) {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status as i32))
    }
}

struct OpenClipboardGuard;

impl OpenClipboardGuard {
    fn open(hwnd: HWND) -> Result<Self, &'static str> {
        // SAFETY: The caller supplies our live window handle. Drop closes the clipboard.
        if unsafe { OpenClipboard(hwnd) } == 0 {
            return Err(CLIPBOARD_BUSY);
        }
        Ok(Self)
    }

    fn snapshot(&self) -> Result<Vec<(u32, Vec<u8>)>, &'static str> {
        // These standard formats use HGLOBAL. Windows can regenerate bitmap and
        // ANSI formats when a DIB and Unicode text are restored.
        const MEMORY_FORMATS: &[u32] = &[1, 4, 5, 6, 7, 8, 10, 11, 12, 13, 15, 16, 17];
        let mut data = Vec::new();
        let mut format = 0;
        let mut total = 0;
        let mut bitmap = false;
        loop {
            // SAFETY: This guard owns the system clipboard for the duration of enumeration.
            format = unsafe { EnumClipboardFormats(format) };
            if format == 0 {
                break;
            }
            if format == 2 || format == 9 {
                bitmap = true;
                continue;
            }
            if !MEMORY_FORMATS.contains(&format) && !(0xc000..=0xffff).contains(&format) {
                return Err("Không thể bảo toàn định dạng hiện có trong bộ nhớ tạm.");
            }
            // SAFETY: Clipboard data belongs to the system and is copied before we close it.
            let bytes = unsafe {
                let handle = GetClipboardData(format);
                let size = GlobalSize(handle);
                if size == 0 || size > MAX_CLIPBOARD_BYTES - total {
                    return Err("Không thể sao lưu dữ liệu hiện có trong bộ nhớ tạm.");
                }
                let raw = GlobalLock(handle).cast::<u8>();
                if raw.is_null() {
                    return Err("Không đọc được dữ liệu hiện có trong bộ nhớ tạm.");
                }
                let bytes = std::slice::from_raw_parts(raw, size).to_vec();
                GlobalUnlock(handle);
                bytes
            };
            total += bytes.len();
            data.push((format, bytes));
        }
        if bitmap && !data.iter().any(|(format, _)| *format == 8 || *format == 17) {
            return Err("Không thể bảo toàn hình ảnh hiện có trong bộ nhớ tạm.");
        }
        Ok(data)
    }

    fn replace(&self, data: &[(u32, Vec<u8>)]) -> Result<(), &'static str> {
        let handles: Vec<_> = data
            .iter()
            .map(|(format, bytes)| ClipboardMemory::new(bytes).map(|memory| (*format, memory)))
            .collect::<Result<_, _>>()?;
        // SAFETY: Our window currently owns the open clipboard. Successful SetClipboardData
        // calls transfer ownership, so those handles are disarmed.
        unsafe {
            if EmptyClipboard() == 0 {
                return Err("Không thể cập nhật bộ nhớ tạm.");
            }
            for (format, mut memory) in handles {
                if SetClipboardData(format, memory.0).is_null() {
                    return Err("Không thể ghi dữ liệu vào bộ nhớ tạm.");
                }
                memory.0 = ptr::null_mut();
            }
            Ok(())
        }
    }
}

impl Drop for OpenClipboardGuard {
    fn drop(&mut self) {
        // SAFETY: Each guard follows a successful OpenClipboard call on this thread.
        unsafe { CloseClipboard() };
    }
}

struct ClipboardMemory(HGLOBAL);

impl ClipboardMemory {
    fn new(bytes: &[u8]) -> Result<Self, &'static str> {
        // SAFETY: We allocate and lock exactly bytes.len() writable bytes and unlock before use.
        unsafe {
            let memory = Self(GlobalAlloc(GMEM_MOVEABLE, bytes.len()));
            if memory.0.is_null() {
                return Err("Không đủ bộ nhớ để cập nhật bộ nhớ tạm.");
            }
            let dest = GlobalLock(memory.0).cast::<u8>();
            if dest.is_null() {
                return Err("Không thể cập nhật bộ nhớ tạm.");
            }
            ptr::copy_nonoverlapping(bytes.as_ptr(), dest, bytes.len());
            GlobalUnlock(memory.0);
            Ok(memory)
        }
    }
}

impl Drop for ClipboardMemory {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Ownership has not transferred to the clipboard.
            unsafe { GlobalFree(self.0) };
        }
    }
}

pub struct Clipboard {
    hwnd: HWND,
    pending: Option<Restore>,
}

#[derive(Default)]
pub struct CopyResult {
    pub pasted: bool,
    pub clipboard_sequence: Option<u32>,
}

struct Restore {
    original: Vec<(u32, Vec<u8>)>,
    sequence: u32,
    due: Instant,
}

impl Clipboard {
    pub fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            pending: None,
        }
    }

    pub fn copy(
        &mut self,
        text: &str,
        target: Option<PasteTarget>,
        keep: bool,
    ) -> Result<CopyResult, &'static str> {
        if !self.restore(true)? {
            return Err(CLIPBOARD_BUSY);
        }
        let paste =
            !modifiers_held() && target.is_some_and(|target| target.restore_from_window(self.hwnd));
        if !paste && !keep {
            return Ok(CopyResult::default());
        }

        let clipboard = OpenClipboardGuard::open(self.hwnd)?;
        let original = if paste && !keep {
            match clipboard.snapshot() {
                Ok(original) => Some(original),
                Err(error) => {
                    drop(clipboard);
                    return if target.is_some_and(PasteTarget::is_foreground)
                        && !modifiers_held()
                        && type_unicode(text)
                    {
                        Ok(CopyResult {
                            pasted: true,
                            clipboard_sequence: None,
                        })
                    } else {
                        Err(error)
                    };
                }
            }
        } else {
            None
        };
        let text = wide(text).into_iter().flat_map(u16::to_le_bytes).collect();
        clipboard.replace(&[(UNICODE_TEXT, text)])?;
        drop(clipboard);
        // SAFETY: Read the published clipboard owner and sequence after closing the
        // write transaction. Some clipboard backends commit the change at that point.
        let (own_clipboard, sequence) = unsafe {
            (
                GetClipboardOwner() == self.hwnd,
                GetClipboardSequenceNumber(),
            )
        };
        let pasted = own_clipboard
            && paste
            && target.is_some_and(PasteTarget::is_foreground)
            && !modifiers_held()
            && ctrl_v();

        if own_clipboard && let Some(original) = original {
            self.pending = Some(Restore {
                original,
                sequence,
                due: Instant::now()
                    + if pasted {
                        RESTORE_DELAY
                    } else {
                        Duration::ZERO
                    },
            });
        }
        Ok(CopyResult {
            pasted,
            clipboard_sequence: (keep && own_clipboard).then_some(sequence),
        })
    }

    pub fn owns_sequence(&self, sequence: u32) -> bool {
        // SAFETY: These Win32 calls query ownership and do not read clipboard contents.
        unsafe { GetClipboardOwner() == self.hwnd && GetClipboardSequenceNumber() == sequence }
    }

    pub fn paste_copied(&self, target: PasteTarget, sequence: u32) -> bool {
        target.is_foreground()
            && !modifiers_held()
            && !mouse_button_held()
            && self.owns_sequence(sequence)
            && ctrl_v()
    }

    pub fn restoring(&self) -> bool {
        self.pending.is_some()
    }

    pub fn poll(&mut self, ctx: &Context) {
        let Some(pending) = &self.pending else { return };
        let remaining = pending.due.saturating_duration_since(Instant::now());
        if !remaining.is_zero() {
            ctx.request_repaint_after_for(remaining, ViewportId::ROOT);
            return;
        }
        if self.restore(false).is_ok_and(|done| !done) {
            ctx.request_repaint_after_for(Duration::from_millis(50), ViewportId::ROOT);
        }
    }

    fn restore(&mut self, force: bool) -> Result<bool, &'static str> {
        let Some(pending) = &self.pending else {
            return Ok(true);
        };
        if !force && Instant::now() < pending.due {
            return Ok(false);
        }
        // SAFETY: This returns a counter and doesn't read clipboard data.
        if unsafe { GetClipboardSequenceNumber() } != pending.sequence {
            self.pending = None;
            return Ok(true);
        }
        let Ok(clipboard) = OpenClipboardGuard::open(self.hwnd) else {
            return Ok(false);
        };
        let pending = self.pending.take().expect("Clipboard restore pending");
        // SAFETY: Recheck under the clipboard lock to avoid overwriting a new copy.
        if unsafe { GetClipboardSequenceNumber() } == pending.sequence {
            clipboard.replace(&pending.original)?;
        }
        Ok(true)
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        let _ = self.restore(true);
    }
}

pub fn work_area(hwnd: HWND, pixels_per_point: f32) -> Option<eframe::egui::Rect> {
    use eframe::egui::{Rect, pos2};
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: info is an initialized MONITORINFO with its required size.
    let success =
        unsafe { GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info) };
    (success != 0).then(|| {
        Rect::from_min_max(
            pos2(info.rcWork.left as f32, info.rcWork.top as f32) / pixels_per_point,
            pos2(info.rcWork.right as f32, info.rcWork.bottom as f32) / pixels_per_point,
        )
    })
}
