//! Material 3 + Tokyo Night Concurrent Grab Control Console.

use chrono::{FixedOffset, Local, NaiveDateTime, TimeZone};
use eframe::egui::{self, Align, CornerRadius, Layout, RichText, Stroke};

fn beijing_offset() -> FixedOffset {
    FixedOffset::east_opt(8 * 3600).expect("valid UTC+8 offset")
}

use crate::models::{GrabConfig, GrabMode, GrabSnapshot, GrabState};
use crate::ui::components::{
    m3_card, m3_danger_button, m3_filled_button, m3_outlined_button, m3_segmented_2,
    m3_status_pill, m3_switch, m3_text_input, m3_tonal_button,
};
use crate::ui::theme::TN;

pub enum GrabAction {
    None,
    Start(GrabConfig),
    Stop,
    LiveModeChanged(GrabMode),
    SyncClock,
    ExportLogs,
}

pub struct GrabViewState {
    pub config: GrabConfig,
    pub scavenge_mode: bool,
    pub sched_enabled: bool,
    pub sched_time_text: String,
    pub running: bool,
    pub countdown_sec: Option<f64>,
    pub snapshots: Vec<GrabSnapshot>,
    pub logs: Vec<String>,
}

impl GrabViewState {
    pub fn from_config(cfg: GrabConfig) -> Self {
        let default_dt = (Local::now().with_timezone(&beijing_offset()) + chrono::Duration::seconds(15))
            .format("%Y-%m-%d %H:%M:%S")
            .to_string();
        Self {
            scavenge_mode: cfg.mode == GrabMode::Scavenge,
            config: cfg,
            sched_enabled: false,
            sched_time_text: default_dt,
            running: false,
            countdown_sec: None,
            snapshots: Vec::new(),
            logs: Vec::new(),
        }
    }

    pub fn set_default_launch_time(&mut self, begin_time: &str) {
        let cst = beijing_offset();
        let now_cst = Local::now().with_timezone(&cst);
        for fmt in ["%Y-%m-%d %H:%M:%S", "%Y/%m/%d %H:%M:%S"] {
            if let Ok(naive) = NaiveDateTime::parse_from_str(begin_time.trim(), fmt) {
                if let Some(dt) = cst.from_local_datetime(&naive).single() {
                    if dt > now_cst - chrono::Duration::seconds(5) {
                        self.sched_time_text = dt.format("%Y-%m-%d %H:%M:%S").to_string();
                        return;
                    }
                }
            }
        }
    }

    pub fn upsert_snapshot(&mut self, snap: GrabSnapshot) {
        if let Some(existing) = self.snapshots.iter_mut().find(|s| s.course_id == snap.course_id) {
            if snap.version >= existing.version {
                *existing = snap;
            }
        } else {
            self.snapshots.push(snap);
            self.snapshots.sort_by_key(|s| std::cmp::Reverse(s.priority));
        }
    }

    pub fn push_log(&mut self, msg: impl Into<String>) {
        let ts = Local::now().format("%H:%M:%S%.3f");
        self.logs.push(format!("[{ts}] {}", msg.into()));
        if self.logs.len() > 1500 {
            let drain = self.logs.len() - 1200;
            self.logs.drain(0..drain);
        }
    }

    pub fn build_runtime_config(&self, server_offset_ms: f64) -> Result<GrabConfig, String> {
        let mut cfg = self.config.clone();
        cfg.mode = if self.scavenge_mode { GrabMode::Scavenge } else { GrabMode::Rush };
        cfg.server_offset_ms = server_offset_ms;
        cfg.rush_interval_max_ms = cfg.rush_interval_max_ms.max(cfg.rush_interval_min_ms);
        cfg.scavenge_interval_max_ms = cfg.scavenge_interval_max_ms.max(cfg.scavenge_interval_min_ms);
        cfg.scheduled_start_ts = if self.sched_enabled {
            let cst = beijing_offset();
            let mut parsed = None;
            for fmt in ["%Y-%m-%d %H:%M:%S", "%Y/%m/%d %H:%M:%S"] {
                if let Ok(naive) = NaiveDateTime::parse_from_str(self.sched_time_text.trim(), fmt) {
                    if let Some(dt) = cst.from_local_datetime(&naive).single() {
                        parsed = Some(dt.timestamp() as f64);
                        break;
                    }
                }
            }
            Some(parsed.ok_or_else(|| "定时开抢时间格式错误，请使用北京时间 YYYY-MM-DD HH:MM:SS".to_string())?)
        } else {
            None
        };
        Ok(cfg)
    }
}

pub fn render_grab_view(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    st: &mut GrabViewState,
    server_offset_ms: f64,
) -> GrabAction {
    let mut action = GrabAction::None;

    ui.horizontal(|ui| {
        ui.label(
            RichText::new("并发智能抢课控制台")
                .color(TN::ON_SURFACE_BRIGHT)
                .size(19.0)
                .strong(),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if let Some(rem) = st.countdown_sec {
                let text = if rem <= 0.02 {
                    "🚀 正在开火！".to_string()
                } else {
                    let mins = (rem / 60.0).floor() as u64;
                    let secs = rem - (mins as f64 * 60.0);
                    format!("⏱ 倒计时 {mins:02}:{secs:05.2}")
                };
                m3_status_pill(ui, &text, TN::TERTIARY_CONTAINER, TN::TERTIARY);
            } else if st.running {
                m3_status_pill(ui, "并发执行中…", TN::PRIMARY_CONTAINER, TN::PRIMARY);
            }
        });
    });
    ui.add_space(6.0);

    // Control Card
    m3_card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("抢课策略：").color(TN::ON_SURFACE_VARIANT));
            if m3_segmented_2(ui, "开抢突击", "捡漏挂机", &mut st.scavenge_mode) {
                let new_mode = if st.scavenge_mode { GrabMode::Scavenge } else { GrabMode::Rush };
                st.config.mode = new_mode;
                if st.running {
                    action = GrabAction::LiveModeChanged(new_mode);
                }
            }
            ui.add_space(12.0);
            ui.add_enabled_ui(!st.running, |ui| {
                ui.label(RichText::new("并发数").color(TN::ON_SURFACE_VARIANT));
                ui.add(egui::Slider::new(&mut st.config.max_concurrency, 1..=30).show_value(true));
                ui.label(RichText::new("(推荐 2~4)").color(TN::ON_SURFACE_MUTED).size(11.5));
                ui.label(RichText::new("每课通道").color(TN::ON_SURFACE_VARIANT));
                ui.add(egui::DragValue::new(&mut st.config.lanes_per_course).range(1..=3));
            });
        });

        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("开抢间隔(ms)：").color(TN::ON_SURFACE_VARIANT));
            ui.add(egui::DragValue::new(&mut st.config.rush_interval_min_ms).range(15..=2000));
            ui.label("~");
            ui.add(egui::DragValue::new(&mut st.config.rush_interval_max_ms).range(20..=3000));
            ui.add_space(12.0);
            ui.label(RichText::new("捡漏间隔(ms)：").color(TN::ON_SURFACE_VARIANT));
            ui.add(egui::DragValue::new(&mut st.config.scavenge_interval_min_ms).range(50..=5000));
            ui.label("~");
            ui.add(egui::DragValue::new(&mut st.config.scavenge_interval_max_ms).range(100..=10000));
        });

        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            m3_switch(ui, &mut st.config.conflict_aware_pruning, "抢到高优先级自动跳过冲突备选");
            ui.add_space(8.0);
            m3_switch(ui, &mut st.config.skip_selected_conflicts, "启动跳过与已选冲突项");
            ui.add_space(8.0);
            m3_switch(ui, &mut st.config.auto_confirm_301, "自动通过 301 确认");
            ui.add_space(8.0);
            m3_switch(ui, &mut st.config.verify_success_via_selected, "入队后二次核验已选结果");
        });

        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(!st.running, |ui| {
                m3_switch(
                    ui,
                    &mut st.config.auto_promote_direct_to_favorite,
                    "直选通道故障时自动补位转收藏",
                )
                .on_hover_text("仅在直选遇到 404 或刷新秘钥后仍报参数校验不通过时触发，绝不因容量满/冲突/429 触发。");
                ui.add_space(8.0);
                ui.add_enabled_ui(st.config.auto_promote_direct_to_favorite, |ui| {
                    m3_switch(
                        ui,
                        &mut st.config.auto_unfavorite_enrolled_for_slot,
                        "允许取消已选课收藏腾位（不退课）",
                    )
                    .on_hover_text("仅对已通过 /elective/select 核验已选的课程调用 /sc/clazz/del 取消收藏；绝不调用退课接口。建议先手动干跑确认 sc/clazz/del 有效。");
                });
            });
        });

        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(!st.running, |ui| {
                m3_switch(ui, &mut st.sched_enabled, "定时准点开抢 (UTC+8)");
                ui.add_enabled_ui(st.sched_enabled, |ui| {
                    m3_text_input(ui, &mut st.sched_time_text, "北京时间 YYYY-MM-DD HH:MM:SS", 190.0, false);
                });
            });
            if m3_tonal_button(ui, "同步时钟").clicked() {
                action = GrabAction::SyncClock;
            }
            m3_status_pill(
                ui,
                &format!("偏移 {:+.0}ms", server_offset_ms),
                TN::SURFACE_HIGH,
                TN::TERTIARY,
            );

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(st.running, |ui| {
                    if m3_danger_button(ui, "停止").clicked() {
                        action = GrabAction::Stop;
                    }
                });
                ui.add_enabled_ui(!st.running, |ui| {
                    if m3_filled_button(ui, "开始并发抢课").clicked() {
                        match st.build_runtime_config(server_offset_ms) {
                            Ok(cfg) => action = GrabAction::Start(cfg),
                            Err(err) => st.push_log(format!("配置错误：{err}")),
                        }
                    }
                });
            });
        });
    });

    ui.add_space(8.0);

    // Split vertical space between progress cards and log console
    let rem_h = ui.available_height().max(240.0);
    let prog_h = (rem_h * 0.56).max(140.0);
    let log_h = (rem_h - prog_h - 40.0).max(90.0);

    // Live Progress Cards
    m3_card(ui, |ui| {
        ui.label(
            RichText::new(format!("实时进度（{} 门任务）", st.snapshots.len()))
                .color(TN::ON_SURFACE_BRIGHT)
                .strong(),
        );
        ui.add_space(4.0);
        egui::ScrollArea::vertical()
            .id_salt("grab_progress")
            .max_height(prog_h - 44.0)
            .show(ui, |ui| {
                if st.snapshots.is_empty() {
                    ui.label(
                        RichText::new("点击「开始并发抢课」或左侧导航栏 FAB 按钮启动任务。")
                            .color(TN::ON_SURFACE_MUTED),
                    );
                    return;
                }
                for snap in &st.snapshots {
                    let (bg, fg) = match snap.state {
                        GrabState::Succeeded => (TN::SUCCESS_CONTAINER, TN::SUCCESS),
                        GrabState::Unverified | GrabState::SkippedConflict => {
                            (TN::WARNING_CONTAINER, TN::WARNING)
                        }
                        GrabState::Failed => (TN::ERROR_CONTAINER, TN::ERROR),
                        GrabState::Racing | GrabState::BackingOff => (TN::TERTIARY_CONTAINER, TN::TERTIARY),
                        GrabState::Waiting | GrabState::Cancelled => (TN::SURFACE_HIGH, TN::ON_SURFACE_VARIANT),
                    };
                    egui::Frame::new()
                        .fill(TN::SURFACE_HIGH)
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(egui::Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                m3_status_pill(ui, &format!("P{}", snap.priority), TN::PRIMARY_CONTAINER, TN::PRIMARY);
                                m3_status_pill(ui, snap.state.label(), bg, fg);
                                ui.label(RichText::new(&snap.course_name).color(TN::ON_SURFACE_BRIGHT).strong());
                                m3_status_pill(ui, snap.channel.label(), TN::SURFACE, TN::ON_SURFACE_MUTED);
                                ui.label(
                                    RichText::new(format!("{}次 · {:.2}s", snap.attempts, snap.elapsed_sec))
                                        .color(TN::ON_SURFACE_VARIANT)
                                        .size(12.0),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let msg_color = if snap.state == GrabState::Unverified {
                                        TN::WARNING
                                    } else {
                                        TN::ON_SURFACE_VARIANT
                                    };
                                    let lbl = ui.label(
                                        RichText::new(&snap.message)
                                            .color(msg_color)
                                            .size(12.0),
                                    );
                                    if snap.state == GrabState::Unverified {
                                        lbl.on_hover_text("核验超时，请立即到官方浏览器刷新已选列表确认。");
                                    }
                                });
                            });
                        });
                    ui.add_space(4.0);
                }
            });
    });

    ui.add_space(6.0);

    // Tokyo Night Log Console
    egui::Frame::new()
        .fill(TN::SURFACE_LOW)
        .stroke(Stroke::new(1.0_f32, TN::SURFACE_HIGHEST))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("运行日志").color(TN::ON_SURFACE_BRIGHT).strong().size(13.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if m3_outlined_button(ui, "清空").clicked() {
                        st.logs.clear();
                    }
                    if m3_outlined_button(ui, "复制").clicked() {
                        ctx.copy_text(st.logs.join("\n"));
                    }
                    if m3_tonal_button(ui, "导出文件").clicked() {
                        action = GrabAction::ExportLogs;
                    }
                });
            });
            egui::ScrollArea::vertical()
                .id_salt("grab_logs")
                .stick_to_bottom(true)
                .max_height(log_h)
                .show(ui, |ui| {
                    for line in &st.logs {
                        let color = if line.contains("✔") {
                            TN::SUCCESS
                        } else if line.contains("⇄") || line.contains("⚠") {
                            TN::WARNING
                        } else if line.contains("✖") || line.contains("错误") || line.contains("异常") {
                            TN::ERROR
                        } else {
                            TN::ON_SURFACE_VARIANT
                        };
                        ui.label(RichText::new(line).monospace().color(color).size(11.5));
                    }
                });
        });

    action
}
