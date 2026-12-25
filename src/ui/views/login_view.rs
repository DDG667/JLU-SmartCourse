//! Material 3 + Tokyo Night Login View (Password+Captcha, Browser Token Import, Offline Demo).

use eframe::egui::{self, Align, Color32, CornerRadius, Layout, RichText, Sense, Stroke, TextureHandle, Vec2};

use crate::ui::components::{
    m3_card, m3_filled_button, m3_outlined_button, m3_segmented_2, m3_status_pill, m3_success_button,
    m3_switch, m3_tinted_card, m3_tonal_button,
};
use crate::ui::theme::TN;

pub const LOGIN_URL: &str = "https://icourses.jlu.edu.cn/xsxk/profile/index.html";
pub const CONSOLE_SNIPPET: &str = "copy(sessionStorage.getItem('token'))";

pub enum LoginAction {
    None,
    RefreshCaptcha,
    PasswordLogin {
        username: String,
        password: String,
        captcha: String,
        remember_user: bool,
        remember_password: bool,
    },
    TokenLogin {
        token: String,
        cookie: String,
    },
    EnterDemo,
}

pub struct LoginViewState {
    pub use_token_tab: bool,
    pub username: String,
    pub password: String,
    pub captcha: String,
    pub remember_user: bool,
    pub remember_password: bool,
    pub show_password: bool,
    pub token: String,
    pub cookie: String,
    pub status_msg: String,
    pub status_is_error: bool,
    pub busy: bool,
    pub captcha_texture: Option<TextureHandle>,
    pub loaded_font_name: Option<String>,
}

impl Default for LoginViewState {
    fn default() -> Self {
        Self {
            use_token_tab: false,
            username: String::new(),
            password: String::new(),
            captcha: String::new(),
            remember_user: true,
            remember_password: false,
            show_password: false,
            token: String::new(),
            cookie: String::new(),
            status_msg: "正在获取验证码…".into(),
            status_is_error: false,
            busy: false,
            captcha_texture: None,
            loaded_font_name: None,
        }
    }
}

pub fn render_login_view(ui: &mut egui::Ui, ctx: &egui::Context, st: &mut LoginViewState) -> LoginAction {
    let mut action = LoginAction::None;

    ui.vertical_centered(|ui| {
        ui.add_space(28.0);
        ui.allocate_ui_with_layout(
            Vec2::new(520.0, ui.available_height()),
            Layout::top_down(Align::LEFT),
            |ui| {
                // App Hero Header
                ui.horizontal(|ui| {
                    m3_status_pill(ui, "JLU v2.0 Rust", TN::PRIMARY_CONTAINER, TN::PRIMARY);
                    m3_status_pill(ui, "Material 3 · Tokyo Night", TN::SECONDARY_CONTAINER, TN::SECONDARY);
                    m3_status_pill(ui, "GPLv3", TN::SURFACE_HIGH, TN::ON_SURFACE_VARIANT);
                });
                ui.add_space(6.0);
                ui.label(
                    RichText::new("吉林大学智能选课抢课软件")
                        .color(TN::ON_SURFACE_BRIGHT)
                        .size(24.0)
                        .strong(),
                );
                ui.label(
                    RichText::new("无限本地清单 · 全量双维度冲突检测 · Tokio 原生并发 · 定时准点开抢")
                        .color(TN::ON_SURFACE_VARIANT)
                        .size(13.0),
                );
                ui.add_space(16.0);

                // Main Login M3 Card
                m3_card(ui, |ui| {
                    m3_segmented_2(
                        ui,
                        "学号密码登录",
                        "浏览器辅助 (Token)",
                        &mut st.use_token_tab,
                    );
                    ui.add_space(14.0);

                    if !st.use_token_tab {
                        ui.label(RichText::new("学号").color(TN::ON_SURFACE_VARIANT).size(12.5));
                        ui.add_sized(
                            [ui.available_width(), 36.0],
                            egui::TextEdit::singleline(&mut st.username).hint_text("请输入学号（如 2024000101）"),
                        );
                        ui.add_space(8.0);

                        ui.label(RichText::new("密码").color(TN::ON_SURFACE_VARIANT).size(12.5));
                        ui.horizontal(|ui| {
                            let pwd_w = (ui.available_width() - 68.0).max(160.0);
                            ui.add_sized(
                                [pwd_w, 36.0],
                                egui::TextEdit::singleline(&mut st.password)
                                    .password(!st.show_password)
                                    .hint_text("请输入选课系统密码"),
                            );
                            let toggle_lbl = if st.show_password { "隐藏" } else { "显示" };
                            if ui
                                .add_sized(
                                    [60.0, 36.0],
                                    egui::Button::new(RichText::new(toggle_lbl).color(TN::ON_SURFACE_VARIANT).size(12.0))
                                        .fill(TN::SURFACE_HIGH)
                                        .stroke(Stroke::new(1.0_f32, TN::OUTLINE_VARIANT))
                                        .corner_radius(CornerRadius::same(14)),
                                )
                                .clicked()
                            {
                                st.show_password = !st.show_password;
                            }
                        });
                        ui.add_space(8.0);

                        ui.label(RichText::new("验证码（点击右侧图片可刷新）").color(TN::ON_SURFACE_VARIANT).size(12.5));
                        ui.horizontal(|ui| {
                            let cap_box_w = 132.0;
                            let input_w = (ui.available_width() - cap_box_w - 8.0).max(140.0);
                            let enter = ui
                                .add_sized(
                                    [input_w, 38.0],
                                    egui::TextEdit::singleline(&mut st.captcha).hint_text("输入右侧验证码"),
                                )
                                .lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter));

                            let cap_rect = egui::Frame::new()
                                .fill(TN::SURFACE_HIGH)
                                .stroke(Stroke::new(1.0_f32, TN::OUTLINE_VARIANT))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(egui::Margin::same(2))
                                .show(ui, |ui| {
                                    if let Some(ref tex) = st.captcha_texture {
                                        ui.add(
                                            egui::Image::new(tex)
                                                .fit_to_exact_size(Vec2::new(cap_box_w - 6.0, 32.0))
                                                .sense(Sense::click()),
                                        )
                                    } else {
                                        ui.add_sized(
                                            [cap_box_w - 6.0, 32.0],
                                            egui::Button::new(RichText::new("点击刷新").color(TN::PRIMARY).size(12.0))
                                                .fill(Color32::TRANSPARENT)
                                                .stroke(Stroke::NONE),
                                        )
                                    }
                                })
                                .inner;
                            if cap_rect.clicked() && !st.busy {
                                action = LoginAction::RefreshCaptcha;
                            }

                            if enter && !st.busy {
                                action = LoginAction::PasswordLogin {
                                    username: st.username.clone(),
                                    password: st.password.clone(),
                                    captcha: st.captcha.clone(),
                                    remember_user: st.remember_user,
                                    remember_password: st.remember_password,
                                };
                            }
                        });

                        ui.add_space(10.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 16.0;
                            if m3_switch(ui, &mut st.remember_user, "记住学号").changed() && !st.remember_user {
                                st.remember_password = false;
                            }
                            if m3_switch(ui, &mut st.remember_password, "保存密码（本地加密）").changed()
                                && st.remember_password
                            {
                                st.remember_user = true;
                            }
                        });
                        ui.add_space(12.0);

                        ui.add_enabled_ui(!st.busy, |ui| {
                            let btn = egui::Button::new(
                                RichText::new(if st.busy { "登录中…" } else { "登录选课系统" })
                                    .color(TN::ON_PRIMARY)
                                    .strong()
                                    .size(14.0),
                            )
                            .fill(TN::PRIMARY)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(20))
                            .min_size(Vec2::new(ui.available_width(), 40.0));
                            if ui.add(btn).clicked() {
                                action = LoginAction::PasswordLogin {
                                    username: st.username.clone(),
                                    password: st.password.clone(),
                                    captcha: st.captcha.clone(),
                                    remember_user: st.remember_user,
                                    remember_password: st.remember_password,
                                };
                            }
                        });
                    } else {
                        ui.label(
                            RichText::new("若验证码异常或学校启用了统一认证页面，请先在系统浏览器登录选课官网，然后导入 Token：")
                                .color(TN::ON_SURFACE_VARIANT)
                                .size(12.5),
                        );
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if m3_tonal_button(ui, "1. 打开选课网页登录").clicked() {
                                let _ = open::that(LOGIN_URL);
                                st.status_msg = "已在浏览器打开选课网页，登录后按 F12 运行提取指令。".into();
                                st.status_is_error = false;
                            }
                            if m3_outlined_button(ui, "复制提取指令").clicked() {
                                ctx.copy_text(CONSOLE_SNIPPET.to_string());
                                st.status_msg = "已复制提取指令！在 F12 Console 粘贴回车即可复制 Token。".into();
                                st.status_is_error = false;
                            }
                        });
                        ui.add_space(6.0);
                        egui::Frame::new()
                            .fill(TN::SURFACE_LOW)
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(egui::Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.set_min_width((ui.available_width() - 20.0).max(0.0));
                                ui.label(RichText::new(CONSOLE_SNIPPET).monospace().color(TN::TERTIARY).size(12.0));
                            });
                        ui.add_space(8.0);

                        ui.label(RichText::new("2. Authorization Token（必填）").color(TN::ON_SURFACE_VARIANT).size(12.5));
                        ui.add_sized(
                            [ui.available_width(), 64.0],
                            egui::TextEdit::multiline(&mut st.token)
                                .hint_text("粘贴 sessionStorage.getItem('token') 的值…"),
                        );
                        ui.add_space(6.0);
                        ui.label(RichText::new("Cookie（可选，通常留空）").color(TN::ON_SURFACE_VARIANT).size(12.5));
                        ui.add_sized(
                            [ui.available_width(), 34.0],
                            egui::TextEdit::singleline(&mut st.cookie).hint_text("可选"),
                        );
                        ui.add_space(10.0);

                        ui.add_enabled_ui(!st.busy, |ui| {
                            if ui
                                .add_sized([ui.available_width(), 40.0], |ui: &mut egui::Ui| {
                                    m3_filled_button(ui, if st.busy { "验证中…" } else { "使用 Token 登录" })
                                })
                                .clicked()
                            {
                                action = LoginAction::TokenLogin {
                                    token: st.token.clone(),
                                    cookie: st.cookie.clone(),
                                };
                            }
                        });
                    }

                    if !st.status_msg.is_empty() {
                        ui.add_space(8.0);
                        let color = if st.status_is_error { TN::ERROR } else { TN::ON_SURFACE_VARIANT };
                        ui.label(RichText::new(&st.status_msg).color(color).size(12.5));
                    }
                });

                ui.add_space(14.0);

                // Offline Demo Card (strictly bounded left column so text never overlaps button)
                m3_tinted_card(
                    ui,
                    TN::SUCCESS_CONTAINER,
                    Color32::from_rgba_unmultiplied(0x9e, 0xce, 0x6a, 80),
                    |ui| {
                        ui.horizontal(|ui| {
                            let left_w = (ui.available_width() - 138.0).max(180.0);
                            ui.allocate_ui_with_layout(
                                Vec2::new(left_w, 0.0),
                                Layout::top_down(Align::LEFT),
                                |ui| {
                                    ui.set_max_width(left_w);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new("无校园网 / 先体验全套功能？")
                                                .color(TN::ON_SURFACE_BRIGHT)
                                                .strong(),
                                        )
                                        .wrap(),
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new("内置 18 门模拟课程、单双周冲突、互冲收藏与捡漏场景，零风险演练。")
                                                .color(TN::ON_SURFACE_VARIANT)
                                                .size(12.0),
                                        )
                                        .wrap(),
                                    );
                                },
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if m3_success_button(ui, "离线模拟演练").clicked() && !st.busy {
                                    action = LoginAction::EnterDemo;
                                }
                            });
                        });
                    },
                );
            },
        );
    });

    action
}
