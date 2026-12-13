use std::sync::mpsc::Sender;

use eframe::egui::{Context, IconData, ViewportId};
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};

pub enum Action {
    Settings,
    Show,
    Record,
    Quit,
}

pub fn create(ctx: &Context, icon: IconData, send: Sender<Action>) -> Option<TrayIcon> {
    let icon = Icon::from_rgba(icon.rgba, icon.width, icon.height).ok()?;
    let menu = Menu::new();
    let items = [
        MenuItem::with_id("settings", "Cài đặt", true, None),
        MenuItem::with_id("show", "Hiện biểu tượng nổi", true, None),
        MenuItem::with_id("record", "Bắt đầu / dừng ghi âm", true, None),
    ];
    for item in &items {
        menu.append(item).ok()?;
    }
    menu.append(&PredefinedMenuItem::separator()).ok()?;
    menu.append(&MenuItem::with_id("quit", "Thoát OpenWhispr", true, None))
        .ok()?;

    let menu_ctx = ctx.clone();
    let menu_send = send.clone();
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        let action = match event.id.0.as_str() {
            "settings" => Action::Settings,
            "show" => Action::Show,
            "record" => Action::Record,
            "quit" => Action::Quit,
            _ => return,
        };
        let _ = menu_send.send(action);
        menu_ctx.request_repaint_of(ViewportId::ROOT);
    }));
    let click_ctx = ctx.clone();
    TrayIconEvent::set_event_handler(Some(move |event| {
        if matches!(
            event,
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
        ) {
            let _ = send.send(Action::Settings);
            click_ctx.request_repaint_of(ViewportId::ROOT);
        }
    }));
    TrayIconBuilder::new()
        .with_tooltip("OpenWhispr")
        .with_icon(icon)
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()
        .ok()
}
