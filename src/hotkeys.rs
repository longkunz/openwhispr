use std::{cell::RefCell, collections::HashSet, ptr, sync::mpsc::Sender};

use eframe::egui::{Context, Event as EgEvent, Key, ViewportId};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::{VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT},
    WindowsAndMessaging::{
        CallNextHookEx, HHOOK, KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLKHF_UP, SetWindowsHookExW,
        UnhookWindowsHookEx, WH_KEYBOARD_LL,
    },
};

use crate::platform;

const MODIFIERS: [&str; 4] = ["Ctrl", "Alt", "Shift", "Super"];
pub const MAX_KEYS: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shortcut {
    Standard(HotKey),
    Modifiers(u8),
}

impl Shortcut {
    fn parse(text: &str) -> Result<Self, String> {
        if let Ok(key) = text.parse::<HotKey>() {
            return Ok(Self::Standard(key));
        }
        let mut mask: u8 = 0;
        for part in text.split('+') {
            let index = match part.trim().to_ascii_lowercase().as_str() {
                "ctrl" | "control" => 0,
                "alt" | "option" => 1,
                "shift" => 2,
                "win" | "super" | "meta" => 3,
                _ => return Err("Tổ hợp phím chưa hợp lệ.".into()),
            };
            mask |= 1 << index;
        }
        if mask.count_ones() < 2 {
            return Err("Hãy nhấn một tổ hợp có ít nhất hai phím bổ trợ.".into());
        }
        Ok(Self::Modifiers(mask))
    }

    pub fn id(self) -> u32 {
        match self {
            Self::Standard(key) => key.id(),
            Self::Modifiers(mask) => u32::MAX - u32::from(mask),
        }
    }
}

pub fn shortcuts(value: &str) -> Result<Vec<Shortcut>, String> {
    let keys: Vec<_> = value
        .split(',')
        .map(|text| Shortcut::parse(text.trim()))
        .collect::<Result<_, _>>()?;
    if keys.len() > MAX_KEYS {
        return Err("Chỉ có thể lưu tối đa 5 tổ hợp phím.".into());
    }
    let mut ids = HashSet::new();
    if keys.iter().any(|key| !ids.insert(key.id())) {
        return Err("Tổ hợp phím này đã có trong danh sách.".into());
    }
    Ok(keys)
}

pub fn display(value: &str) -> String {
    value
        .trim()
        .replace("Super", "Win")
        .replace("Control", "Ctrl")
        .replace('+', " + ")
}

pub struct Event {
    pub id: u32,
    pub pressed: bool,
}

struct HookState {
    chords: Vec<u8>,
    down: [bool; 8],
    active: Option<u8>,
    blocked: bool,
    send: Sender<Event>,
    ctx: Context,
}

thread_local! {
    static STATE: RefCell<Option<HookState>> = const { RefCell::new(None) };
}

unsafe extern "system" fn modifier_hook(code: i32, wparam: usize, lparam: isize) -> isize {
    if code == 0 {
        // SAFETY: WH_KEYBOARD_LL supplies this structure for HC_ACTION.
        let keyboard = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        if keyboard.flags & LLKHF_INJECTED == 0 {
            STATE.with_borrow_mut(|state| {
                let Some(state) = state else { return };
                let down = keyboard.flags & LLKHF_UP == 0;
                if let Some(index) = [0xa2, 0xa3, 0xa4, 0xa5, 0xa0, 0xa1, 0x5b, 0x5c]
                    .iter()
                    .position(|key| *key == keyboard.vkCode)
                {
                    state.down[index] = down;
                } else if down {
                    state.blocked = true;
                }
                let mut mask = 0;
                for (i, pair) in state.down.as_chunks::<2>().0.iter().enumerate() {
                    if pair[0] || pair[1] {
                        mask |= 1 << i;
                    }
                }
                if mask == 0 {
                    state.blocked = false;
                }
                let next = (!state.blocked && state.chords.contains(&mask)).then_some(mask);
                if next == state.active {
                    return;
                }
                for (value, pressed) in [(state.active, false), (next, true)] {
                    if let Some(value) = value {
                        let _ = state.send.send(Event {
                            id: Shortcut::Modifiers(value).id(),
                            pressed,
                        });
                    }
                }
                state.active = next;
                state.ctx.request_repaint_of(ViewportId::ROOT);
            });
        }
    }
    // SAFETY: Forward the hook arguments unchanged to the next hook.
    unsafe { CallNextHookEx(ptr::null_mut(), code, wparam, lparam) }
}

pub struct Manager {
    regular: Option<GlobalHotKeyManager>,
    hook: HHOOK,
    pub installed: Vec<Shortcut>,
    send: Sender<Event>,
    ctx: Context,
}

impl Manager {
    pub fn new(ctx: &Context, send: Sender<Event>) -> Self {
        let proxy = ctx.clone();
        let global = send.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            let _ = global.send(Event {
                id: event.id,
                pressed: event.state == HotKeyState::Pressed,
            });
            proxy.request_repaint_of(ViewportId::ROOT);
        }));
        Self {
            regular: GlobalHotKeyManager::new().ok(),
            hook: ptr::null_mut(),
            installed: Vec::new(),
            send,
            ctx: ctx.clone(),
        }
    }

    pub fn configure(&mut self, mut keys: Vec<Shortcut>) -> Result<(), String> {
        let mut added = Vec::new();
        let chords: Vec<_> = keys
            .iter()
            .filter_map(|key| match key {
                Shortcut::Modifiers(mask) => Some(*mask),
                _ => None,
            })
            .collect();
        let new_hook = self.hook.is_null() && !chords.is_empty();
        if new_hook {
            // SAFETY: The low-level callback runs on this message-pumping UI thread.
            self.hook = unsafe {
                SetWindowsHookExW(WH_KEYBOARD_LL, Some(modifier_hook), ptr::null_mut(), 0)
            };
            if self.hook.is_null() {
                return Err("Windows không mở được bộ ghi nhận tổ hợp phím bổ trợ.".into());
            }
        }
        let regular = self.regular.as_ref();
        for key in &keys {
            if let Shortcut::Standard(key) = *key
                && !self.installed.contains(&Shortcut::Standard(key))
            {
                if !regular.is_some_and(|regular| regular.register(key).is_ok()) {
                    if let Some(regular) = regular {
                        for added in added {
                            let _ = regular.unregister(added);
                        }
                    }
                    if new_hook {
                        self.unhook();
                    }
                    return Err("Windows không đăng ký được phím tắt. Hãy thử tổ hợp khác.".into());
                }
                added.push(key);
            }
        }
        if let Some(regular) = regular {
            for key in self.installed.iter().filter(|key| !keys.contains(key)) {
                if let Shortcut::Standard(key) = key {
                    let _ = regular.unregister(*key);
                }
            }
        }
        if chords.is_empty() {
            self.unhook();
        } else {
            STATE.with_borrow_mut(|state| {
                if let Some(state) = state {
                    state.chords = chords;
                    state.active = None;
                    state.blocked = state.down.iter().any(|down| *down);
                } else {
                    *state = Some(HookState {
                        chords,
                        down: [false; 8],
                        active: None,
                        blocked: false,
                        send: self.send.clone(),
                        ctx: self.ctx.clone(),
                    });
                }
            });
        }
        std::mem::swap(&mut self.installed, &mut keys);
        Ok(())
    }

    fn unhook(&mut self) {
        if !self.hook.is_null() {
            // SAFETY: This hook was installed by this manager on the current UI thread.
            unsafe { UnhookWindowsHookEx(self.hook) };
            self.hook = ptr::null_mut();
            STATE.with_borrow_mut(|state| *state = None);
        }
    }
}

impl Drop for Manager {
    fn drop(&mut self) {
        self.unhook();
    }
}

pub enum CaptureResult {
    Binding(String),
    Invalid(String),
    Cancel,
}

#[derive(Default)]
pub struct Capture {
    held: u8,
    chord: u8,
}

impl Capture {
    pub fn poll(&mut self, ctx: &Context) -> Option<CaptureResult> {
        let win = platform::key_held(VK_LWIN) || platform::key_held(VK_RWIN);
        let buttons = [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN];
        let mask = buttons.iter().enumerate().fold(0, |mask, (index, key)| {
            mask | if (index == 3 && win) || platform::key_held(*key) {
                1 << index
            } else {
                0
            }
        });
        let pressed = ctx.input(|input| {
            input.events.iter().find_map(|event| {
                if let EgEvent::Key {
                    key,
                    physical_key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } = event
                {
                    let mods = u8::from(modifiers.ctrl)
                        | (u8::from(modifiers.alt) << 1)
                        | (u8::from(modifiers.shift) << 2);
                    Some((physical_key.unwrap_or(*key), mods))
                } else {
                    None
                }
            })
        });
        if let Some((key, modifiers)) = pressed {
            if key == Key::Escape && mask == 0 && modifiers == 0 {
                return Some(CaptureResult::Cancel);
            }
            return Some(binding(mask | modifiers, Some(key)));
        }
        if mask.count_ones() > self.chord.count_ones() {
            self.chord = mask;
        }
        let released = self.held != 0 && mask == 0;
        self.held = mask;
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
        released.then(|| binding(self.chord, None))
    }
}

fn binding(mask: u8, key: Option<Key>) -> CaptureResult {
    let mut parts: Vec<_> = MODIFIERS
        .iter()
        .enumerate()
        .filter_map(|(i, value)| (mask & (1 << i) != 0).then_some(*value))
        .collect();
    if let Some(key) = key {
        let key = match key {
            Key::ArrowDown => "ArrowDown",
            Key::ArrowUp => "ArrowUp",
            Key::ArrowLeft => "ArrowLeft",
            Key::ArrowRight => "ArrowRight",
            Key::Equals => "Equal",
            Key::Plus => "Equal",
            Key::Minus => "Minus",
            Key::OpenBracket => "BracketLeft",
            Key::CloseBracket => "BracketRight",
            Key::Semicolon => "Semicolon",
            Key::Backtick => "Backquote",
            Key::Quote => "Quote",
            Key::Backslash => "Backslash",
            Key::Slash => "Slash",
            Key::Comma => "Comma",
            Key::Period => "Period",
            _ => key.name(),
        };
        parts.push(key);
    }
    let value = parts.join("+");
    match Shortcut::parse(&value) {
        Ok(_) => CaptureResult::Binding(value),
        Err(error) => CaptureResult::Invalid(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_existing_chords_and_modifier_only_recordings() {
        let bindings = shortcuts("Ctrl+Shift+Space,Control+Super").unwrap();
        assert_eq!(bindings[1], Shortcut::Modifiers(9));
        assert!(shortcuts("Ctrl+Space,Control+Space").is_err());
        assert!(
            matches!(binding(5, Some(Key::Space)), CaptureResult::Binding(value) if value == "Ctrl+Shift+Space")
        );
        assert!(matches!(binding(1, None), CaptureResult::Invalid(_)));
    }
}
