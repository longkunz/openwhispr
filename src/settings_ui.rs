use eframe::egui::{
    self, Align, Color32, Context, FontId, Frame, Image, Layout, Margin, RichText, Stroke, Ui, Vec2,
};

use crate::{
    config::{DEFAULT_ENDPOINT, DEFAULT_HOTKEY, Header, Position, Settings, WARM_CHOICES},
    hotkeys::{self, Capture, CaptureResult},
    platform,
};

pub const PRIMARY: Color32 = Color32::from_rgb(0x45, 0x77, 0xe9);
pub const INK: Color32 = Color32::from_gray(0x17);
pub const MUTED: Color32 = Color32::from_gray(0x52);
pub const BORDER: Color32 = Color32::from_gray(0xe5);
pub const SURFACE: Color32 = Color32::from_gray(0xfa);
pub const SIDEBAR: Color32 = Color32::from_gray(0xfa);
pub const PAPER: Color32 = Color32::WHITE;
pub const DANGER: Color32 = Color32::from_rgb(0xb9, 0x1c, 0x1c);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Page {
    #[default]
    General,
    Hotkeys,
    Speech,
    Privacy,
    System,
}

impl Page {
    pub const fn title(self) -> &'static str {
        match self {
            Self::General => "Chung",
            Self::Hotkeys => "Phím tắt",
            Self::Speech => "Nhận dạng giọng nói",
            Self::Privacy => "Quyền riêng tư và dữ liệu",
            Self::System => "Hệ thống",
        }
    }
}

pub enum Action {
    Apply,
    Close,
    Quit,
    Test,
    RefreshMicrophones,
}

pub struct Editor {
    pub draft: Settings,
    pub page: Page,
    pub microphones: Vec<String>,
    pub launch_at_login: bool,
    pub error: String,
    pub connection: Option<Result<String, String>>,
    pub testing: bool,
    pub test_settings: Option<Settings>,
    bindings: Vec<String>,
    capture: Option<(usize, Capture)>,
    capture_error: String,
}

impl Editor {
    pub fn new(settings: &Settings, microphones: Vec<String>, page: Page) -> Self {
        Self {
            draft: settings.clone(),
            page,
            microphones,
            launch_at_login: platform::starts_at_login(),
            error: String::new(),
            connection: None,
            testing: false,
            test_settings: None,
            bindings: settings
                .hotkey
                .split(',')
                .map(str::trim)
                .map(str::to_owned)
                .collect(),
            capture: None,
            capture_error: String::new(),
        }
    }

    pub fn capturing(&self) -> bool {
        self.capture.is_some()
    }

    pub fn capture_registered(&mut self, id: u32, previous: &str) {
        if self.capture.is_none() {
            return;
        }
        for value in previous.split(',') {
            if hotkeys::shortcuts(value).is_ok_and(|bindings| bindings[0].id() == id) {
                self.set_binding(value.trim().to_owned());
                break;
            }
        }
    }

    fn set_binding(&mut self, binding: String) {
        let Some((index, _)) = self.capture.take() else {
            return;
        };
        let mut new = self.bindings.clone();
        if index == new.len() {
            new.push(binding);
        } else {
            new[index] = binding;
        }
        let value = new.join(",");
        match hotkeys::shortcuts(&value) {
            Ok(_) => {
                self.bindings = new;
                self.draft.hotkey = value;
                self.capture_error.clear();
            }
            Err(error) => self.capture_error = error,
        }
    }

    pub fn show(
        &mut self,
        ctx: &Context,
        logo: &egui::TextureHandle,
        icons: &[egui::TextureHandle; 5],
    ) -> Option<Action> {
        let mut action = None;
        if let Some((_, capture)) = &mut self.capture {
            if ctx.input(|input| input.focused) {
                match capture.poll(ctx) {
                    Some(CaptureResult::Binding(binding)) => self.set_binding(binding),
                    Some(CaptureResult::Invalid(error)) => {
                        self.capture = None;
                        self.capture_error = error;
                    }
                    Some(CaptureResult::Cancel) => self.capture = None,
                    None => {}
                }
            } else {
                self.capture = None;
            }
        }
        ctx.layer_painter(egui::LayerId::background())
            .rect_filled(ctx.content_rect(), 0, PAPER);
        egui::SidePanel::left("nav")
            .exact_width(226.0)
            .show_separator_line(false)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(SIDEBAR)
                    .stroke(Stroke::new(1.0_f32, BORDER))
                    .inner_margin(Margin::symmetric(8, 14)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    ui.add(Image::new(logo).fit_to_exact_size(Vec2::splat(28.0)));
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(RichText::new("OpenWhispr").size(13.0).strong());
                        ui.label(RichText::new("Cài đặt").size(11.0).color(MUTED));
                    });
                });
                ui.add_space(15.0);
                for (index, page) in [
                    Page::General,
                    Page::Hotkeys,
                    Page::Speech,
                    Page::Privacy,
                    Page::System,
                ]
                .into_iter()
                .enumerate()
                {
                    let heading = match page {
                        Page::Speech => Some("Giọng nói"),
                        Page::Privacy => Some("Hệ thống"),
                        _ => None,
                    };
                    if let Some(heading) = heading {
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.add_space(8.0);
                            ui.label(RichText::new(heading).size(11.0).color(MUTED));
                        });
                    }
                    let selected = self.page == page;
                    let (rect, response) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 30.0),
                        egui::Sense::click(),
                    );
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::SelectableLabel,
                            true,
                            selected,
                            page.title(),
                        )
                    });
                    if selected || response.hovered() {
                        ui.painter().rect_filled(rect, 6, Color32::from_gray(0xf1));
                    }
                    let point = rect.left_center() + egui::vec2(16.0, 0.0);
                    Image::new(&icons[index])
                        .tint(if selected { PRIMARY } else { MUTED })
                        .paint_at(ui, egui::Rect::from_center_size(point, Vec2::splat(16.0)));
                    ui.painter().text(
                        rect.left_center() + egui::vec2(31.0, 0.0),
                        egui::Align2::LEFT_CENTER,
                        page.title(),
                        FontId::proportional(12.0),
                        if selected { INK } else { MUTED },
                    );
                    if response.clicked() {
                        self.page = page;
                        self.capture = None;
                    }
                }
                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                                .size(11.0)
                                .color(MUTED),
                        );
                    });
                    ui.separator();
                });
            });

        egui::TopBottomPanel::bottom("form-footer")
            .frame(
                Frame::new()
                    .fill(PAPER)
                    .inner_margin(Margin::symmetric(22, 12)),
            )
            .show(ctx, |ui| {
                if !self.error.is_empty() {
                    ui.colored_label(DANGER, &self.error);
                }
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add_enabled(!self.capturing(), primary("Lưu cài đặt"))
                            .clicked()
                        {
                            action = Some(Action::Apply);
                        }
                    });
                });
            });
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(PAPER)
                    .inner_margin(Margin::symmetric(40, 22)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (title, grab) = ui.allocate_exact_size(
                        Vec2::new((ui.available_width() - 34.0).max(0.0), 26.0),
                        egui::Sense::drag(),
                    );
                    ui.painter().text(
                        title.left_center(),
                        egui::Align2::LEFT_CENTER,
                        self.page.title(),
                        FontId::proportional(14.0),
                        INK,
                    );
                    if grab.drag_started() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                    }
                    if ui
                        .add_sized(
                            [26.0, 26.0],
                            egui::Button::new(RichText::new("×").size(20.0).color(MUTED))
                                .frame(false),
                        )
                        .on_hover_text("Đóng cài đặt")
                        .clicked()
                    {
                        action = Some(Action::Close);
                    }
                });
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .id_salt(self.page)
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.page {
                        Page::General => self.general(ui, &mut action),
                        Page::Hotkeys => self.hotkeys(ui),
                        Page::Speech => self.speech(ui, &mut action),
                        Page::Privacy => self.privacy(ui),
                        Page::System => self.system(ui, &mut action),
                    });
            });
        if self
            .test_settings
            .as_ref()
            .is_some_and(|tested| !tested.same_server(&self.draft))
        {
            self.testing = false;
            self.connection = None;
            self.test_settings = None;
        }
        action
    }

    fn general(&mut self, ui: &mut Ui, action: &mut Option<Action>) {
        section(ui, "Giao diện", "");
        card(ui, |ui| {
            row(
                ui,
                "Chủ đề",
                "Chế độ hiển thị của OpenWhispr.",
                |ui| {
                    ui.label(RichText::new("Sáng").color(PRIMARY));
                },
            );
        });
        section(ui, "Âm thanh", "");
        card(ui, |ui| {
            row(
                ui,
                "Âm báo thu âm",
                "Phát âm báo khi bắt đầu và dừng thu âm.",
                |ui| {
                    toggle(ui, &mut self.draft.sound_cues, "Âm báo thu âm");
                },
            );
            divider(ui);
            row(
                ui,
                "Tạm dừng phát đa phương tiện",
                "Tạm dừng nội dung đang phát khi bắt đầu đọc.",
                |ui| {
                    toggle(
                        ui,
                        &mut self.draft.pause_media,
                        "Tạm dừng phát đa phương tiện",
                    );
                },
            );
        });
        section(ui, "Bộ nhớ tạm", "");
        card(ui, |ui| {
            row(
                ui,
                "Tự động dán",
                "Dán bản chép lời vào ứng dụng đang dùng khi thu âm xong.",
                |ui| {
                    toggle(ui, &mut self.draft.auto_paste, "Tự động dán");
                },
            );
            divider(ui);
            row(
                ui,
                "Giữ bản chép lời trong bộ nhớ tạm",
                "Giữ kết quả để bạn có thể dán lại bằng Ctrl + V.",
                |ui| {
                    toggle(
                        ui,
                        &mut self.draft.keep_clipboard,
                        "Giữ bản chép lời trong bộ nhớ tạm",
                    );
                },
            );
        });
        section(
            ui,
            "Biểu tượng nổi",
            "Điều chỉnh vị trí và thời điểm biểu tượng ghi âm xuất hiện.",
        );
        card(ui, |ui| {
            row(
                ui,
                "Tự ẩn khi rảnh",
                "Chỉ hiện biểu tượng khi bắt đầu đọc.",
                |ui| {
                    toggle(ui, &mut self.draft.auto_hide, "Tự ẩn khi rảnh");
                },
            );
            divider(ui);
            row(
                ui,
                "Vị trí bắt đầu",
                "Vị trí biểu tượng ghi âm trên màn hình.",
                |ui| {
                    choice(
                        ui,
                        "position",
                        &mut self.draft.position,
                        &Position::ALL.map(|position| (position, position.label())),
                    );
                },
            );
        });
        section(ui, "Ngôn ngữ", "Ngôn ngữ nhận dạng giọng nói.");
        card(ui, |ui| {
            row(ui, "Ngôn ngữ chép lời", "", |ui| {
                ui.label("Tiếng Việt");
            })
        });
        section(
            ui,
            "Khởi động",
            "Điều chỉnh cách OpenWhispr mở trên Windows.",
        );
        card(ui, |ui| {
            row(
                ui,
                "Khởi động khi đăng nhập",
                "Mở OpenWhispr dưới nền khi đăng nhập Windows.",
                |ui| {
                    toggle(ui, &mut self.launch_at_login, "Khởi động khi đăng nhập");
                },
            );
            divider(ui);
            row(
                ui,
                "Khởi động thu gọn",
                "Mở ứng dụng với bảng điều khiển thu gọn.",
                |ui| {
                    toggle(ui, &mut self.draft.start_minimized, "Khởi động thu gọn");
                },
            );
        });
        section(ui, "Micrô", "Chọn thiết bị đầu vào để đọc.");
        card(ui, |ui| {
            row(
                ui,
                "Thiết bị đầu vào",
                "Chọn micrô hoặc dùng thiết bị mặc định của Windows.",
                |ui| {
                    let label = if self.draft.microphone.is_empty() {
                        "Mặc định hệ thống"
                    } else {
                        &self.draft.microphone
                    };
                    egui::ComboBox::from_id_salt("mic")
                        .width(190.0)
                        .truncate()
                        .selected_text(label)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.draft.microphone,
                                String::new(),
                                "Mặc định hệ thống",
                            );
                            for mic in &self.microphones {
                                ui.selectable_value(&mut self.draft.microphone, mic.clone(), mic);
                            }
                        });
                },
            );
            divider(ui);
            row(
                ui,
                "Giữ micrô sẵn sàng",
                "Giữ kết nối micrô trong thời gian ngắn để lần thu tiếp theo bắt đầu nhanh hơn.",
                |ui| {
                    choice(
                        ui,
                        "warm mic",
                        &mut self.draft.mic_warm_seconds,
                        &WARM_CHOICES,
                    );
                },
            );
            divider(ui);
            if ui.button("Làm mới danh sách micrô").clicked() {
                *action = Some(Action::RefreshMicrophones);
            }
        });
    }

    fn hotkeys(&mut self, ui: &mut Ui) {
        section(
            ui,
            "Phím tắt đọc chính tả",
            "Dùng tổ hợp phím để bắt đầu và dừng ghi âm.",
        );
        card(ui, |ui| {
            let mut delete = None;
            for (i, binding) in self.bindings.iter().enumerate() {
                ui.horizontal(|ui| {
                    let recording = self.capture.as_ref().is_some_and(|(index, _)| *index == i);
                    let label = if recording {
                        "Nhấn tổ hợp phím…".into()
                    } else {
                        hotkeys::display(binding)
                    };
                    if ui
                        .add(egui::Button::new(label).min_size(Vec2::new(190.0, 30.0)))
                        .clicked()
                    {
                        self.capture = if recording {
                            None
                        } else {
                            Some((i, Capture::default()))
                        };
                        self.capture_error.clear();
                    }
                    if ui
                        .add_enabled(
                            self.bindings.len() > 1 && self.capture.is_none(),
                            egui::Button::new("Xóa"),
                        )
                        .clicked()
                    {
                        delete = Some(i);
                    }
                });
            }
            if let Some(index) = delete {
                self.bindings.remove(index);
                self.draft.hotkey = self.bindings.join(",");
            }
            ui.horizontal(|ui| {
                let adding = self
                    .capture
                    .as_ref()
                    .is_some_and(|(index, _)| *index == self.bindings.len());
                let label = if adding {
                    "Nhấn tổ hợp phím…"
                } else {
                    "+ Thêm tổ hợp"
                };
                if ui
                    .add_enabled(
                        self.bindings.len() < hotkeys::MAX_KEYS,
                        egui::Button::new(label),
                    )
                    .clicked()
                {
                    self.capture = if adding {
                        None
                    } else {
                        Some((self.bindings.len(), Capture::default()))
                    };
                    self.capture_error.clear();
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Khôi phục mặc định").clicked() {
                        self.draft.hotkey = DEFAULT_HOTKEY.into();
                        self.bindings = vec![DEFAULT_HOTKEY.into()];
                        self.capture = None;
                        self.capture_error.clear();
                    }
                });
            });
            if self.capture.is_some() {
                ui.label(
                    RichText::new("Nhấn các phím muốn dùng. Nhấn Esc để hủy.")
                        .size(12.0)
                        .color(MUTED),
                );
            }
            if !self.capture_error.is_empty() {
                ui.colored_label(DANGER, &self.capture_error);
            }
            divider(ui);
            row(ui, "Chế độ kích hoạt", "", |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.draft.hold_to_talk, false, "Nhấn để bật/tắt");
                    ui.selectable_value(&mut self.draft.hold_to_talk, true, "Giữ để nói");
                });
            });
        });
    }

    fn speech(&mut self, ui: &mut Ui, action: &mut Option<Action>) {
        section(
            ui,
            "Máy chủ tự lưu trữ",
            "Kết nối máy chủ nhận dạng của bạn.",
        );
        card(ui, |ui| {
            ui.label(RichText::new("Địa chỉ máy chủ").strong());
            ui.add(
                egui::TextEdit::singleline(&mut self.draft.endpoint)
                    .hint_text(DEFAULT_ENDPOINT)
                    .desired_width(f32::INFINITY),
            );
            ui.add_space(4.0);
            ui.label(RichText::new("Mô hình").strong());
            ui.add(
                egui::TextEdit::singleline(&mut self.draft.model)
                    .hint_text("vietasr")
                    .desired_width(f32::INFINITY),
            );
            ui.add_space(6.0);
            divider(ui);
            ui.label(RichText::new("Tiêu đề HTTP").strong());
            ui.label(
                RichText::new("Thêm thông tin xác thực nếu máy chủ yêu cầu.")
                    .size(12.0)
                    .color(MUTED),
            );
            let mut remove = None;
            for (index, header) in self.draft.headers.iter_mut().enumerate() {
                ui.push_id(index, |ui| {
                    ui.horizontal(|ui| {
                        let width = (ui.available_width() - 64.0) / 2.0;
                        ui.add(
                            egui::TextEdit::singleline(&mut header.name)
                                .hint_text("Tên tiêu đề")
                                .desired_width(width),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut header.value)
                                .password(true)
                                .hint_text("Giá trị")
                                .desired_width(width),
                        );
                        if ui.button("Xóa").clicked() {
                            remove = Some(index);
                        }
                    });
                });
            }
            if let Some(index) = remove {
                self.draft.headers.remove(index);
            }
            ui.horizontal(|ui| {
                if ui.button("+ Thêm tiêu đề").clicked() {
                    self.draft.headers.push(Header::default());
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let label = if self.testing {
                        "Đang kiểm tra…"
                    } else {
                        "Kiểm tra kết nối"
                    };
                    if ui
                        .add_enabled(!self.testing, egui::Button::new(label))
                        .clicked()
                    {
                        *action = Some(Action::Test);
                    }
                });
            });
            if let Some(result) = &self.connection {
                match result {
                    Ok(message) => {
                        ui.colored_label(Color32::from_rgb(0x16, 0x82, 0x3f), message);
                    }
                    Err(error) => {
                        ui.colored_label(DANGER, error);
                    }
                }
            }
        });
        section(ui, "Truyền trực tiếp", "");
        card(ui, |ui| {
            row(
                ui,
                "Stream VietASR",
                "Nhận dạng trong lúc nói qua WebSocket.",
                |ui| {
                    toggle(ui, &mut self.draft.streaming, "Stream VietASR");
                },
            );
            if self.draft.streaming {
                divider(ui);
                row(
                    ui,
                    "Xem trước bản chép lời",
                    "Hiển thị văn bản đang nhận dạng trên bảng nổi.",
                    |ui| {
                        toggle(ui, &mut self.draft.live_preview, "Xem trước bản chép lời");
                    },
                );
            }
        });
    }

    fn privacy(&self, ui: &mut Ui) {
        section(ui, "Quyền truy cập", "");
        card(ui, |ui| {
            row(
                ui,
                "Micrô",
                "OpenWhispr sử dụng micrô để thu âm lời nói của bạn.",
                |ui| {
                    if ui.button("Mở quyền micrô").clicked() {
                        platform::microphone_privacy();
                    }
                },
            )
        });
        section(ui, "Dữ liệu", "");
        card(ui, |ui| {
            ui.label("Bản ghi được gửi tới máy chủ bạn chọn khi nhận dạng. OpenWhispr giữ âm thanh của phiên thu trong bộ nhớ.");
        });
    }

    fn system(&self, ui: &mut Ui, action: &mut Option<Action>) {
        section(ui, "Thông tin ứng dụng", "");
        card(ui, |ui| {
            row(
                ui,
                "OpenWhispr",
                "Ứng dụng đọc chính tả tiếng Việt cho Windows.",
                |ui| {
                    ui.label(env!("CARGO_PKG_VERSION"));
                },
            );
            divider(ui);
            if ui.button("Thoát OpenWhispr").clicked() {
                *action = Some(Action::Quit);
            }
        });
    }
}

fn primary(label: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(label).color(PAPER).strong())
        .fill(PRIMARY)
        .stroke(Stroke::NONE)
        .min_size(Vec2::new(92.0, 30.0))
}

fn section(ui: &mut Ui, title: &str, description: &str) {
    ui.add_space(12.0);
    ui.label(RichText::new(title).size(13.0).strong());
    if !description.is_empty() {
        ui.label(RichText::new(description).size(12.0).color(MUTED));
    }
}

fn card(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    let width = ui.available_width();
    Frame::new()
        .fill(PAPER)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(8)
        .inner_margin(Margin::symmetric(13, 10))
        .show(ui, |ui| {
            ui.set_min_width((width - 28.0).max(0.0));
            body(ui);
        });
}

fn divider(ui: &mut Ui) {
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.center().y,
        Stroke::new(1.0_f32, BORDER),
    );
}

fn row(ui: &mut Ui, title: &str, description: &str, control: impl FnOnce(&mut Ui)) {
    let width = ui.available_width();
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new((width - 212.0).max(140.0), 34.0),
            Layout::top_down(Align::Min),
            |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(RichText::new(title).font(FontId::proportional(13.0)));
                if !description.is_empty() {
                    ui.label(RichText::new(description).size(12.0).color(MUTED));
                }
            },
        );
        ui.with_layout(Layout::right_to_left(Align::Center), control);
    });
}

fn toggle(ui: &mut Ui, value: &mut bool, label: &str) {
    let (rect, mut response) = ui.allocate_exact_size(Vec2::new(34.0, 19.0), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, *value, label)
    });
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        ui.painter().rect_filled(
            rect,
            10,
            if *value {
                PRIMARY
            } else {
                Color32::from_gray(0xd4)
            },
        );
        let x = if *value {
            rect.right() - 9.5
        } else {
            rect.left() + 9.5
        };
        ui.painter()
            .circle_filled(egui::pos2(x, rect.center().y), 7.0, PAPER);
    }
}

fn choice<T: Copy + PartialEq>(
    ui: &mut Ui,
    id: &'static str,
    value: &mut T,
    values: &[(T, &'static str)],
) {
    let selected = values
        .iter()
        .find(|(key, _)| key == value)
        .map_or("", |(_, label)| *label);
    egui::ComboBox::from_id_salt(id)
        .selected_text(selected)
        .width(138.0)
        .show_ui(ui, |ui| {
            for &(key, label) in values {
                ui.selectable_value(value, key, label);
            }
        });
}
