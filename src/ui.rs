use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool, mpsc},
    time::{Duration, Instant},
};

use eframe::egui::{self, Context, TextureHandle, Vec2, ViewportCommand, ViewportId};
use tokio::{
    runtime::Runtime,
    sync::{mpsc as audio_queue, oneshot},
    task::JoinHandle,
};
use windows_sys::Win32::Foundation::HWND;

use crate::{
    audio,
    config::{Settings, WARM_CHOICES},
    hotkeys,
    media::Media,
    overlay::{self, Overlay},
    platform::{self, Clipboard, OverlayInput, PasteTarget},
    protocol::NET_TIMEOUT,
    settings_ui::{self, Action, Editor, Page},
    speech::{self, Event},
    tray,
};

const RETURN_TO_INPUT_WINDOW: Duration = Duration::from_secs(10);

struct Session {
    stop: Option<oneshot::Sender<()>>,
    task: JoinHandle<()>,
    events: mpsc::Receiver<Event>,
    binding: Option<u32>,
    hold: bool,
    show_preview: bool,
    auto_paste: bool,
    target: Option<PasteTarget>,
    keep: bool,
    fallback: bool,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct Delivery {
    text: String,
    target: Option<PasteTarget>,
    auto_paste: bool,
    keep: bool,
    clipboard_sequence: Option<u32>,
    until: Instant,
}

pub struct App {
    hwnd: HWND,
    overlay_input: OverlayInput,
    runtime: Runtime,
    client: reqwest::Client,
    config_path: Option<PathBuf>,
    settings: Settings,
    editor: Option<Editor>,
    nav: Page,
    hotkeys: hotkeys::Manager,
    key_down: Option<u32>,
    hotkey_events: mpsc::Receiver<hotkeys::Event>,
    tray: Option<tray_icon::TrayIcon>,
    tray_events: mpsc::Receiver<tray::Action>,
    mark: TextureHandle,
    logo: TextureHandle,
    setting_icons: [TextureHandle; 5],
    overlay: Overlay,
    visibility_override: Option<bool>,
    session: Option<Session>,
    recorder: audio::Recorder,
    warm_until: Option<Instant>,
    media: Media,
    clipboard: Clipboard,
    delivery: Option<Delivery>,
    probe: Option<mpsc::Receiver<Result<String, String>>>,
    partial: String,
    last_text: String,
    status: String,
    error: bool,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let ctx = &cc.egui_ctx;
        settings_ui::apply_style(ctx);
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
        let logo = texture(ctx, "OpenWhispr", include_bytes!("../assets/logo-48.png"))?;
        let mark = texture(
            ctx,
            "Biểu tượng ghi âm",
            include_bytes!("../assets/brand-mark-96.png"),
        )?;

        let setting_icons = [
            texture(
                ctx,
                "Chung",
                include_bytes!("../assets/settings/general.png"),
            )?,
            texture(
                ctx,
                "Phím tắt",
                include_bytes!("../assets/settings/hotkeys.png"),
            )?,
            texture(
                ctx,
                "Nhận dạng",
                include_bytes!("../assets/settings/speech.png"),
            )?,
            texture(
                ctx,
                "Quyền riêng tư",
                include_bytes!("../assets/settings/privacy.png"),
            )?,
            texture(
                ctx,
                "Hệ thống",
                include_bytes!("../assets/settings/system.png"),
            )?,
        ];

        let hwnd = platform::window_handle(cc);
        let overlay_input = OverlayInput::new(hwnd);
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
        let (settings, load_error) = match loaded {
            Ok(settings) => (settings, None),
            Err(error) => (Settings::default(), Some(error)),
        };
        let (send, hotkey_events) = mpsc::channel();
        let mut hotkeys = hotkeys::Manager::new(ctx, send);
        let hotkey_error = hotkeys::shortcuts(&settings.hotkey)
            .and_then(|keys| hotkeys.configure(keys))
            .err();
        let (send, tray_events) = mpsc::channel();
        let tray = tray::create(ctx, platform::icon(), send);
        let args: Vec<_> = std::env::args_os().skip(1).collect();
        let start_background = args.iter().any(|arg| arg == "--background");
        let show_settings = args.iter().any(|arg| arg == "--show-settings");
        let open = show_settings
            || (!settings.start_minimized && !start_background)
            || (settings.auto_hide && hotkeys.installed.is_empty() && tray.is_none())
            || load_error.is_some();
        let editor = open.then(|| {
            let mut editor = Editor::new(&settings, audio::microphones(), Page::General);
            editor.error = load_error
                .clone()
                .or(hotkey_error.clone())
                .unwrap_or_default();
            editor
        });
        let status = load_error
            .or(hotkey_error)
            .unwrap_or_else(|| "Sẵn sàng".into());
        Ok(Self {
            hwnd,
            overlay_input,
            runtime,
            client,
            config_path,
            settings,
            editor,
            nav: Page::General,
            hotkeys,
            key_down: None,
            hotkey_events,
            tray,
            tray_events,
            mark,
            logo,
            setting_icons,
            overlay: Overlay::default(),
            visibility_override: None,
            session: None,
            recorder: audio::Recorder::default(),
            warm_until: None,
            media: Media::default(),
            clipboard: Clipboard::new(hwnd),
            delivery: None,
            probe: None,
            partial: String::new(),
            last_text: String::new(),
            status,
            error: false,
        })
    }

    fn start(
        &mut self,
        ctx: &Context,
        binding: Option<u32>,
        target: Option<PasteTarget>,
    ) -> Result<(), String> {
        let endpoint = self.settings.endpoint()?;
        let (samples, audio) = audio_queue::channel(64);
        let (request_stop, stop) = oneshot::channel();
        let (send, events) = mpsc::channel();
        let failed = Arc::new(AtomicBool::new(false));
        self.recorder
            .start(&self.settings.microphone, samples, failed.clone())?;
        self.warm_until = None;
        let client = self.client.clone();
        let streaming = self.settings.streaming;
        let repaint = ctx.clone();
        let task = self.runtime.spawn(async move {
            let notify = |event| {
                let _ = send.send(event);
                repaint.request_repaint_of(ViewportId::ROOT);
            };
            let result =
                speech::transcribe(client, endpoint, streaming, audio, stop, failed, &notify).await;
            notify(Event::Complete(result));
        });
        if self.settings.pause_media {
            self.media.pause();
        }
        if self.settings.sound_cues {
            platform::cue(true);
        }
        self.partial.clear();
        self.last_text.clear();
        self.delivery = None;
        self.overlay.reset();
        self.status = "Đang thu âm…".into();
        self.error = false;
        self.session = Some(Session {
            stop: Some(request_stop),
            task,
            events,
            binding,
            hold: self.settings.hold_to_talk,
            show_preview: streaming && self.settings.live_preview,
            auto_paste: self.settings.auto_paste,
            target: target.filter(|_| self.settings.auto_paste),
            keep: self.settings.keep_clipboard,
            fallback: false,
        });
        Ok(())
    }

    fn recording(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|session| session.stop.is_some())
    }

    fn toggle(&mut self, ctx: &Context, binding: Option<u32>, target: Option<PasteTarget>) {
        if self.session.is_some() {
            self.stop(target);
        } else if let Err(error) = self.start(ctx, binding, target) {
            self.fail(error);
        }
    }

    fn finish_capture(&mut self) {
        self.media.resume();
        if self.settings.sound_cues {
            platform::cue(false);
        }
        if self.settings.mic_warm_seconds != 0 {
            self.recorder.detach();
            self.warm_until = Some(
                Instant::now() + Duration::from_secs(u64::from(self.settings.mic_warm_seconds)),
            );
        } else {
            self.recorder.close();
        }
    }

    fn stop(&mut self, target: Option<PasteTarget>) {
        if let Some(session) = &mut self.session
            && let Some(stop) = session.stop.take()
        {
            if session.auto_paste && session.target.is_none() {
                session.target = target;
            }
            self.status = if session.fallback {
                "Đang gửi bản ghi…"
            } else {
                "Đang nhận dạng…"
            }
            .into();
            self.finish_capture();
            let _ = stop.send(());
        }
    }

    fn cancel(&mut self) {
        if self.recording() {
            self.finish_capture();
        }
        self.session = None;
        self.partial.clear();
        self.overlay.reset();
        self.status = "Đã hủy bản ghi.".into();
        self.error = false;
    }

    fn fail(&mut self, error: String) {
        self.status = error;
        self.error = true;
    }

    fn open_settings(&mut self, ctx: &Context) {
        if self.session.is_none() {
            self.overlay.reset();
            self.last_text.clear();
        }
        if self.editor.is_none() {
            self.editor = Some(Editor::new(&self.settings, audio::microphones(), self.nav));
        } else {
            ctx.send_viewport_cmd_to(settings_id(), ViewportCommand::Focus);
        }
    }

    fn quit(&mut self, ctx: &Context) {
        if self.session.is_some() {
            self.cancel();
        }
        self.recorder.close();
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
    }

    fn poll(&mut self, ctx: &Context) {
        while let Ok(action) = self.tray_events.try_recv() {
            match action {
                tray::Action::Settings => self.open_settings(ctx),
                tray::Action::Show => {
                    self.visibility_override = Some(false);
                }
                tray::Action::Record => self.toggle(ctx, None, PasteTarget::foreground()),
                tray::Action::Quit => self.quit(ctx),
            }
        }
        while let Ok(event) = self.hotkey_events.try_recv() {
            if !self
                .hotkeys
                .installed
                .iter()
                .any(|key| key.id() == event.id)
            {
                continue;
            }
            if event.pressed {
                if let Some(editor) = &mut self.editor
                    && editor.capturing()
                {
                    editor.capture_registered(event.id, &self.settings.hotkey);
                } else if self.key_down.is_none() {
                    self.key_down = Some(event.id);
                    self.toggle(ctx, Some(event.id), PasteTarget::foreground());
                }
            } else if self.key_down == Some(event.id) {
                self.key_down = None;
                if self
                    .session
                    .as_ref()
                    .is_some_and(|session| session.hold && session.binding == Some(event.id))
                {
                    self.stop(PasteTarget::foreground());
                }
            }
        }
        if let Some(warm) = self.warm_until {
            let remaining = warm.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                self.recorder.close();
                self.warm_until = None;
            } else {
                ctx.request_repaint_after_for(remaining, ViewportId::ROOT);
            }
        }

        while let Some(session) = &mut self.session {
            match session.events.try_recv() {
                Ok(Event::Partial(text)) if session.show_preview && !session.fallback => {
                    if self.partial.is_empty() && !text.is_empty() {
                        self.overlay.show_preview();
                    }
                    self.partial = text;
                }
                Ok(Event::Fallback) => {
                    session.fallback = true;
                    self.partial.clear();
                    self.status = if session.stop.is_some() {
                        "Đang thu âm · Chuyển sang gửi bản ghi"
                    } else {
                        "Đang gửi bản ghi…"
                    }
                    .into();
                }
                Ok(Event::Complete(result)) => {
                    let target = session.target;
                    let auto_paste = session.auto_paste;
                    let keep = session.keep;
                    if self.recording() {
                        self.finish_capture();
                    }
                    self.session = None;
                    self.partial.clear();
                    match result {
                        Ok(text) if text.trim().is_empty() => {
                            self.status = "Không nghe thấy lời nói.".into();
                            self.overlay.reset();
                        }
                        Ok(text) => {
                            let text = text.trim().to_owned();
                            if self.overlay.show_final() {
                                self.last_text.clone_from(&text);
                            }
                            self.delivery = Some(Delivery {
                                text,
                                target,
                                auto_paste,
                                keep,
                                clipboard_sequence: None,
                                until: Instant::now() + RETURN_TO_INPUT_WINDOW,
                            });
                        }
                        Err(error) => self.fail(error),
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    if self.recording() {
                        self.finish_capture();
                    }
                    self.session = None;
                    self.partial.clear();
                    self.fail("Phiên nhận dạng đã kết thúc.".into());
                }
                Ok(Event::Partial(_)) => {}
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }
        self.clipboard.poll(ctx);
        self.deliver(ctx);
        if let Some(probe) = &self.probe {
            match probe.try_recv() {
                Ok(result) => {
                    if let Some(editor) = &mut self.editor
                        && editor.testing
                    {
                        editor.testing = false;
                        editor.connection = Some(result);
                    }
                    self.probe = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.probe = None;
                    if let Some(editor) = &mut self.editor
                        && editor.testing
                    {
                        editor.testing = false;
                        editor.connection = Some(Err("Kiểm tra kết nối bị gián đoạn.".into()));
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
    }

    fn deliver(&mut self, ctx: &Context) {
        let Some(mut delivery) = self.delivery.take() else {
            return;
        };
        if delivery
            .clipboard_sequence
            .is_some_and(|sequence| !self.clipboard.owns_sequence(sequence))
        {
            self.status = "Đã nhận dạng. Bộ nhớ tạm đã thay đổi.".into();
            return;
        }
        let waiting = Instant::now() < delivery.until;
        let auto_paste = delivery.auto_paste && self.settings.auto_paste;
        let target = if waiting
            && auto_paste
            && !platform::modifiers_held()
            && !platform::mouse_button_held()
        {
            // Once a target is set, wait for that input instead of following focus
            // into the next app. A session with no target can accept a new caret.
            match delivery.target {
                Some(target) => Some(target).filter(|target| target.is_foreground()),
                None => PasteTarget::editable_foreground(),
            }
        } else {
            None
        };
        if target.is_some() && delivery.target.is_none() {
            delivery.target = target;
        }
        let mut pasted = false;
        if let Some(sequence) = delivery.clipboard_sequence {
            if let Some(target) = target {
                pasted = self.clipboard.paste_copied(target, sequence);
            }
        } else if delivery.keep || target.is_some() {
            if waiting && self.clipboard.restoring() {
                self.wait_for_delivery(ctx, delivery);
                return;
            }
            match self.clipboard.copy(&delivery.text, target, delivery.keep) {
                Ok(result) => {
                    pasted = result.pasted;
                    delivery.clipboard_sequence = result.clipboard_sequence;
                    if delivery.keep && delivery.clipboard_sequence.is_none() && !pasted {
                        self.status = "Đã nhận dạng. Bộ nhớ tạm đã thay đổi.".into();
                        return;
                    }
                }
                Err(platform::CLIPBOARD_BUSY) if waiting => {
                    self.wait_for_delivery(ctx, delivery);
                    return;
                }
                Err(error) => {
                    self.fail(error.into());
                    return;
                }
            }
        }
        self.clipboard.poll(ctx);

        let copied = delivery.clipboard_sequence.is_some();
        let status = match (pasted, copied, auto_paste, waiting) {
            (true, true, _, _) => "Đã dán và sao chép kết quả.",
            (true, false, _, _) => "Đã dán kết quả.",
            (false, true, true, true) => "Đã sao chép. Quay lại ô nhập để dán.",
            (false, true, true, false) => "Đã sao chép kết quả. Đã hết thời gian chờ ô nhập.",
            (false, true, false, _) => "Đã sao chép kết quả.",
            (false, false, true, true) => "Quay lại ô nhập để dán.",
            (false, false, true, false) => "Đã hết thời gian chờ ô nhập.",
            (false, false, false, _) => "Đã nhận dạng.",
        };
        if self.status != status {
            self.status = status.into();
        }
        if !pasted && auto_paste && waiting {
            self.wait_for_delivery(ctx, delivery);
        }
    }

    fn wait_for_delivery(&mut self, ctx: &Context, delivery: Delivery) {
        self.delivery = Some(delivery);
        ctx.request_repaint_after_for(Duration::from_millis(35), ViewportId::ROOT);
    }

    fn save(&mut self, editor: &Editor) -> Result<(), String> {
        let mut saved = editor.draft.clone();
        saved.endpoint = saved.endpoint.trim().to_owned();
        saved.model = saved.model.trim().to_owned();
        saved.hotkey = saved.hotkey.trim().to_owned();
        saved
            .headers
            .retain(|row| !row.name.trim().is_empty() || !row.value.is_empty());
        if !WARM_CHOICES
            .iter()
            .any(|(value, _)| *value == saved.mic_warm_seconds)
        {
            saved.mic_warm_seconds = 0;
        }
        saved.endpoint()?;
        let keys = hotkeys::shortcuts(&saved.hotkey)?;
        let path = self
            .config_path
            .as_deref()
            .ok_or("Không tìm thấy thư mục cài đặt.")?;
        let installed = self.hotkeys.installed.clone();
        let previous_launch = platform::starts_at_login();
        if editor.launch_at_login != previous_launch {
            platform::set_start_at_login(editor.launch_at_login)
                .map_err(|_| "Windows không lưu được tùy chọn khởi động khi đăng nhập.")?;
        }
        let result = self.hotkeys.configure(keys).and_then(|()| saved.save(path));
        if let Err(error) = result {
            let _ = self.hotkeys.configure(installed);
            if editor.launch_at_login != previous_launch {
                let _ = platform::set_start_at_login(previous_launch);
            }
            return Err(error);
        }
        if saved.position != self.settings.position {
            self.overlay.reposition();
        }
        if !self.recording()
            && (saved.microphone != self.settings.microphone || saved.mic_warm_seconds == 0)
        {
            self.recorder.close();
            self.warm_until = None;
        }
        if self.hotkeys.installed != installed {
            self.key_down = None;
        }
        self.settings = saved;
        self.visibility_override = None;
        self.error = false;
        self.status = "Đã lưu cài đặt.".into();
        Ok(())
    }

    fn test_connection(&mut self, editor: &mut Editor, ctx: &Context) {
        editor.test_settings = Some(editor.draft.clone());
        match editor.draft.endpoint() {
            Ok(endpoint) => {
                editor.connection = None;
                editor.testing = true;
                let client = self.client.clone();
                let streaming = editor.draft.streaming;
                let (send, receive) = mpsc::channel();
                let repaint = ctx.clone();
                self.probe = Some(receive);
                self.runtime.spawn(async move {
                    let result = speech::check_connection(&client, endpoint, streaming).await;
                    let _ = send.send(result);
                    repaint.request_repaint_of(ViewportId::ROOT);
                    repaint.request_repaint_of(settings_id());
                });
            }
            Err(error) => editor.connection = Some(Err(error)),
        }
    }

    fn settings_window(&mut self, ctx: &Context) {
        let Some(mut editor) = self.editor.take() else {
            return;
        };
        let mut action = None;
        let mut viewport = egui::ViewportBuilder::default()
            .with_title("Cài đặt · OpenWhispr")
            .with_icon(platform::icon())
            .with_inner_size([1020.0, 680.0])
            .with_min_inner_size([746.0, 440.0])
            .with_decorations(false);
        let scale = ctx
            .input(|input| input.viewport().native_pixels_per_point)
            .unwrap_or(1.0);
        if let Some(area) = platform::work_area(self.hwnd, scale) {
            let size = area.size().min(Vec2::new(1020.0, 680.0));
            viewport = viewport
                .with_inner_size(size)
                .with_position(area.center() - size / 2.0);
        }
        ctx.show_viewport_immediate(settings_id(), viewport, |ctx, _| {
            action = editor.show(ctx, &self.logo, &self.setting_icons);
            if ctx.input(|input| input.viewport().close_requested()) {
                action = Some(Action::Close);
            }
        });
        self.nav = editor.page;
        match action {
            Some(Action::Close) => {}
            Some(Action::Apply) => match self.save(&editor) {
                Ok(()) => {}
                Err(error) => {
                    editor.error = error;
                    self.editor = Some(editor);
                }
            },
            Some(Action::Quit) => self.quit(ctx),
            Some(Action::Test) => {
                self.test_connection(&mut editor, ctx);
                self.editor = Some(editor);
            }
            Some(Action::RefreshMicrophones) => {
                editor.microphones = audio::microphones();
                self.editor = Some(editor);
            }
            None => self.editor = Some(editor),
        }
        if self.editor.is_none() {
            self.probe = None;
            ctx.send_viewport_cmd_to(settings_id(), ViewportCommand::Close);
        }
    }
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.poll(ctx);
        let recording = self.recording();
        let action = self.overlay.show(
            ctx,
            self.hwnd,
            &self.mark,
            overlay::View {
                recording,
                processing: self.session.is_some() && !recording,
                hidden: self.visibility_override.unwrap_or(self.settings.auto_hide)
                    && self.tray.is_some(),
                position: self.settings.position,
                status: &self.status,
                error: self.error && self.editor.is_none(),
                text: if self.session.is_some() {
                    &self.partial
                } else {
                    &self.last_text
                },
                finished: self.session.is_none() && !self.last_text.is_empty(),
                level: self.recorder.level(),
            },
        );
        match action {
            Some(overlay::Action::Record) => {
                self.toggle(ctx, None, self.overlay_input.clicked_target());
            }
            Some(overlay::Action::Cancel) => self.cancel(),
            Some(overlay::Action::Settings) => self.open_settings(ctx),
            Some(overlay::Action::DismissPanel) => {
                self.error = false;
                self.last_text.clear();
            }
            Some(overlay::Action::Hide) => {
                self.error = false;
                self.last_text.clear();
                self.visibility_override = Some(true);
                self.overlay.reset();
            }
            Some(overlay::Action::Expand) => self.overlay.reopen_preview(),
            Some(overlay::Action::Copy) => {
                self.delivery = None;
                match self.clipboard.copy(&self.last_text, None, true) {
                    Ok(_) => {
                        self.error = false;
                        self.status = "Đã sao chép kết quả.".into();
                    }
                    Err(error) => self.fail(error.into()),
                }
            }
            Some(overlay::Action::Quit) => self.quit(ctx),
            None => {}
        }
        self.settings_window(ctx);
    }
}

fn settings_id() -> ViewportId {
    ViewportId::from_hash_of("cai-dat")
}

fn texture(
    ctx: &Context,
    name: &str,
    bytes: &[u8],
) -> Result<TextureHandle, Box<dyn std::error::Error + Send + Sync>> {
    let asset = eframe::icon_data::from_png_bytes(bytes)?;
    Ok(ctx.load_texture(
        name,
        egui::ColorImage::from_rgba_unmultiplied(
            [asset.width as usize, asset.height as usize],
            &asset.rgba,
        ),
        egui::TextureOptions::LINEAR,
    ))
}
