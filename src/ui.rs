use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool, mpsc as events},
    time::{Duration, Instant},
};

use eframe::egui::{
    self, Align, Color32, Context, FontId, Layout, RichText, Stroke, Ui, Vec2, ViewportCommand,
    ViewportId, Visuals,
};
use enigo::{Direction, Enigo, Key, Keyboard};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use tokio::{
    runtime::Runtime,
    sync::{mpsc, oneshot},
    task::JoinHandle,
};

use crate::{
    audio,
    config::{DEFAULT_ENDPOINT, Header, Settings},
    protocol::NET_TIMEOUT,
    speech::{self, Event},
};

pub const WIDTH: f32 = 326.0;
pub const HEIGHT: f32 = 68.0;
const ACCENT: Color32 = Color32::from_rgb(0, 108, 93);
const INK: Color32 = Color32::from_rgb(23, 43, 44);
const MUTED: Color32 = Color32::from_rgb(83, 106, 105);
const PAPER: Color32 = Color32::from_rgb(248, 251, 250);
const RECORD: Color32 = Color32::from_rgb(173, 49, 62);

struct Session {
    capture: Option<cpal::Stream>,
    stop: Option<oneshot::Sender<()>>,
    task: JoinHandle<()>,
    events: events::Receiver<Event>,
    started_by_hotkey: bool,
    show_preview: bool,
    auto_paste: bool,
    fallback: bool,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub struct App {
    runtime: Runtime,
    client: reqwest::Client,
    config_path: Option<PathBuf>,
    settings: Settings,
    draft: Option<Settings>,
    settings_error: String,
    microphones: Vec<String>,
    manager: Option<GlobalHotKeyManager>,
    key: Option<HotKey>,
    key_down: bool,
    hotkey_events: events::Receiver<GlobalHotKeyEvent>,
    session: Option<Session>,
    clipboard: Option<arboard::Clipboard>,
    partial: String,
    last_text: String,
    status: String,
    error: bool,
    positioned: bool,
    raise_at: Option<Instant>,
    preview_visible: bool,
}

impl App {
    pub fn new(ctx: &Context) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let mut visuals = Visuals::light();
        visuals.panel_fill = PAPER;
        visuals.window_fill = Color32::WHITE;
        visuals.override_text_color = Some(INK);
        visuals.selection.bg_fill = Color32::from_rgb(185, 229, 215);
        ctx.set_visuals(visuals);
        let mut fonts = egui::FontDefinitions::empty();
        let name = "Noto Sans";
        fonts.font_data.insert(
            name.into(),
            Arc::new(egui::FontData::from_static(include_bytes!(
                "../assets/OpenWhisprSans.ttf"
            ))),
        );
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            fonts.families.insert(family, vec![name.into()]);
        }
        ctx.set_fonts(fonts);
        ctx.style_mut(|style| {
            style.spacing.item_spacing = Vec2::new(8.0, 8.0);
            for style_id in [egui::TextStyle::Body, egui::TextStyle::Button] {
                style
                    .text_styles
                    .insert(style_id, FontId::proportional(14.0));
            }
        });

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()?;
        let client = reqwest::Client::builder()
            .connect_timeout(NET_TIMEOUT)
            .timeout(Duration::from_secs(300))
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        let config_path = Settings::path();
        let loaded = config_path
            .as_deref()
            .map(Settings::load)
            .unwrap_or_else(|| Err("Không tìm thấy thư mục cài đặt.".into()));
        let (settings, settings_error) = match loaded {
            Ok(settings) => (settings, String::new()),
            Err(error) => (Settings::default(), error),
        };

        let manager = GlobalHotKeyManager::new().ok();
        let key = settings.hotkey().ok().filter(|key| {
            manager
                .as_ref()
                .is_some_and(|manager| manager.register(*key).is_ok())
        });
        let (send, hotkey_events) = events::channel();
        let repaint = ctx.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            let _ = send.send(event);
            repaint.request_repaint();
        }));
        let status = if !settings_error.is_empty() {
            settings_error.clone()
        } else if key.is_none() {
            "Phím tắt chưa hoạt động.".into()
        } else {
            "Sẵn sàng".into()
        };

        Ok(Self {
            runtime,
            client,
            config_path,
            settings,
            draft: None,
            settings_error,
            microphones: Vec::new(),
            manager,
            key,
            key_down: false,
            hotkey_events,
            session: None,
            clipboard: None,
            partial: String::new(),
            last_text: String::new(),
            status,
            error: false,
            positioned: false,
            raise_at: Some(Instant::now() + Duration::from_millis(200)),
            preview_visible: false,
        })
    }

    fn start(&mut self, ctx: &Context, by_hotkey: bool) -> Result<(), String> {
        let endpoint = self.settings.endpoint()?;
        let (samples, audio) = mpsc::channel(64);
        let (request_stop, stop) = oneshot::channel();
        let (send, events) = events::channel();
        let failed = Arc::new(AtomicBool::new(false));
        let capture = audio::start(&self.settings.microphone, samples, failed.clone())?;
        let client = self.client.clone();
        let streaming = self.settings.streaming;
        let repaint = ctx.clone();
        let task = self.runtime.spawn(async move {
            let notify = |event| {
                let _ = send.send(event);
                repaint.request_repaint();
            };
            let result =
                speech::transcribe(client, endpoint, streaming, audio, stop, failed, &notify).await;
            notify(Event::Complete(result));
        });
        self.partial.clear();
        self.last_text.clear();
        self.status = "Đang thu âm…".into();
        self.error = false;
        self.session = Some(Session {
            capture: Some(capture),
            stop: Some(request_stop),
            task,
            events,
            started_by_hotkey: by_hotkey,
            show_preview: streaming && self.settings.live_preview,
            auto_paste: by_hotkey && self.settings.auto_paste,
            fallback: false,
        });
        Ok(())
    }

    fn toggle_recording(&mut self, ctx: &Context, by_hotkey: bool) {
        if self.session.is_some() {
            self.stop();
        } else if let Err(error) = self.start(ctx, by_hotkey) {
            self.show_error(error);
        }
    }

    fn stop(&mut self) {
        if let Some(session) = &mut self.session
            && let Some(stop) = session.stop.take()
        {
            session.capture.take();
            let _ = stop.send(());
            self.status = if session.fallback {
                "Đang gửi bản ghi…".into()
            } else {
                "Đang nhận dạng…".into()
            };
        }
    }

    fn cancel(&mut self) {
        self.session = None;
        self.partial.clear();
        self.status = "Đã hủy bản ghi.".into();
        self.error = false;
    }

    fn show_error(&mut self, error: String) {
        self.status = error;
        self.error = true;
    }

    fn poll(&mut self, ctx: &Context) {
        while let Ok(event) = self.hotkey_events.try_recv() {
            if self.key.is_none_or(|key| key.id() != event.id) {
                continue;
            }
            match event.state {
                HotKeyState::Pressed if !self.key_down => {
                    self.key_down = true;
                    if self.draft.is_none() {
                        self.toggle_recording(ctx, true);
                    }
                }
                HotKeyState::Released => {
                    self.key_down = false;
                    if self.settings.hold_to_talk
                        && self
                            .session
                            .as_ref()
                            .is_some_and(|session| session.started_by_hotkey)
                    {
                        self.stop();
                    }
                }
                _ => {}
            }
        }

        while let Some(session) = &mut self.session {
            match session.events.try_recv() {
                Ok(Event::Partial(text)) if session.show_preview && !session.fallback => {
                    self.partial = text;
                }
                Ok(Event::Fallback) => {
                    session.fallback = true;
                    self.partial.clear();
                    self.status = if session.capture.is_some() {
                        "Đang thu âm · Chuyển sang gửi bản ghi".into()
                    } else {
                        "Đang gửi bản ghi…".into()
                    };
                }
                Ok(Event::Complete(result)) => {
                    let focus = ctx.input(|input| input.viewport().focused.unwrap_or(true));
                    let paste = session.auto_paste && !focus && self.draft.is_none();
                    self.session = None;
                    self.partial.clear();
                    match result {
                        Ok(text) if text.trim().is_empty() => {
                            self.status = "Không nghe thấy lời nói.".into();
                        }
                        Ok(text) => {
                            self.last_text = text.trim().to_owned();
                            self.copy_result(paste);
                        }
                        Err(error) => self.show_error(error),
                    }
                }
                Err(events::TryRecvError::Disconnected) => {
                    self.session = None;
                    self.partial.clear();
                    self.show_error("Phiên nhận dạng đã kết thúc.".into());
                }
                Ok(Event::Partial(_)) => {}
                Err(events::TryRecvError::Empty) => break,
            }
        }
    }

    fn copy_result(&mut self, paste: bool) {
        let outcome = (|| {
            if self.clipboard.is_none() {
                self.clipboard = arboard::Clipboard::new().ok();
            }
            self.clipboard
                .as_mut()?
                .set_text(self.last_text.clone())
                .ok()
        })();
        if outcome.is_none() {
            self.show_error("Không sao chép được. Kết quả vẫn hiển thị bên dưới.".into());
            return;
        }
        self.error = false;
        self.status = if paste && paste_from_clipboard() {
            "Đã gửi lệnh dán.".into()
        } else {
            "Đã sao chép kết quả.".into()
        };
    }

    fn save_settings(&mut self, draft: &Settings) -> Result<(), String> {
        let mut saved = draft.clone();
        saved.endpoint = saved.endpoint.trim().to_owned();
        saved.model = saved.model.trim().to_owned();
        saved.hotkey = saved.hotkey.trim().to_owned();
        saved
            .headers
            .retain(|row| !row.name.trim().is_empty() || !row.value.is_empty());
        saved.endpoint()?;
        let key = saved.hotkey()?;
        let path = self
            .config_path
            .as_deref()
            .ok_or("Không tìm thấy thư mục cài đặt.")?;
        let manager = self.manager.as_ref().filter(|_| self.key != Some(key));
        let registered = match manager.map(|manager| manager.register(key)) {
            Some(Ok(())) => true,
            Some(Err(_)) if self.settings.hotkey().ok() != Some(key) => {
                return Err("Không đăng ký được phím tắt. Hãy thử tổ hợp khác.".into());
            }
            _ => false,
        };
        if let Err(error) = saved.save(path) {
            if registered && let Some(manager) = manager {
                let _ = manager.unregister(key);
            }
            return Err(error);
        }
        if registered {
            if let (Some(previous), Some(manager)) = (self.key.replace(key), manager) {
                let _ = manager.unregister(previous);
            }
            self.key_down = false;
        }
        self.settings = saved;
        self.status = if self.key.is_some() {
            "Đã lưu cài đặt.".into()
        } else {
            "Đã lưu · Phím tắt chưa hoạt động".into()
        };
        self.error = false;
        Ok(())
    }

    fn floating_window(&mut self, ctx: &Context) {
        if let Some(at) = self.raise_at {
            let remaining = at.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                // X11 window managers can ignore the request before mapping the window.
                ctx.send_viewport_cmd(ViewportCommand::WindowLevel(egui::WindowLevel::AlwaysOnTop));
                self.raise_at = None;
            } else {
                ctx.request_repaint_after(remaining);
            }
        }
        let monitor = ctx.input(|input| input.viewport().monitor_size);
        if !self.positioned
            && let Some(size) = monitor
        {
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(egui::pos2(
                (size.x - WIDTH - 24.0).max(0.0),
                (size.y - 210.0).max(0.0),
            )));
            self.positioned = true;
        }

        let preview = if self.session.is_some() {
            &self.partial
        } else {
            &self.last_text
        };
        let show_preview = !preview.is_empty();
        if show_preview != self.preview_visible {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(
                WIDTH,
                if show_preview { HEIGHT + 95.0 } else { HEIGHT },
            )));
            self.preview_visible = show_preview;
        }

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(PAPER)
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(203, 220, 216)))
                    .inner_margin(egui::Margin::symmetric(11, 8)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 7.0;
                    if drag_handle(ui).drag_started() {
                        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                    }
                    let recording = self
                        .session
                        .as_ref()
                        .is_some_and(|session| session.capture.is_some());
                    let busy = self.session.is_some() && !recording;
                    let button_color = if recording { RECORD } else { ACCENT };
                    let button_text = if recording { "Dừng" } else { "Thu âm" };
                    let response = ui.add_enabled(
                        !busy && self.draft.is_none(),
                        egui::Button::new(
                            RichText::new(format!("   {button_text}"))
                                .color(Color32::WHITE)
                                .strong(),
                        )
                        .fill(button_color)
                        .min_size(Vec2::new(88.0, 27.0)),
                    );
                    microphone_icon(
                        ui,
                        response.rect.left_center() + Vec2::new(15.0, 0.0),
                        recording,
                    );
                    if response.on_hover_text(&self.settings.hotkey).clicked() {
                        self.toggle_recording(ctx, false);
                    }

                    if self.session.is_some() {
                        if ui.button("Hủy").clicked() {
                            self.cancel();
                        }
                    } else {
                        if ui
                            .add_enabled(self.draft.is_none(), egui::Button::new("Cài đặt"))
                            .clicked()
                        {
                            self.microphones = audio::microphones();
                            self.draft = Some(self.settings.clone());
                        }
                        if !self.last_text.is_empty() && ui.button("Sao chép").clicked() {
                            self.copy_result(false);
                        }
                    }
                });

                ui.horizontal(|ui| {
                    let color = if self.error { RECORD } else { MUTED };
                    ui.add(
                        egui::Label::new(RichText::new(&self.status).color(color).size(12.0))
                            .truncate(),
                    )
                    .on_hover_text(&self.status);
                });
                if self.preview_visible {
                    ui.separator();
                    let preview = if self.session.is_some() {
                        &self.partial
                    } else {
                        &self.last_text
                    };
                    egui::ScrollArea::vertical()
                        .max_height(83.0)
                        .show(ui, |ui| {
                            ui.label(preview);
                        });
                }
            });
    }

    fn settings_window(&mut self, ctx: &Context) {
        let Some(mut draft) = self.draft.take() else {
            return;
        };
        let mut close = false;
        let settings_id = ViewportId::from_hash_of("cai-dat");
        ctx.show_viewport_immediate(
            settings_id,
            egui::ViewportBuilder::default()
                .with_title("Cài đặt OpenWhispr")
                .with_inner_size([485.0, 594.0])
                .with_min_inner_size([380.0, 420.0]),
            |ctx, class| {
                let render =
                    |ui: &mut Ui, draft: &mut Settings, app: &mut App, close: &mut bool| {
                        app.settings_form(ui, draft, close);
                    };
                if class == egui::ViewportClass::Embedded {
                    egui::Window::new("Cài đặt OpenWhispr").show(ctx, |ui| {
                        render(ui, &mut draft, self, &mut close);
                    });
                } else {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::new().fill(PAPER).inner_margin(20))
                        .show(ctx, |ui| {
                            render(ui, &mut draft, self, &mut close);
                        });
                    close |= ctx.input(|input| input.viewport().close_requested());
                }
            },
        );
        if close {
            ctx.send_viewport_cmd_to(settings_id, ViewportCommand::Close);
        } else {
            self.draft = Some(draft);
        }
    }

    fn settings_form(&mut self, ui: &mut Ui, draft: &mut Settings, close: &mut bool) {
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.horizontal(|ui| {
                if ui.button("Lưu cài đặt").clicked() {
                    match self.save_settings(draft) {
                        Ok(()) => {
                            self.settings_error.clear();
                            *close = true;
                        }
                        Err(error) => self.settings_error = error,
                    }
                }
                if ui.button("Đóng").clicked() {
                    *close = true;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Thoát ứng dụng").clicked() {
                        ui.ctx()
                            .send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
                    }
                });
            });
            if !self.settings_error.is_empty() {
                ui.label(RichText::new(&self.settings_error).color(RECORD));
            }
            ui.separator();
            let height = ui.available_height();
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), height),
                Layout::top_down(Align::Min),
                |ui| {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.label(RichText::new("Cài đặt").size(26.0).strong());
                            ui.add_space(4.0);
                            section(ui, "Nhận dạng tiếng nói");
                            ui.label("Địa chỉ máy chủ");
                            ui.add(
                                egui::TextEdit::singleline(&mut draft.endpoint)
                                    .hint_text(DEFAULT_ENDPOINT)
                                    .desired_width(f32::INFINITY),
                            );
                            ui.label("Mô hình");
                            ui.add(
                                egui::TextEdit::singleline(&mut draft.model)
                                    .desired_width(f32::INFINITY),
                            );
                            ui.checkbox(&mut draft.streaming, "Truyền trực tiếp qua VietASR");
                            ui.add_enabled_ui(draft.streaming, |ui| {
                                ui.checkbox(&mut draft.live_preview, "Hiện chữ trong lúc nói");
                            });
                            ui.collapsing("Tiêu đề HTTP", |ui| {
                                let mut remove = None;
                                for (index, header) in draft.headers.iter_mut().enumerate() {
                                    ui.horizontal(|ui| {
                                        ui.add(
                                            egui::TextEdit::singleline(&mut header.name)
                                                .hint_text("Tên")
                                                .desired_width(126.0),
                                        );
                                        ui.add(
                                            egui::TextEdit::singleline(&mut header.value)
                                                .password(true)
                                                .hint_text("Giá trị")
                                                .desired_width(126.0),
                                        );
                                        if ui.button("Xóa").clicked() {
                                            remove = Some(index);
                                        }
                                    });
                                }
                                if let Some(index) = remove {
                                    draft.headers.remove(index);
                                }
                                if ui.button("Thêm tiêu đề").clicked() {
                                    draft.headers.push(Header::default());
                                }
                            });

                            ui.add_space(6.0);
                            ui.separator();
                            section(ui, "Thu âm");
                            ui.horizontal(|ui| {
                                ui.label("Micrô");
                                let name = if draft.microphone.is_empty() {
                                    "Mặc định hệ thống"
                                } else {
                                    &draft.microphone
                                };
                                egui::ComboBox::from_id_salt("microphones")
                                    .selected_text(name)
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(
                                            &mut draft.microphone,
                                            String::new(),
                                            "Mặc định hệ thống",
                                        );
                                        for name in &self.microphones {
                                            ui.selectable_value(
                                                &mut draft.microphone,
                                                name.clone(),
                                                name,
                                            );
                                        }
                                    });
                                if ui.button("Làm mới").clicked() {
                                    self.microphones = audio::microphones();
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.label("Phím tắt");
                                ui.add(
                                    egui::TextEdit::singleline(&mut draft.hotkey)
                                        .desired_width(168.0),
                                );
                            });
                            ui.checkbox(&mut draft.hold_to_talk, "Giữ phím tắt để nói");
                            ui.checkbox(
                                &mut draft.auto_paste,
                                "Tự dán kết quả khi thu bằng phím tắt",
                            );
                        });
                },
            );
        });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.poll(ctx);
        self.floating_window(ctx);
        self.settings_window(ctx);
    }
}

fn drag_handle(ui: &mut Ui) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(18.0, 28.0), egui::Sense::drag());
    let center = rect.center();
    for x in [-2.5, 2.5] {
        for y in [-5.0, 0.0, 5.0] {
            ui.painter()
                .circle_filled(center + Vec2::new(x, y), 1.3, MUTED);
        }
    }
    response.on_hover_text("Kéo để di chuyển")
}

fn section(ui: &mut Ui, title: &str) {
    ui.label(
        RichText::new(title)
            .font(FontId::proportional(16.0))
            .color(ACCENT)
            .strong(),
    );
}

fn microphone_icon(ui: &Ui, center: egui::Pos2, recording: bool) {
    let painter = ui.painter();
    if recording {
        painter.rect_filled(
            egui::Rect::from_center_size(center, Vec2::splat(8.0)),
            1,
            Color32::WHITE,
        );
    } else {
        let outline = Stroke::new(1.2_f32, Color32::WHITE);
        painter.rect_filled(
            egui::Rect::from_center_size(center - Vec2::new(0.0, 2.0), Vec2::new(5.0, 9.0)),
            3,
            Color32::WHITE,
        );
        painter.add(egui::Shape::line(
            vec![
                center + Vec2::new(-5.0, 0.0),
                center + Vec2::new(-4.0, 3.0),
                center + Vec2::new(0.0, 5.0),
                center + Vec2::new(4.0, 3.0),
                center + Vec2::new(5.0, 0.0),
            ],
            outline,
        ));
        painter.line_segment(
            [center + Vec2::new(0.0, 5.0), center + Vec2::new(0.0, 7.5)],
            outline,
        );
    }
}

fn paste_from_clipboard() -> bool {
    let Ok(mut enigo) = Enigo::new(&enigo::Settings {
        #[cfg(target_os = "macos")]
        open_prompt_to_get_permissions: false,
        ..Default::default()
    }) else {
        return false;
    };
    let modifier = if cfg!(target_os = "macos") {
        Key::Meta
    } else {
        Key::Control
    };
    if enigo.key(modifier, Direction::Press).is_err() {
        return false;
    }
    let sent = enigo.key(Key::Unicode('v'), Direction::Click);
    let released = enigo.key(modifier, Direction::Release);
    sent.is_ok() && released.is_ok()
}
