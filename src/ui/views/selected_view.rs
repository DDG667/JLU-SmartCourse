//! Material 3 Already-Selected Courses view with safe drop confirmation modal.

use eframe::egui::{self, Align, Layout, RichText, Vec2};

use crate::models::Course;
use crate::ui::components::{
    m3_card, m3_confirm_dialog, m3_danger_button, m3_filled_button, m3_status_pill, truncate_chars,
};
use crate::ui::theme::TN;

pub enum SelectedAction {
    None,
    Refresh,
    Drop(Box<Course>),
}

pub fn render_selected_view(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    courses: &[Course],
    pending_drop: &mut Option<Course>,
    disable_drop: bool,
) -> SelectedAction {
    let mut action = SelectedAction::None;
    if disable_drop {
        *pending_drop = None;
    }
    let total_credits: f32 = courses.iter().map(|c| c.credits).sum();
    let panel_w = ui.available_width();

    ui.horizontal(|ui| {
        ui.label(
            RichText::new("已选课程结果")
                .color(TN::ON_SURFACE_BRIGHT)
                .size(19.0)
                .strong(),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if m3_filled_button(ui, "刷新已选课程").clicked() {
                action = SelectedAction::Refresh;
            }
            if disable_drop {
                m3_status_pill(ui, "防退课锁已开启", TN::WARNING_CONTAINER, TN::WARNING);
            }
            m3_status_pill(
                ui,
                &format!("{} 门 · 总学分 {:.1}", courses.len(), total_credits),
                TN::PRIMARY_CONTAINER,
                TN::PRIMARY,
            );
        });
    });
    ui.add_space(10.0);

    egui::ScrollArea::vertical()
        .id_salt("selected_list_scroll")
        .max_width(panel_w)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let card_w = (panel_w - 12.0).max(400.0);
            ui.vertical(|ui| {
                ui.set_min_width(card_w);
                ui.set_max_width(card_w);
                if courses.is_empty() {
                    m3_card(ui, |ui| {
                        ui.label(RichText::new("当前暂无已选课程。").color(TN::ON_SURFACE_MUTED));
                    });
                    return;
                }
                let right_w = 88.0_f32;
                for c in courses {
                    m3_card(ui, |ui| {
                        ui.horizontal(|ui| {
                            let left_w = (ui.available_width() - right_w - 8.0).max(180.0);
                            let left_resp = ui.allocate_ui_with_layout(
                                Vec2::new(left_w, 0.0),
                                Layout::top_down(Align::LEFT),
                                |ui| {
                                    ui.set_min_width(left_w);
                                    ui.set_max_width(left_w);
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            RichText::new(c.display_name())
                                                .color(TN::ON_SURFACE_BRIGHT)
                                                .size(14.5)
                                                .strong(),
                                        );
                                        m3_status_pill(
                                            ui,
                                            &format!("{:.1}学分", c.credits),
                                            TN::TERTIARY_CONTAINER,
                                            TN::TERTIARY,
                                        );
                                        let nature = if c.course_nature.is_empty() {
                                            c.type_label()
                                        } else {
                                            &c.course_nature
                                        };
                                        m3_status_pill(ui, nature, TN::SURFACE_HIGH, TN::ON_SURFACE_VARIANT);
                                    });
                                    let full_sched = c.schedule_summary();
                                    let (short_sched, was_trunc) = truncate_chars(&full_sched, 110);
                                    let resp = ui.add(
                                        egui::Label::new(
                                            RichText::new(format!(
                                                "课程号 {} · {} · {}",
                                                c.course_code,
                                                c.teacher,
                                                short_sched
                                            ))
                                            .color(TN::ON_SURFACE_VARIANT)
                                            .size(12.5),
                                        )
                                        .wrap(),
                                    );
                                    if was_trunc {
                                        resp.on_hover_text(full_sched);
                                    }
                                },
                            );
                            let row_h = left_resp.response.rect.height().max(34.0);
                            ui.allocate_ui_with_layout(
                                Vec2::new(right_w, row_h),
                                Layout::right_to_left(Align::Center),
                                |ui| {
                                    ui.add_enabled_ui(!disable_drop, |ui| {
                                        let resp = m3_danger_button(ui, "退选");
                                        if disable_drop {
                                            resp.on_disabled_hover_text("已在系统设置中开启「禁用退课操作」只读防误退锁。");
                                        } else if resp.clicked() {
                                            *pending_drop = Some(c.clone());
                                        }
                                    });
                                },
                            );
                        });
                    });
                    ui.add_space(6.0);
                }
            });
        });

    if let Some(target) = pending_drop.clone() {
        let detail = format!(
            "课程号：{} · {:.1}学分 · {}\n上课时间：{}",
            target.course_code,
            target.credits,
            if target.teacher.is_empty() { "教师待定" } else { &target.teacher },
            target.schedule_summary()
        );
        let msg = format!(
            "确定要从学校选课系统退选《{}》吗？\n退选后若该教学班已满，可能无法重新选回。",
            target.display_name()
        );
        if let Some(confirmed) =
            m3_confirm_dialog(ctx, "confirm_drop_course", "确认退选课程", &msg, Some(&detail), "确认退选")
        {
            if confirmed {
                action = SelectedAction::Drop(Box::new(target));
            }
            *pending_drop = None;
        }
    }

    action
}
