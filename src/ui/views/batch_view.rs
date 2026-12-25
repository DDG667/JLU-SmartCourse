//! Material 3 Batch Selection view.

use eframe::egui::{self, Align, Layout, RichText, Vec2};

use crate::models::BatchInfo;
use crate::ui::components::{m3_card, m3_filled_button, m3_outlined_button, m3_status_pill};
use crate::ui::theme::TN;

pub enum BatchAction {
    None,
    Select(Box<BatchInfo>),
    BackToLogin,
}

pub fn render_batch_view(ui: &mut egui::Ui, batches: &[BatchInfo], student_label: &str) -> BatchAction {
    let mut action = BatchAction::None;

    ui.vertical_centered(|ui| {
        ui.add_space(36.0);
        ui.allocate_ui_with_layout(
            Vec2::new(720.0, ui.available_height()),
            Layout::top_down(Align::LEFT),
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("选择选课轮次")
                            .color(TN::ON_SURFACE_BRIGHT)
                            .size(22.0)
                            .strong(),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if m3_outlined_button(ui, "返回登录").clicked() {
                            action = BatchAction::BackToLogin;
                        }
                    });
                });
                ui.label(RichText::new(student_label).color(TN::ON_SURFACE_VARIANT).size(13.0));
                ui.add_space(14.0);

                egui::ScrollArea::vertical().show(ui, |ui| {
                    for batch in batches {
                        m3_card(ui, |ui| {
                            ui.horizontal(|ui| {
                                let left_w = (ui.available_width() - 118.0).max(200.0);
                                ui.allocate_ui_with_layout(
                                    Vec2::new(left_w, 0.0),
                                    Layout::top_down(Align::LEFT),
                                    |ui| {
                                        ui.set_max_width(left_w);
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&batch.batch_name)
                                                    .color(TN::ON_SURFACE_BRIGHT)
                                                    .size(15.5)
                                                    .strong(),
                                            )
                                            .wrap(),
                                        );
                                        ui.add_space(4.0);
                                        ui.horizontal_wrapped(|ui| {
                                            if !batch.type_name.is_empty() {
                                                m3_status_pill(ui, &batch.type_name, TN::PRIMARY_CONTAINER, TN::PRIMARY);
                                            }
                                            if !batch.tactic_name.is_empty() {
                                                m3_status_pill(ui, &batch.tactic_name, TN::TERTIARY_CONTAINER, TN::TERTIARY);
                                            }
                                            if batch.can_select {
                                                m3_status_pill(ui, "可选", TN::SUCCESS_CONTAINER, TN::SUCCESS);
                                            } else {
                                                let r = if batch.no_select_reason.is_empty() {
                                                    "不可选"
                                                } else {
                                                    &batch.no_select_reason
                                                };
                                                m3_status_pill(ui, r, TN::ERROR_CONTAINER, TN::ERROR);
                                            }
                                        });
                                        ui.add_space(4.0);
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(format!("{}  ~  {}", batch.begin_time, batch.end_time))
                                                    .color(TN::ON_SURFACE_MUTED)
                                                    .size(12.5),
                                            )
                                            .wrap(),
                                        );
                                    },
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if m3_filled_button(ui, "进入轮次").clicked() {
                                        action = BatchAction::Select(Box::new(batch.clone()));
                                    }
                                });
                            });
                        });
                        ui.add_space(8.0);
                    }
                });
            },
        );
    });

    action
}
