use std::time::Duration;

use eframe::egui::{
    self, Align2, Color32, Context, FontId, Frame, Image, Margin, Rect, Sense, Stroke, StrokeKind,
    TextureHandle, Vec2, ViewportCommand, pos2, vec2,
};

use crate::{
    config::Position,
    platform,
    settings_ui::{BORDER, DANGER, INK, MUTED, PAPER, SURFACE},
};

pub const WIDTH: f32 = 146.0;
pub const HEIGHT: f32 = 54.0;
const INSET: f32 = 8.0;
const BAR_COUNT: usize = 11;

pub enum Action {
    Record,
    Cancel,
    Settings,
    Hide,
    Copy,
    Expand,
    Quit,
}

pub struct Overlay {
    size: Vec2,
    positioned: bool,
    hidden: bool,
    menu: bool,
    pub expanded: bool,
    bars: [f32; BAR_COUNT],
}

pub struct View<'a> {
    pub recording: bool,
    pub processing: bool,
    pub hidden: bool,
    pub position: Position,
    pub status: &'a str,
    pub error: bool,
    pub text: &'a str,
    pub finished: bool,
    pub level: f32,
    pub hotkey: &'a str,
}

impl Default for Overlay {
    fn default() -> Self {
        Self {
            size: vec2(WIDTH, HEIGHT),
            positioned: false,
            hidden: false,
            menu: false,
            expanded: false,
            bars: [0.0; BAR_COUNT],
        }
    }
}

impl Overlay {
    pub fn reposition(&mut self) {
        self.positioned = false;
    }

    pub fn reset(&mut self) {
        self.menu = false;
        self.expanded = false;
        self.bars = [0.0; BAR_COUNT];
    }

    pub fn show(
        &mut self,
        ctx: &Context,
        hwnd: windows_sys::Win32::Foundation::HWND,
        mark: &TextureHandle,
        view: View<'_>,
    ) -> Option<Action> {
        let active = view.recording || view.processing;
        let hidden = view.hidden && !active && !self.expanded && !view.error;
        if hidden != self.hidden {
            ctx.send_viewport_cmd(ViewportCommand::MousePassthrough(hidden));
            self.hidden = hidden;
        }
        if hidden {
            self.menu = false;
            return None;
        }
        let card = (self.expanded || view.error) && !self.menu;
        let size = if card {
            vec2(408.0, 236.0)
        } else if self.menu {
            vec2(220.0, if view.text.is_empty() { 202.0 } else { 237.0 })
        } else {
            vec2(WIDTH, HEIGHT)
        };
        self.resize(ctx, hwnd, view.position, size);
        let mut action = None;

        egui::CentralPanel::default()
            .frame(Frame::NONE)
            .show(ctx, |ui| {
                let bounds = ui.max_rect();
                if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                    if self.menu {
                        self.menu = false;
                    } else if active {
                        action = Some(Action::Cancel);
                    } else {
                        self.expanded = false;
                    }
                }
                if card {
                    let panel = bounds.shrink(INSET / 2.0);
                    Frame::new()
                        .fill(PAPER)
                        .stroke(Stroke::new(1.0_f32, BORDER))
                        .corner_radius(23)
                        .inner_margin(Margin::same(16))
                        .show(ui, |ui| {
                            ui.set_min_size((panel.size() - Vec2::splat(32.0)).max(Vec2::ZERO));
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("Bản chép lời").size(13.0).strong());
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.small_button("Thu gọn").clicked() {
                                            if view.error {
                                                action = Some(Action::Hide);
                                            }
                                            self.expanded = false;
                                        }
                                        if view.finished && ui.small_button("Sao chép").clicked() {
                                            action = Some(Action::Copy);
                                        }
                                    },
                                );
                            });
                            ui.separator();
                            egui::ScrollArea::vertical()
                                .max_height(110.0)
                                .auto_shrink([false, false])
                                .stick_to_bottom(active)
                                .show(ui, |ui| {
                                    if !view.text.is_empty() {
                                        ui.label(view.text);
                                    } else {
                                        ui.colored_label(
                                            if view.error { DANGER } else { MUTED },
                                            view.status,
                                        );
                                    }
                                });
                            if !view.text.is_empty() {
                                ui.label(egui::RichText::new(view.status).color(MUTED).size(11.0));
                            }
                        });
                } else if self.menu {
                    let menu = Rect::from_min_max(
                        bounds.min + vec2(5.0, 5.0),
                        pos2(bounds.right() - 5.0, bounds.bottom() - HEIGHT),
                    );
                    ui.painter().rect(
                        menu,
                        9,
                        PAPER,
                        Stroke::new(1.0_f32, BORDER),
                        StrokeKind::Inside,
                    );
                    ui.scope_builder(egui::UiBuilder::new().max_rect(menu.shrink(7.0)), |ui| {
                        for (label, item) in [
                            (
                                if active {
                                    "Dừng ghi âm"
                                } else {
                                    "Bắt đầu ghi âm"
                                },
                                Action::Record,
                            ),
                            ("Cài đặt", Action::Settings),
                            ("Mở bản chép lời", Action::Expand),
                            ("Ẩn tạm thời", Action::Hide),
                            ("Thoát OpenWhispr", Action::Quit),
                        ] {
                            if matches!(&item, Action::Expand) && view.text.is_empty() {
                                continue;
                            }
                            if ui
                                .add_sized(
                                    [ui.available_width(), 27.0],
                                    egui::Button::new(label).frame(false),
                                )
                                .clicked()
                            {
                                action = Some(item);
                                self.menu = false;
                            }
                        }
                    });
                }

                let r = if view.recording {
                    vec2(98.0, 36.0)
                } else {
                    Vec2::splat(40.0)
                };
                let dock = bounds.shrink(INSET);
                let y = dock.bottom() - r.y * 0.5;
                let x = if card {
                    dock.left() + r.x * 0.5 + 8.0
                } else {
                    match view.position {
                        Position::Left => dock.left() + r.x * 0.5,
                        Position::Center => {
                            dock.center().x + if view.recording { 13.0 } else { 0.0 }
                        }
                        Position::Right => dock.right() - r.x * 0.5,
                    }
                };
                let pill = Rect::from_center_size(pos2(x, y), r);
                let hit = ui
                    .interact(pill, ui.id().with("pill"), Sense::click_and_drag())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(format!(
                        "{} · {}
Nhấp phải để mở menu.",
                        view.status, view.hotkey
                    ));
                if hit.drag_started() && !card && !self.menu {
                    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                } else if hit.secondary_clicked() {
                    self.menu = !self.menu;
                } else if hit.clicked() {
                    self.menu = false;
                    action = Some(Action::Record);
                }
                ui.painter().rect(
                    pill,
                    255,
                    if hit.hovered() {
                        Color32::from_gray(0xf5)
                    } else {
                        SURFACE
                    },
                    Stroke::new(1.0_f32, Color32::from_gray(0xd4)),
                    StrokeKind::Inside,
                );
                let icon = if view.recording { 22.0 } else { 24.0 };
                let icon_center = if view.recording {
                    pill.left_center() + vec2(17.0, 0.0)
                } else {
                    pill.center()
                };
                let tint = if view.processing { MUTED } else { INK };
                Image::new(mark)
                    .tint(tint)
                    .paint_at(ui, Rect::from_center_size(icon_center, Vec2::splat(icon)));

                if view.recording {
                    self.bars.rotate_left(1);
                    self.bars[BAR_COUNT - 1] = (view.level * 8.0).clamp(0.0, 1.0).powf(0.75);
                    for (index, level) in self.bars.iter().enumerate() {
                        let h = 4.0 + 18.0 * level;
                        let center = pos2(pill.left() + 37.0 + index as f32 * 4.5, pill.center().y);
                        ui.painter().rect_filled(
                            Rect::from_center_size(center, vec2(2.0, h)),
                            2,
                            INK,
                        );
                    }
                    ctx.request_repaint_after(Duration::from_millis(45));
                }
                if active {
                    let side = view.position != Position::Left && !card;
                    let cancel_center = pill.center()
                        + vec2((r.x / 2.0 + 21.0) * if side { -1.0 } else { 1.0 }, 0.0);
                    let cancel = Rect::from_center_size(cancel_center, Vec2::splat(28.0));
                    let response = ui
                        .interact(cancel, ui.id().with("cancel"), Sense::click())
                        .on_hover_text("Hủy bản ghi");
                    ui.painter().circle(
                        cancel.center(),
                        14.0,
                        if response.hovered() { PAPER } else { SURFACE },
                        Stroke::new(1.0_f32, BORDER),
                    );
                    ui.painter().text(
                        cancel.center(),
                        Align2::CENTER_CENTER,
                        "×",
                        FontId::proportional(19.0),
                        MUTED,
                    );
                    if response.clicked() {
                        action = Some(Action::Cancel);
                    }
                } else if view.finished && !card && !self.menu {
                    let button = Rect::from_center_size(
                        pos2(
                            if view.position == Position::Left {
                                pill.right() + 22.0
                            } else {
                                pill.left() - 22.0
                            },
                            pill.center().y,
                        ),
                        Vec2::splat(29.0),
                    );
                    let hit = ui
                        .interact(button, ui.id().with("last-text"), Sense::click())
                        .on_hover_text("Mở bản chép lời");
                    ui.painter().rect(
                        button,
                        15,
                        PAPER,
                        Stroke::new(1.0_f32, BORDER),
                        StrokeKind::Inside,
                    );
                    ui.painter().text(
                        button.center(),
                        Align2::CENTER_CENTER,
                        "↑",
                        FontId::proportional(16.0),
                        INK,
                    );
                    if hit.clicked() {
                        action = Some(Action::Expand);
                    }
                }
            });
        action
    }

    fn resize(
        &mut self,
        ctx: &Context,
        hwnd: windows_sys::Win32::Foundation::HWND,
        position: Position,
        size: Vec2,
    ) {
        if self.size == size && self.positioned {
            return;
        }
        let pixels = ctx
            .input(|input| input.viewport().native_pixels_per_point)
            .unwrap_or(1.0);
        let Some(work) = platform::work_area(hwnd, pixels) else {
            return;
        };
        let outer = ctx.input(|input| input.viewport().outer_rect);
        let anchor = |rect: Rect| match position {
            Position::Left => rect.left(),
            Position::Center => rect.center().x,
            Position::Right => rect.right(),
        };
        let (x, y) = if self.positioned
            && let Some(previous) = outer
        {
            (anchor(previous), previous.bottom())
        } else {
            (anchor(work.shrink(INSET)), work.bottom() - INSET)
        };
        let dx = match position {
            Position::Left => 0.0,
            Position::Center => size.x / 2.0,
            Position::Right => size.x,
        };
        let pos = pos2(
            (x - dx).clamp(work.left(), (work.right() - size.x).max(work.left())),
            (y - size.y).clamp(work.top(), (work.bottom() - size.y).max(work.top())),
        );
        if self.size != size {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
        }
        ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos));
        self.size = size;
        self.positioned = true;
    }
}
