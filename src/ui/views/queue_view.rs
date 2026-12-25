//! Material 3 Unlimited Local Grab Queue view + integrated Conflict-Free Solver Modal.

use eframe::egui::{self, Align, CornerRadius, Layout, RichText, Stroke, Vec2};

use crate::core::conflict_engine::{build_queue_conflict_report, solve_conflict_free_plans};
use crate::models::{Course, GrabChannel, GrabItem, SchedulePlan};
use crate::ui::components::{
    format_capacity_pill, m3_card, m3_confirm_dialog, m3_danger_button, m3_filled_button,
    m3_outlined_button, m3_segmented_2, m3_status_pill, m3_switch, m3_tinted_card, m3_tonal_button,
    truncate_chars,
};
use crate::ui::theme::TN;

#[derive(Clone)]
pub enum PendingQueueConfirm {
    Remove(Box<Course>),
    ClearAll(usize),
}

pub enum QueueAction {
    None,
    SyncFavorites,
    RefreshSecrets,
    DisableSelectedConflicts,
    GotoTimetable,
    ClearAll,
    Mutated,
    Move(String, i32),
    Remove(String),
    ApplyPlan(Vec<String>), // enabled course_ids
}

#[derive(Default)]
pub struct SolverModalState {
    pub open: bool,
    pub prefer_credits: bool,
    pub plans: Vec<SchedulePlan>,
    pub selected_plan_idx: usize,
}

impl SolverModalState {
    pub fn recompute(&mut self, selected: &[Course], candidates: &[GrabItem]) {
        self.plans = solve_conflict_free_plans(selected, candidates, 5, self.prefer_credits);
        self.selected_plan_idx = 0;
    }
}

pub fn render_queue_view(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    items: &mut [GrabItem],
    selected_courses: &[Course],
    fav_count: usize,
    solver: &mut SolverModalState,
    pending_confirm: &mut Option<PendingQueueConfirm>,
) -> QueueAction {
    let mut action = QueueAction::None;
    let panel_w = ui.available_width();

    let enabled_cnt = items.iter().filter(|it| it.enabled).count();
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("本地抢课清单（无限容量）")
                .color(TN::ON_SURFACE_BRIGHT)
                .size(19.0)
                .strong(),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            m3_status_pill(
                ui,
                &format!("官网收藏 {fav_count}"),
                TN::SURFACE_HIGH,
                TN::ON_SURFACE_VARIANT,
            );
            m3_status_pill(
                ui,
                &format!("启用 {enabled_cnt} / 共 {}", items.len()),
                TN::PRIMARY_CONTAINER,
                TN::PRIMARY,
            );
        });
    });
    ui.add_space(6.0);

    // Toolbar M3 Card
    m3_card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            if m3_filled_button(ui, "一键智能无冲突推荐").clicked() {
                solver.recompute(selected_courses, items);
                solver.open = true;
            }
            if m3_tonal_button(ui, "同步官网收藏").clicked() {
                action = QueueAction::SyncFavorites;
            }
            if m3_tonal_button(ui, "刷新秘钥与余量").clicked() {
                action = QueueAction::RefreshSecrets;
            }
            if m3_outlined_button(ui, "禁用已选冲突项").clicked() {
                action = QueueAction::DisableSelectedConflicts;
            }
            if m3_outlined_button(ui, "周课表冲突分析").clicked() {
                action = QueueAction::GotoTimetable;
            }
            ui.add_enabled_ui(!items.is_empty(), |ui| {
                if m3_danger_button(ui, "清空").clicked() {
                    *pending_confirm = Some(PendingQueueConfirm::ClearAll(items.len()));
                }
            });
        });
    });
    ui.add_space(8.0);

    let report = build_queue_conflict_report(selected_courses, items);
    let len = items.len();

    // Queue list
    let avail_h = (ui.available_height() - 62.0).max(160.0);
    egui::ScrollArea::vertical()
        .id_salt("queue_list_scroll")
        .max_height(avail_h)
        .max_width(panel_w)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if items.is_empty() {
                ui.add_space(28.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("抢课清单为空，请前往「课程搜索」添加课程或点击「同步官网收藏」。")
                            .color(TN::ON_SURFACE_MUTED),
                    );
                });
                return;
            }

            let card_outer_w = (panel_w - 12.0).max(460.0);
            let inner_w = (card_outer_w - 24.0).max(400.0);
            let switch_w = 42.0_f32;
            let right_w = 264.0_f32;
            let left_w = (inner_w - switch_w - right_w - 16.0).max(160.0);

            for (idx, it) in items.iter_mut().enumerate() {
                let cid = it.course.course_id.clone();
                let summary = report.per_course.get(&cid);

                egui::Frame::new()
                    .fill(if it.enabled { TN::SURFACE } else { TN::SURFACE_LOW })
                    .stroke(Stroke::new(
                        1.0_f32,
                        if it.enabled { TN::SURFACE_HIGHEST } else { TN::OUTLINE_VARIANT },
                    ))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(egui::Margin::symmetric(12, 9))
                    .show(ui, |ui| {
                        ui.set_min_width(inner_w);
                        ui.set_max_width(inner_w);
                        ui.horizontal(|ui| {
                            ui.allocate_ui_with_layout(
                                Vec2::new(switch_w, 42.0),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    if m3_switch(ui, &mut it.enabled, "").changed() {
                                        action = QueueAction::Mutated;
                                    }
                                },
                            );
                            let mid_resp = ui.allocate_ui_with_layout(
                                Vec2::new(left_w, 0.0),
                                Layout::top_down(Align::LEFT),
                                |ui| {
                                    ui.set_min_width(left_w);
                                    ui.set_max_width(left_w);
                                    ui.horizontal_wrapped(|ui| {
                                        m3_status_pill(
                                            ui,
                                            &format!("#{}", idx + 1),
                                            TN::PRIMARY_CONTAINER,
                                            TN::PRIMARY,
                                        );
                                        let title = if it.course.is_full() {
                                            format!("{} [满]", it.course.display_name())
                                        } else {
                                            it.course.display_name()
                                        };
                                        ui.label(
                                            RichText::new(title)
                                                .color(if it.enabled { TN::ON_SURFACE_BRIGHT } else { TN::ON_SURFACE_MUTED })
                                                .size(14.0)
                                                .strong(),
                                        );
                                        if let Some(sum) = summary {
                                            if !sum.selected_conflicts.is_empty() {
                                                let txt = format!("与已选冲突({})", sum.selected_conflicts.len());
                                                let tip = sum.selected_conflicts.iter().map(|d| d.summary()).collect::<Vec<_>>().join("\n");
                                                m3_status_pill(ui, &txt, TN::ERROR_CONTAINER, TN::ERROR)
                                                    .on_hover_text(tip);
                                            }
                                            if !sum.queue_conflicts.is_empty() {
                                                let txt = format!("清单互冲({})", sum.queue_conflicts.len());
                                                let tip = sum.queue_conflicts.iter().map(|d| d.summary()).collect::<Vec<_>>().join("\n");
                                                m3_status_pill(ui, &txt, TN::WARNING_CONTAINER, TN::WARNING)
                                                    .on_hover_text(tip);
                                            }
                                            if sum.selected_conflicts.is_empty() && sum.queue_conflicts.is_empty() {
                                                m3_status_pill(ui, "无冲突", TN::SUCCESS_CONTAINER, TN::SUCCESS);
                                            }
                                        }
                                    });
                                    let (cap_lbl, _, _) = format_capacity_pill(&it.course);
                                    let full_sched = it.course.schedule_summary();
                                    let (short_sched, was_trunc) = truncate_chars(&full_sched, 95);
                                    let sub_resp = ui.add(
                                        egui::Label::new(
                                            RichText::new(format!(
                                                "{} · {:.1}学分 · {} · {}",
                                                it.course.teacher,
                                                it.course.credits,
                                                cap_lbl,
                                                short_sched
                                            ))
                                            .color(TN::ON_SURFACE_VARIANT)
                                            .size(12.0),
                                        )
                                        .wrap(),
                                    );
                                    if was_trunc {
                                        sub_resp.on_hover_text(full_sched);
                                    }
                                },
                            );

                            let row_h = mid_resp.response.rect.height().max(36.0);
                            ui.allocate_ui_with_layout(
                                Vec2::new(right_w, row_h),
                                Layout::right_to_left(Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    if m3_danger_button(ui, "移除").clicked() {
                                        *pending_confirm = Some(PendingQueueConfirm::Remove(Box::new(it.course.clone())));
                                    }
                                    ui.add_enabled_ui(idx + 1 < len, |ui| {
                                        if m3_outlined_button(ui, "↓").clicked() {
                                            action = QueueAction::Move(cid.clone(), 1);
                                        }
                                    });
                                    ui.add_enabled_ui(idx > 0, |ui| {
                                        if m3_outlined_button(ui, "↑").clicked() {
                                            action = QueueAction::Move(cid.clone(), -1);
                                        }
                                    });
                                    let prev_ch = it.channel;
                                    let ch_resp = egui::ComboBox::from_id_salt(("ch", &cid))
                                        .selected_text(it.channel.label())
                                        .width(84.0)
                                        .show_ui(ui, |ui| {
                                            for ch in GrabChannel::ALL {
                                                ui.selectable_value(&mut it.channel, ch, ch.label())
                                                    .on_hover_text(ch.description());
                                            }
                                        });
                                    ch_resp.response.on_hover_text(it.channel.description());
                                    if it.channel != prev_ch {
                                        action = QueueAction::Mutated;
                                    }
                                },
                            );
                        });
                    });
                ui.add_space(5.0);
            }
        });

    // Bottom conflict summary banner
    ui.add_space(6.0);
    let sel_c = report.selected_conflict_count();
    let pair_c = report.total_pairs();
    let grp_c = report.groups.len();
    ui.allocate_ui_with_layout(
        Vec2::new(panel_w, 0.0),
        Layout::top_down(Align::LEFT),
        |ui| {
            ui.set_max_width(panel_w);
            if sel_c > 0 || pair_c > 0 {
                m3_tinted_card(ui, TN::WARNING_CONTAINER, TN::WARNING, |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!(
                                "⚠ 冲突分析：{sel_c} 门与已选课程冲突 · 清单内部存在 {pair_c} 对互冲（共 {grp_c} 个冲突组）。建议运行「一键智能无冲突推荐」或前往「周课表」查看。"
                            ))
                            .color(TN::WARNING)
                            .strong(),
                        )
                        .wrap(),
                    );
                });
            } else if !items.is_empty() {
                m3_tinted_card(ui, TN::SUCCESS_CONTAINER, TN::SUCCESS, |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new("✓ 当前本地抢课清单与已选课程零冲突，且清单内部任意两门课时间均不重叠。")
                                .color(TN::SUCCESS)
                                .strong(),
                        )
                        .wrap(),
                    );
                });
            }
        },
    );

    // M3 Conflict-Free Solver Modal
    if solver.open {
        let mut keep_open = true;
        egui::Window::new("智能无冲突组合求解器")
            .open(&mut keep_open)
            .collapsible(false)
            .resizable(true)
            .default_size(Vec2::new(760.0, 480.0))
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                if m3_segmented_2(ui, "按优先级权重最优", "按总学分最高", &mut solver.prefer_credits) {
                    solver.recompute(selected_courses, items);
                }
                ui.add_space(8.0);
                ui.label(
                    RichText::new(format!(
                        "已选 {} 门课，候选 {} 门课；自动排除冲突与重复课程号，给出 Top {} 无冲突方案：",
                        selected_courses.len(),
                        items.len(),
                        solver.plans.len()
                    ))
                    .color(TN::ON_SURFACE_VARIANT)
                    .size(12.5),
                );
                ui.add_space(8.0);

                ui.columns(2, |cols| {
                    cols[0].label(RichText::new("推荐方案").strong().color(TN::ON_SURFACE_BRIGHT));
                    egui::ScrollArea::vertical().id_salt("solver_plans").max_height(280.0).show(&mut cols[0], |ui| {
                        for (i, plan) in solver.plans.iter().enumerate() {
                            let active = solver.selected_plan_idx == i;
                            let fill = if active { TN::PRIMARY_CONTAINER } else { TN::SURFACE_HIGH };
                            let stroke = if active { Stroke::new(1.5_f32, TN::PRIMARY) } else { Stroke::new(1.0_f32, TN::OUTLINE_VARIANT) };
                            let resp = egui::Frame::new()
                                .fill(fill)
                                .stroke(stroke)
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(egui::Margin::same(10))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.label(
                                        RichText::new(format!(
                                            "方案 #{}{}",
                                            i + 1,
                                            if i == 0 { " (最优)" } else { "" }
                                        ))
                                        .color(TN::ON_SURFACE_BRIGHT)
                                        .strong(),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "入选 {} 门 · {:.1} 学分 · 优先级总分 {}",
                                            plan.items.len(),
                                            plan.total_credits,
                                            plan.total_priority
                                        ))
                                        .color(TN::ON_SURFACE_VARIANT)
                                        .size(12.0),
                                    );
                                })
                                .response
                                .interact(egui::Sense::click());
                            if resp.clicked() {
                                solver.selected_plan_idx = i;
                            }
                            ui.add_space(5.0);
                        }
                    });

                    cols[1].label(RichText::new("方案明细").strong().color(TN::ON_SURFACE_BRIGHT));
                    if let Some(plan) = solver.plans.get(solver.selected_plan_idx) {
                        egui::ScrollArea::vertical().id_salt("solver_detail").max_height(280.0).show(&mut cols[1], |ui| {
                            ui.label(RichText::new("✓ 入选（启用抢课）").color(TN::SUCCESS).strong());
                            for it in &plan.items {
                                ui.label(
                                    RichText::new(format!("• {} ({:.1}学分) — {}", it.course.display_name(), it.course.credits, it.course.schedule_summary()))
                                        .color(TN::ON_SURFACE)
                                        .size(12.0),
                                );
                            }
                            ui.add_space(8.0);
                            ui.label(RichText::new("✖ 排除（自动暂停）").color(TN::ERROR).strong());
                            for (it, reason) in &plan.excluded {
                                ui.label(
                                    RichText::new(format!("• {} — {reason}", it.course.display_name()))
                                        .color(TN::ON_SURFACE_VARIANT)
                                        .size(12.0),
                                );
                            }
                        });
                    }
                });

                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if let Some(plan) = solver.plans.get(solver.selected_plan_idx) {
                            if m3_filled_button(ui, "一键应用到抢课清单").clicked() {
                                let ids = plan.items.iter().map(|it| it.course.course_id.clone()).collect();
                                action = QueueAction::ApplyPlan(ids);
                                solver.open = false;
                            }
                        }
                        if m3_outlined_button(ui, "取消").clicked() {
                            solver.open = false;
                        }
                    });
                });
            });
        if !keep_open {
            solver.open = false;
        }
    }

    if let Some(pending) = pending_confirm.clone() {
        let res = match &pending {
            PendingQueueConfirm::Remove(c) => {
                let detail = format!(
                    "课程号：{} · {:.1}学分 · {}\n上课时间：{}",
                    c.course_code,
                    c.credits,
                    if c.teacher.is_empty() { "教师待定" } else { &c.teacher },
                    c.schedule_summary()
                );
                let msg = format!(
                    "确定将《{}》从本地抢课清单中移除吗？\n（官网收藏夹与已选课程不受影响）",
                    c.display_name()
                );
                m3_confirm_dialog(ctx, "confirm_queue_remove", "确认移除课程", &msg, Some(&detail), "确认移除")
            }
            PendingQueueConfirm::ClearAll(n) => {
                let msg = format!(
                    "确定要清空本地抢课清单中的全部 {n} 门课程吗？\n此操作不可撤销（官网收藏夹与已选课程不受影响）。"
                );
                m3_confirm_dialog(ctx, "confirm_queue_clear", "确认清空抢课清单", &msg, None, "确认清空")
            }
        };
        if let Some(confirmed) = res {
            if confirmed {
                action = match pending {
                    PendingQueueConfirm::Remove(c) => QueueAction::Remove(c.course_id),
                    PendingQueueConfirm::ClearAll(_) => QueueAction::ClearAll,
                };
            }
            *pending_confirm = None;
        }
    }

    action
}
