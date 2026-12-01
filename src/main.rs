#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

mod audio;
mod config;
mod protocol;
mod speech;
mod ui;

use eframe::egui::{self, Vec2};

fn main() {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("OpenWhispr")
            .with_inner_size(Vec2::new(ui::WIDTH, ui::HEIGHT))
            .with_decorations(false)
            .with_resizable(false)
            .with_active(false)
            .with_always_on_top()
            .with_taskbar(false),
        ..Default::default()
    };
    if eframe::run_native(
        "OpenWhispr",
        options,
        Box::new(|cc| Ok(Box::new(ui::App::new(&cc.egui_ctx)?))),
    )
    .is_err()
    {
        eprintln!("Không mở được cửa sổ OpenWhispr.");
    }
}
