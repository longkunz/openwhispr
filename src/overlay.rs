use std::time::{Duration, Instant};

use eframe::egui::{
    self, Color32, Context, Frame, Image, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind,
    TextureHandle, Vec2, ViewportCommand, pos2, vec2,
};

use crate::{
    config::Position,
    platform,
    settings_ui::{BORDER, DANGER, INK, MUTED, PAPER, PRIMARY, SURFACE},
};

pub const WIDTH: f32 = 146.0;
pub const HEIGHT: f32 = 54.0;
const INSET: f32 = 8.0;
const BAR_COUNT: usize = 11;
const FINAL_HIDE_DELAY: Duration = Duration::from_secs(4);

fn pill_rect(bounds: Rect, position: Position, recording: bool) -> Rect {
    let dock = bounds.shrink(INSET);
    let size = vec2(if recording { 98.0 } else { 40.0 }, 40.0);
    let x = match position {
        Position::Left => dock.left(),
        Position::Center => dock.center().x - size.x / 2.0,
        Position::Right => dock.right() - size.x,
    };
    Rect::from_min_size(pos2(x, dock.bottom() - size.y), size)
}

pub enum Action {
    Record,
    Cancel,
    Settings,
    Hide,
    DismissError,
    Copy,
    Expand,
    Quit,
}

pub struct Overlay {
    size: Vec2,
    positioned: bool,
    hidden: bool,
    menu: bool,
    expanded: bool,
    preview_dismissed: bool,
    final_until: Option<Instant>,
    mouse_down: bool,
    bars: [f32; BAR_COUNT],
    drag: Option<platform::WindowDrag>,
    dragged_origin: Option<Pos2>,
    pill_x: Option<f32>,
    pill_at_top: bool,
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
}

impl Default for Overlay {
    fn default() -> Self {
        Self {
            size: vec2(WIDTH, HEIGHT),
            positioned: false,
            hidden: false,
            menu: false,
            expanded: false,
            preview_dismissed: false,
            final_until: None,
            mouse_down: false,
            bars: [0.0; BAR_COUNT],
            drag: None,
            dragged_origin: None,
            pill_x: None,
            pill_at_top: false,
        }
    }
}

impl Overlay {
    pub fn reposition(&mut self) {
        self.dragged_origin = None;
        self.positioned = false;
    }

    pub fn reset(&mut self) {
        self.menu = false;
        self.expanded = false;
        self.preview_dismissed = false;
        self.final_until = None;
        self.bars = [0.0; BAR_COUNT];
    }

    pub fn show_preview(&mut self) {
        self.expanded = !self.preview_dismissed;
    }

    pub fn show_final(&mut self) {
        if !self.preview_dismissed {
            self.reopen_final();
        }
    }

    pub fn reopen_final(&mut self) {
        if !self.expanded {
            self.mouse_down = platform::mouse_button_held();
        }
        self.expanded = true;
        self.final_until = Some(Instant::now() + FINAL_HIDE_DELAY);
    }

    fn collapse(&mut self, active: bool) {
        self.expanded = false;
        self.final_until = None;
        self.preview_dismissed |= active;
    }

    pub fn show(
        &mut self,
        ctx: &Context,
        hwnd: windows_sys::Win32::Foundation::HWND,
        mark: &TextureHandle,
        view: View<'_>,
    ) -> Option<Action> {
        let active = view.recording || view.processing;
        if self.expanded || self.menu || view.error {
            let mouse_down = platform::mouse_button_held();
            let inside = platform::cursor_in_window(hwnd);
            let clicked_outside = mouse_down && !self.mouse_down && inside == Some(false);
            self.mouse_down = mouse_down;
            let expired = if let Some(until) = &mut self.final_until {
                let now = Instant::now();
                if inside == Some(true) {
                    *until = now + FINAL_HIDE_DELAY;
                }
                now >= *until
            } else {
                false
            };
            if clicked_outside || expired {
                self.menu = false;
                self.collapse(active);
                if view.error {
                    ctx.request_repaint();
                    return Some(Action::DismissError);
                }
            }
            // The overlay is deliberately non-activating, so an outside click
            // does not produce a focus loss event for this window.
            ctx.request_repaint_after(Duration::from_millis(20));
        } else {
            self.mouse_down = false;
        }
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
            let rows = 4 + u8::from(!view.text.is_empty()) + u8::from(active);
            vec2(224.0, HEIGHT + 16.0 + 32.0 * f32::from(rows))
        } else {
            vec2(WIDTH, HEIGHT)
        };
        self.resize(ctx, hwnd, view.position, size);
        let mut action = None;

        egui::CentralPanel::default()
            .frame(Frame::NONE)
            .show(ctx, |ui| {
                let bounds = ui.max_rect();
                let mut pill_area = bounds;
                let mut detail_area = bounds;
                if self.pill_at_top {
                    pill_area.max.y = bounds.top() + HEIGHT;
                    detail_area.min.y = pill_area.bottom();
                } else {
                    pill_area.min.y = bounds.bottom() - HEIGHT;
                    detail_area.max.y = pill_area.top();
                }
                if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                    if self.menu {
                        self.menu = false;
                    } else if active {
                        action = Some(Action::Cancel);
                    } else {
                        self.collapse(active);
                    }
                }
                if card {
                    ui.painter().rect(
                        bounds,
                        16,
                        PAPER,
                        Stroke::new(1.0_f32, BORDER),
                        StrokeKind::Inside,
                    );
                    ui.scope_builder(
                        egui::UiBuilder::new().max_rect(detail_area.shrink(16.0)),
                        |ui| {
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("Bản chép lời").size(14.0).strong());
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.button("Thu gọn").clicked() {
                                            if view.error {
                                                action = Some(Action::DismissError);
                                            }
                                            self.collapse(active);
                                        }
                                        if view.finished && ui.button("Sao chép").clicked() {
                                            action = Some(Action::Copy);
                                        }
                                    },
                                );
                            });
                            ui.separator();
                            let status_height = if view.text.is_empty() { 0.0 } else { 22.0 };
                            egui::ScrollArea::vertical()
                                .max_height((ui.available_height() - status_height).max(0.0))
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
                        },
                    );
                } else if self.menu {
                    let menu = detail_area.shrink(5.0);
                    ui.painter().rect(
                        menu,
                        9,
                        PAPER,
                        Stroke::new(1.0_f32, BORDER),
                        StrokeKind::Inside,
                    );
                    ui.scope_builder(egui::UiBuilder::new().max_rect(menu.shrink(7.0)), |ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        for (label, item) in [
                            (
                                if view.recording {
                                    "Dừng và chép lời"
                                } else if view.processing {
                                    "Đang nhận dạng…"
                                } else {
                                    "Bắt đầu ghi âm"
                                },
                                Action::Record,
                            ),
                            ("Hủy bản ghi", Action::Cancel),
                            ("Cài đặt", Action::Settings),
                            ("Mở bản chép lời", Action::Expand),
                            ("Ẩn tạm thời", Action::Hide),
                            ("Thoát OpenWhispr", Action::Quit),
                        ] {
                            if (matches!(&item, Action::Expand) && view.text.is_empty())
                                || (matches!(&item, Action::Cancel) && !active)
                            {
                                continue;
                            }
                            if ui
                                .add_enabled(
                                    !view.processing || !matches!(&item, Action::Record),
                                    egui::Button::new(label)
                                        .min_size(vec2(ui.available_width(), 29.0))
                                        .frame_when_inactive(false),
                                )
                                .clicked()
                            {
                                action = Some(item);
                                self.menu = false;
                            }
                        }
                    });
                }

                let mut pill = pill_rect(pill_area, view.position, view.recording);
                if let Some(x) = self.pill_x {
                    let center = x.clamp(
                        pill_area.left() + INSET + pill.width() / 2.0,
                        pill_area.right() - INSET - pill.width() / 2.0,
                    );
                    pill = pill.translate(vec2(center - pill.center().x, 0.0));
                }
                let label = if view.recording {
                    "Dừng và chép lời"
                } else if view.processing {
                    view.status
                } else {
                    "Bắt đầu ghi âm"
                };
                let hit = ui
                    .interact(pill, ui.id().with("pill"), Sense::click_and_drag())
                    .on_hover_cursor(if view.processing {
                        egui::CursorIcon::Progress
                    } else {
                        egui::CursorIcon::PointingHand
                    });
                // A tooltip can cover the entire compact viewport, including its buttons.
                hit.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, !view.processing, label)
                });
                if hit.drag_started_by(PointerButton::Primary) && !active && !card && !self.menu {
                    let movement = ctx.input(|input| {
                        let pointer = &input.pointer;
                        let offset = pointer.interact_pos().unwrap_or(pill.center())
                            - pointer.press_origin().unwrap_or(pill.center());
                        offset * input.viewport().native_pixels_per_point.unwrap_or(1.0)
                    });
                    self.drag = platform::WindowDrag::begin(hwnd, movement);
                }
                if let Some(drag) = &self.drag {
                    if let Some(origin) = drag.move_window(hwnd) {
                        self.dragged_origin = Some(origin);
                    }
                    if hit.dragged_by(PointerButton::Primary) {
                        ctx.request_repaint_after(Duration::from_millis(16));
                    } else {
                        self.drag = None;
                    }
                } else if hit.secondary_clicked() {
                    self.menu = !self.menu;
                } else if hit.clicked() {
                    self.menu = false;
                    if !view.processing {
                        action = Some(Action::Record);
                    }
                }
                ui.painter().rect(
                    pill,
                    255,
                    if hit.hovered() {
                        Color32::from_rgb(0xef, 0xf4, 0xff)
                    } else {
                        SURFACE
                    },
                    Stroke::new(1.0_f32, if hit.hovered() { PRIMARY } else { BORDER }),
                    StrokeKind::Inside,
                );
                let icon = if view.recording { 22.0 } else { 24.0 };
                let icon_center = if view.recording {
                    pill.left_center() + vec2(17.0, 0.0)
                } else {
                    pill.center()
                };
                let tint = if view.processing { MUTED } else { INK };
                if view.recording && hit.hovered() {
                    ui.painter().rect_filled(
                        Rect::from_center_size(icon_center, Vec2::splat(10.0)),
                        2,
                        PRIMARY,
                    );
                } else {
                    Image::new(mark)
                        .tint(tint)
                        .paint_at(ui, Rect::from_center_size(icon_center, Vec2::splat(icon)));
                }

                if view.recording {
                    self.bars.rotate_left(1);
                    self.bars[BAR_COUNT - 1] = if view.level.is_finite() {
                        (view.level * 8.0).clamp(0.0, 1.0).powf(0.75)
                    } else {
                        0.0
                    };
                    for (index, level) in self.bars.iter().enumerate() {
                        let half_height = 2.0 + 9.0 * level;
                        let x = pill.left() + 37.0 + index as f32 * 4.5;
                        let y = pill.center().y;
                        ui.painter().vline(
                            x,
                            (y - half_height)..=(y + half_height),
                            Stroke::new(2.0_f32, INK),
                        );
                    }
                    ctx.request_repaint_after(Duration::from_millis(45));
                }
                if view.finished && !active && !card && !self.menu {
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
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    hit.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Mở bản chép lời")
                    });
                    ui.painter().rect(
                        button,
                        15,
                        PAPER,
                        Stroke::new(1.0_f32, BORDER),
                        StrokeKind::Inside,
                    );
                    let center = button.center();
                    ui.painter().add(egui::Shape::line(
                        vec![
                            center + vec2(-4.0, 2.0),
                            center + vec2(0.0, -2.0),
                            center + vec2(4.0, 2.0),
                        ],
                        Stroke::new(1.5_f32, if hit.hovered() { PRIMARY } else { INK }),
                    ));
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
        let (x, y) = if let Some(origin) = self.dragged_origin {
            let compact = Rect::from_min_size(origin / pixels, vec2(WIDTH, HEIGHT));
            (anchor(compact), compact.bottom())
        } else if self.positioned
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
        let compact_top = y - HEIGHT;
        self.pill_at_top = self.dragged_origin.is_some()
            && size.y > HEIGHT
            && y - size.y < work.top()
            && work.bottom() - compact_top >= y - work.top();
        let top = if self.pill_at_top {
            compact_top
        } else {
            y - size.y
        };
        let pos = pos2(
            (x - dx).clamp(work.left(), (work.right() - size.x).max(work.left())),
            top.clamp(work.top(), (work.bottom() - size.y).max(work.top())),
        );
        self.pill_x = self.dragged_origin.map(|origin| {
            let compact = Rect::from_min_size(origin / pixels, vec2(WIDTH, HEIGHT));
            pill_rect(compact, position, false).center().x - pos.x
        });
        if self.size != size {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
        }
        ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos));
        self.size = size;
        self.positioned = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_idle_click_position_still_hits_the_recording_pill_after_expansion() {
        for position in Position::ALL {
            let width_delta = 408.0 - WIDTH;
            let expansion_x = match position {
                Position::Left => 0.0,
                Position::Center => -width_delta / 2.0,
                Position::Right => -width_delta,
            };
            let compact = Rect::from_min_size(pos2(0.0, 0.0), vec2(WIDTH, HEIGHT));
            let expanded =
                Rect::from_min_size(pos2(expansion_x, HEIGHT - 236.0), vec2(408.0, 236.0));
            let start_click = pill_rect(compact, position, false).center();
            assert!(pill_rect(expanded, position, true).contains(start_click));
        }
    }
}
