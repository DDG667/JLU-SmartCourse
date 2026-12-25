//! Material 3 + Tokyo Night System Settings & Preferences view.

use std::path::Path;

use eframe::egui::{self, Align, Layout, RichText};

use crate::core::storage::AppSettings;
use crate::models::{GrabChannel, GrabConfig};
use crate::ui::components::{
    m3_card, m3_confirm_dialog, m3_danger_button, m3_filter_chip, m3_outlined_button,
    m3_segmented_2, m3_status_pill, m3_switch, m3_tonal_button,
};
use crate::ui::theme::TN;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PendingSettingsConfirm {
    ClearSavedPassword,
    ResetDefaults,
}

pub struct SettingsViewState {
    pub draft_scale: f32,
    pub pending_confirm: Option<PendingSettingsConfirm>,
}

impl SettingsViewState {
    pub fn new(scale: f32) -> Self {
        Self {
            draft_scale: scale.clamp(0.75, 1.60),
            pending_confirm: None,
        }
    }
}

pub enum SettingsAction {
    None,
    Changed,
    ApplyZoom(f32),
    ClearSavedPassword,
    OpenDataDir,
    ResetDefaults,
}

pub struct SettingsContext<'a> {
    pub data_dir: &'a Path,
    pub loaded_font: Option<&'a str>,
    pub is_grab_running: bool,
}

pub fn render_settings_view(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    st: &mut SettingsViewState,
    settings: &mut AppSettings,
    grab_cfg: &mut GrabConfig,
    meta: SettingsContext<'_>,
) -> SettingsAction {
    let data_dir = meta.data_dir;
    let loaded_font = meta.loaded_font;
    let is_grab_running = meta.is_grab_running;
    let mut action = SettingsAction::None;
    let panel_w = ui.available_width();

    ui.horizontal(|ui| {
        ui.label(
            RichText::new("系统设置与偏好")
                .color(TN::ON_SURFACE_BRIGHT)
                .size(19.0)
                .strong(),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            m3_status_pill(ui, "实时生效 · 自动保存", TN::SUCCESS_CONTAINER, TN::SUCCESS);
        });
    });
    ui.add_space(6.0);

    egui::ScrollArea::vertical()
        .id_salt("settings_scroll")
        .max_width(panel_w)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let content_w = (panel_w - 14.0).max(400.0);
            ui.vertical(|ui| {
                ui.set_min_width(content_w);
                ui.set_max_width(content_w);

                // Card 1: Display & Interaction
                m3_card(ui, |ui| {
                    ui.label(
                        RichText::new("显示与交互体验")
                            .color(TN::ON_SURFACE_BRIGHT)
                            .size(15.0)
                            .strong(),
                    );
                    ui.add_space(8.0);

                    // UI Zoom
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("界面缩放比例：").color(TN::ON_SURFACE));
                        if m3_outlined_button(ui, "-").clicked() {
                            let z = (settings.ui_scale - 0.05).clamp(0.75, 1.60);
                            st.draft_scale = z;
                            action = SettingsAction::ApplyZoom(z);
                        }
                        let slider = ui.add(
                            egui::Slider::new(&mut st.draft_scale, 0.75..=1.60)
                                .step_by(0.05)
                                .custom_formatter(|v, _| format!("{:.0}%", v * 100.0))
                                .show_value(true),
                        );
                        if (slider.drag_stopped() || slider.lost_focus())
                            && matches!(action, SettingsAction::None)
                        {
                            let z = st.draft_scale.clamp(0.75, 1.60);
                            if (z - settings.ui_scale).abs() > 0.001 {
                                action = SettingsAction::ApplyZoom(z);
                            }
                        }
                        if m3_outlined_button(ui, "+").clicked() {
                            let z = (settings.ui_scale + 0.05).clamp(0.75, 1.60);
                            st.draft_scale = z;
                            action = SettingsAction::ApplyZoom(z);
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        for preset in [0.85_f32, 1.00_f32, 1.15_f32, 1.25_f32, 1.40_f32] {
                            let selected = (settings.ui_scale - preset).abs() < 0.02;
                            if m3_filter_chip(ui, &format!("{:.0}%", preset * 100.0), selected)
                                .clicked()
                            {
                                st.draft_scale = preset;
                                action = SettingsAction::ApplyZoom(preset);
                            }
                        }
                    });
                    ui.label(
                        RichText::new("提示：拖动滑块松手后立即生效，也支持直接点击预设比例。")
                            .color(TN::ON_SURFACE_MUTED)
                            .size(11.5),
                    );
                    ui.add_space(12.0);

                    // Scroll wheel speed
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("滚轮滚动速度：").color(TN::ON_SURFACE));
                        let speed_resp = ui.add(
                            egui::Slider::new(&mut settings.scroll_speed, 0.4..=5.0)
                                .step_by(0.1)
                                .suffix("x")
                                .show_value(true),
                        );
                        if speed_resp.changed() && matches!(action, SettingsAction::None) {
                            action = SettingsAction::Changed;
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        for preset in [0.8_f32, 1.0_f32, 1.5_f32, 2.0_f32, 3.0_f32] {
                            let selected = (settings.scroll_speed - preset).abs() < 0.05;
                            if m3_filter_chip(ui, &format!("{preset:.1}x"), selected).clicked() {
                                settings.scroll_speed = preset;
                                if matches!(action, SettingsAction::None) {
                                    action = SettingsAction::Changed;
                                }
                            }
                        }
                    });
                    ui.label(
                        RichText::new("同时作用于鼠标滚轮与触控板（Windows / Linux X11 & Wayland）。")
                            .color(TN::ON_SURFACE_MUTED)
                            .size(11.5),
                    );
                    ui.add_space(12.0);

                    // UI density
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("界面密度：").color(TN::ON_SURFACE));
                        if m3_segmented_2(ui, "标准舒适", "紧凑高效", &mut settings.compact_ui)
                            && matches!(action, SettingsAction::None)
                        {
                            action = SettingsAction::Changed;
                        }
                    });
                    ui.add_space(8.0);

                    // Scrollbar visibility
                    if m3_switch(
                        ui,
                        &mut settings.always_show_scrollbar,
                        "常驻显示滚动条（关闭则悬浮自动隐藏）",
                    )
                    .changed()
                        && matches!(action, SettingsAction::None)
                    {
                        action = SettingsAction::Changed;
                    }
                    ui.add_space(6.0);
                    if m3_switch(
                        ui,
                        &mut settings.verify_ssl,
                        "校验 HTTPS 证书（严格 TLS，推荐开启）",
                    )
                    .on_hover_text("默认开启以防止校园网中间人攻击；仅当校内代理/自签名证书导致无法连接时再临时关闭（重登生效）。")
                    .changed()
                        && matches!(action, SettingsAction::None)
                    {
                        action = SettingsAction::Changed;
                    }
                    ui.add_space(6.0);
                    if m3_switch(
                        ui,
                        &mut settings.disable_drop_course,
                        "禁用退课操作（只读防误退锁）",
                    )
                    .on_hover_text("开启后将置灰「已选课程」页面的退选按钮并拦截退课请求，防止实盘期间误操作退课。")
                    .changed()
                        && matches!(action, SettingsAction::None)
                    {
                        action = SettingsAction::Changed;
                    }
                });

                ui.add_space(10.0);

                // Card 2: Selection & Grab Defaults
                m3_card(ui, |ui| {
                    ui.label(
                        RichText::new("选课与并发默认参数")
                            .color(TN::ON_SURFACE_BRIGHT)
                            .size(15.0)
                            .strong(),
                    );
                    ui.add_space(8.0);

                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("新增课程默认通道：").color(TN::ON_SURFACE));
                        let choices = [
                            (GrabChannel::Auto, "自动 (推荐)"),
                            (GrabChannel::Direct, "直选"),
                            (GrabChannel::Favorite, "收藏通道"),
                        ];
                        for (ch, lbl) in choices {
                            let selected = settings.default_channel == ch;
                            if m3_filter_chip(ui, lbl, selected)
                                .on_hover_text(ch.description())
                                .clicked()
                                && !selected
                            {
                                settings.default_channel = ch;
                                if matches!(action, SettingsAction::None) {
                                    action = SettingsAction::Changed;
                                }
                            }
                        }
                    });
                    ui.add_space(8.0);

                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("课程搜索每页显示条数：").color(TN::ON_SURFACE));
                        for size in [20usize, 30, 50, 100] {
                            let selected = settings.search_page_size == size;
                            if m3_filter_chip(ui, &format!("{size} 条"), selected).clicked()
                                && !selected
                            {
                                settings.search_page_size = size;
                                if matches!(action, SettingsAction::None) {
                                    action = SettingsAction::Changed;
                                }
                            }
                        }
                    });
                    ui.add_space(8.0);

                    ui.horizontal_wrapped(|ui| {
                        if m3_switch(ui, &mut settings.keepalive_enabled, "自动定时保活登录态")
                            .changed()
                            && matches!(action, SettingsAction::None)
                        {
                            action = SettingsAction::Changed;
                        }
                        ui.add_space(8.0);
                        ui.add_enabled_ui(settings.keepalive_enabled, |ui| {
                            ui.label(RichText::new("心跳间隔：").color(TN::ON_SURFACE_VARIANT));
                            if ui
                                .add(
                                    egui::DragValue::new(&mut settings.keepalive_interval_secs)
                                        .range(30..=300)
                                        .suffix(" 秒"),
                                )
                                .changed()
                                && matches!(action, SettingsAction::None)
                            {
                                action = SettingsAction::Changed;
                            }
                        });
                    });
                    ui.add_space(10.0);

                    ui.label(
                        RichText::new("默认并发抢课策略（与「并发抢课台」实时同步）：")
                            .color(TN::ON_SURFACE_VARIANT)
                            .size(12.5),
                    );
                    ui.add_space(4.0);
                    let mut cfg_changed = false;
                    ui.add_enabled_ui(!is_grab_running, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("最大并发数").color(TN::ON_SURFACE));
                            cfg_changed |= ui
                                .add(egui::Slider::new(&mut grab_cfg.max_concurrency, 1..=30).show_value(true))
                                .changed();
                            ui.label(RichText::new("(推荐 2~4)").color(TN::ON_SURFACE_MUTED).size(11.5));
                            ui.add_space(10.0);
                            ui.label(RichText::new("每课通道数").color(TN::ON_SURFACE));
                            cfg_changed |= ui
                                .add(egui::DragValue::new(&mut grab_cfg.lanes_per_course).range(1..=3))
                                .changed();
                        });
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            cfg_changed |= m3_switch(ui, &mut grab_cfg.auto_confirm_301, "自动通过 301 确认").changed();
                            ui.add_space(8.0);
                            cfg_changed |= m3_switch(
                                ui,
                                &mut grab_cfg.conflict_aware_pruning,
                                "抢到高优先级自动跳过冲突备选",
                            )
                            .changed();
                            ui.add_space(8.0);
                            cfg_changed |= m3_switch(
                                ui,
                                &mut grab_cfg.skip_selected_conflicts,
                                "启动跳过与已选冲突项",
                            )
                            .changed();
                        });
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            cfg_changed |= m3_switch(
                                ui,
                                &mut grab_cfg.auto_promote_direct_to_favorite,
                                "直选通道故障时自动补位转收藏",
                            )
                            .changed();
                            ui.add_space(8.0);
                            ui.add_enabled_ui(grab_cfg.auto_promote_direct_to_favorite, |ui| {
                                cfg_changed |= m3_switch(
                                    ui,
                                    &mut grab_cfg.auto_unfavorite_enrolled_for_slot,
                                    "允许取消已选课收藏腾位（不退课）",
                                )
                                .changed();
                            });
                            ui.add_space(8.0);
                            ui.label(RichText::new("收藏上限").color(TN::ON_SURFACE_VARIANT));
                            let mut fav_lim = grab_cfg.favorite_limit.unwrap_or(0);
                            if ui
                                .add(egui::DragValue::new(&mut fav_lim).range(0..=50))
                                .on_hover_text("0 表示自动依据服务端返回判断上限")
                                .changed()
                            {
                                grab_cfg.favorite_limit = if fav_lim == 0 { None } else { Some(fav_lim) };
                                cfg_changed = true;
                            }
                        });
                    });
                    if is_grab_running {
                        ui.label(
                            RichText::new("抢课任务运行中，请先停止后再调整并发参数。")
                                .color(TN::WARNING)
                                .size(11.5),
                        );
                    }
                    if cfg_changed {
                        settings.grab_config = grab_cfg.clone();
                        if matches!(action, SettingsAction::None) {
                            action = SettingsAction::Changed;
                        }
                    }
                });

                ui.add_space(10.0);

                // Card 3: Channel Guide
                m3_card(ui, |ui| {
                    ui.label(
                        RichText::new("抢课通道说明（自动 / 直选 / 收藏通道）")
                            .color(TN::ON_SURFACE_BRIGHT)
                            .size(15.0)
                            .strong(),
                    );
                    ui.add_space(8.0);
                    let rows = [
                        (GrabChannel::Auto, TN::PRIMARY_CONTAINER, TN::PRIMARY),
                        (GrabChannel::Direct, TN::SUCCESS_CONTAINER, TN::SUCCESS),
                        (GrabChannel::Favorite, TN::SECONDARY_CONTAINER, TN::SECONDARY),
                    ];
                    for (ch, bg, fg) in rows {
                        ui.horizontal_wrapped(|ui| {
                            m3_status_pill(ui, ch.label(), bg, fg);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(ch.description())
                                        .color(TN::ON_SURFACE_VARIANT)
                                        .size(12.5),
                                )
                                .wrap(),
                            );
                        });
                        ui.add_space(4.0);
                    }
                });

                ui.add_space(10.0);

                // Card 4: Local Data, Font & Credentials
                m3_card(ui, |ui| {
                    ui.label(
                        RichText::new("本地数据、字体与账号凭据")
                            .color(TN::ON_SURFACE_BRIGHT)
                            .size(15.0)
                            .strong(),
                    );
                    ui.add_space(6.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("数据目录：{}", data_dir.display()))
                                .color(TN::ON_SURFACE_MUTED)
                                .size(12.0),
                        )
                        .wrap(),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!(
                                "中文字体：{}",
                                loaded_font.unwrap_or("默认内建字体（未检测到系统 CJK 字体）")
                            ))
                            .color(TN::ON_SURFACE_MUTED)
                            .size(12.0),
                        )
                        .wrap(),
                    );
                    ui.add_space(10.0);
                    ui.horizontal_wrapped(|ui| {
                        if m3_tonal_button(ui, "打开数据目录").clicked() {
                            action = SettingsAction::OpenDataDir;
                        }
                        if m3_danger_button(ui, "清除已保存密码").clicked() {
                            st.pending_confirm = Some(PendingSettingsConfirm::ClearSavedPassword);
                        }
                        if m3_outlined_button(ui, "恢复默认设置").clicked() {
                            st.pending_confirm = Some(PendingSettingsConfirm::ResetDefaults);
                        }
                    });
                });

                ui.add_space(12.0);
            });
        });

    if let Some(pending) = st.pending_confirm {
        let res = match pending {
            PendingSettingsConfirm::ClearSavedPassword => m3_confirm_dialog(
                ctx,
                "confirm_clear_pwd",
                "确认清除已保存密码",
                "确定要清除本地加密保存的选课系统密码吗？\n下次登录需要重新输入密码。",
                None,
                "确认清除",
            ),
            PendingSettingsConfirm::ResetDefaults => m3_confirm_dialog(
                ctx,
                "confirm_reset_settings",
                "确认恢复默认设置",
                "确定要将缩放、滚动速度、界面密度及默认抢课策略恢复为默认值吗？\n（已保存的账号凭据与本地抢课清单会保留）",
                None,
                "确认恢复",
            ),
        };
        if let Some(confirmed) = res {
            if confirmed {
                action = match pending {
                    PendingSettingsConfirm::ClearSavedPassword => SettingsAction::ClearSavedPassword,
                    PendingSettingsConfirm::ResetDefaults => SettingsAction::ResetDefaults,
                };
            }
            st.pending_confirm = None;
        }
    }

    action
}
