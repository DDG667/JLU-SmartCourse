//! Material 3 Already-Selected Courses view with safe drop confirmation modal.

use eframe::egui::{self, Align, Layout, RichText, Vec2};

use crate::models::Course;
use crate::ui::components::{
    m3_card, m3_danger_button, m3_filled_button, m3_outlined_button, m3_status_pill, truncate_chars,
};
use crate::ui::theme::TN;

pub enum SelectedAction {
    None,
    Refresh,
    Drop(Course),
}

pub fn render_selected_view(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    courses: &[Course],
    pending_drop: &mut Option<Course>,
) -> SelectedAction {
    let mut action = SelectedAction::None;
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
                                    if m3_danger_button(ui, "退选").clicked() {
                                        *pending_drop = Some(c.clone());
                                    }
                                },
                            );
                        });
                    });
                    ui.add_space(6.0);
                }
            });
        });

    if let Some(target) = pending_drop.clone() {
        let mut keep = true;
        egui::Window::new("确认退选课程")
            .open(&mut keep)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(format!("确定要退选《{}》吗？", target.display_name()))
                        .color(TN::ON_SURFACE_BRIGHT)
                        .size(14.0),
                );
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if m3_danger_button(ui, "确认退选").clicked() {
                            action = SelectedAction::Drop(target.clone());
                            *pending_drop = None;
                        }
                        if m3_outlined_button(ui, "取消").clicked() {
                            *pending_drop = None;
                        }
                    });
                });
            });
        if !keep {
            *pending_drop = None;
        }
    }

    action
}
