#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod config;
mod hotkeys;
mod media;
mod overlay;
mod paste_focus;
mod platform;
mod protocol;
mod settings_ui;
mod speech;
mod tray;
mod ui;

use std::process::ExitCode;

use eframe::egui;

fn main() -> ExitCode {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("OpenWhispr")
            .with_icon(platform::icon())
            .with_inner_size([overlay::WIDTH, overlay::HEIGHT])
            .with_decorations(false)
            .with_resizable(false)
            .with_transparent(true)
            .with_active(false)
            .with_always_on_top()
            .with_taskbar(false),
        ..Default::default()
    };
    match eframe::run_native(
        "OpenWhispr",
        options,
        Box::new(|cc| Ok(Box::new(ui::App::new(cc)?))),
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            platform::show_startup_error(&error);
            ExitCode::FAILURE
        }
    }
}
