//! Student Profile & Credit Overview page inspired by JLU's official selection card.

use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Layout, Pos2, Rect, RichText, Sense,
    Stroke, Vec2,
};

use crate::models::{count_course_groups, BatchInfo, Course, CourseGroup, GrabItem, StudentInfo};
use crate::ui::components::{
    m3_card, m3_filled_button_full, m3_outlined_button, m3_status_pill, m3_tonal_button,
};
use crate::ui::theme::TN;

const TEAL_ACCENT: Color32 = Color32::from_rgb(0x66, 0xcc, 0xcc);
const TRACK_SLATE: Color32 = Color32::from_rgb(0x36, 0x41, 0x5e);
const SLATE_UNDERLINE: Color32 = Color32::from_rgb(0x4b, 0x56, 0x76);

pub enum OverviewAction {
    None,
    GotoSearch,
    GotoQueue,
    GotoTimetable,
    SwitchBatch,
    RefreshInfo,
}

fn format_credit_target(v: f32) -> String {
    if (v - v.round()).abs() < 0.05 {
        format!("{:.0}", v.round())
    } else {
        format!("{v:.1}")
    }
}

fn group_badge_colors(g: CourseGroup) -> (Color32, Color32) {
    match g {
        CourseGroup::Required => (TN::PRIMARY_CONTAINER, TN::PRIMARY),
        CourseGroup::Tongshi => (TN::TERTIARY_CONTAINER, TN::TERTIARY),
        CourseGroup::NonTongshi => (TN::SURFACE_HIGHEST, TN::ON_SURFACE),
        CourseGroup::Meiyu => (TN::SECONDARY_CONTAINER, TN::SECONDARY),
        CourseGroup::Sizheng => (TN::WARNING_CONTAINER, TN::WARNING),
        CourseGroup::Other => (TN::SURFACE_HIGH, TN::ON_SURFACE_MUTED),
    }
}

fn draw_avatar_badge(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(62.0), Sense::hover());
    let p = ui.painter();
    p.rect(
        rect,
        CornerRadius::same(12),
        TN::PRIMARY_CONTAINER,
        Stroke::new(1.5_f32, TN::PRIMARY),
        egui::StrokeKind::Inside,
    );
    let c = rect.center();
    // Shoulders silhouette
    let mut pts = Vec::with_capacity(19);
    let rx = 20.0_f32;
    let ry = 14.0_f32;
    let base_y = rect.bottom() - 6.0;
    for i in 0..=16 {
        let ang = PI * (1.0 - i as f32 / 16.0);
        pts.push(Pos2::new(c.x + rx * ang.cos(), base_y - ry * ang.sin()));
    }
    p.add(egui::Shape::convex_polygon(pts, TN::PRIMARY, Stroke::NONE));
    // Head
    p.circle_filled(Pos2::new(c.x, rect.top() + 25.0), 11.5, TN::TERTIARY);
}

fn draw_ring_arc(
    painter: &egui::Painter,
    center: Pos2,
    inner_r: f32,
    outer_r: f32,
    start_ang: f32,
    sweep: f32,
    segments: usize,
    color: Color32,
) {
    if sweep <= 0.0005 || segments == 0 {
        return;
    }
    for i in 0..segments {
        let a0 = start_ang + sweep * (i as f32 / segments as f32);
        let a1 = start_ang + sweep * ((i + 1) as f32 / segments as f32);
        let (s0, c0) = a0.sin_cos();
        let (s1, c1) = a1.sin_cos();
        let pts = vec![
            Pos2::new(center.x + inner_r * c0, center.y + inner_r * s0),
            Pos2::new(center.x + outer_r * c0, center.y + outer_r * s0),
            Pos2::new(center.x + outer_r * c1, center.y + outer_r * s1),
            Pos2::new(center.x + inner_r * c1, center.y + inner_r * s1),
        ];
        painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
    }
}

fn draw_credit_donut(ui: &mut egui::Ui, selected: f32, total: f32) {
    let ratio = if total > 0.0 {
        (selected / total).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(152.0), Sense::hover());
    let painter = ui.painter();
    let center = rect.center();
    let outer_r = 66.0_f32;
    let inner_r = 40.0_f32;

    // Base track
    draw_ring_arc(painter, center, inner_r, outer_r, 0.0, TAU, 72, TRACK_SLATE);
    // Progress arc starting from 12 o'clock clockwise
    let prog_segs = ((ratio * 72.0).ceil() as usize).max(1);
    if ratio > 0.0 {
        draw_ring_arc(
            painter,
            center,
            inner_r,
            outer_r,
            -FRAC_PI_2,
            ratio * TAU,
            prog_segs,
            TEAL_ACCENT,
        );
    }

    painter.text(
        Pos2::new(center.x, center.y - 7.0),
        Align2::CENTER_CENTER,
        format!("{:.1}%", ratio * 100.0),
        FontId::proportional(18.5),
        TN::ON_SURFACE_BRIGHT,
    );
    painter.text(
        Pos2::new(center.x, center.y + 13.0),
        Align2::CENTER_CENTER,
        "总学分进度",
        FontId::proportional(11.0),
        TN::ON_SURFACE_MUTED,
    );
}

fn draw_metric_cell(ui: &mut egui::Ui, value: String, caption: &str, underline: Color32, width: f32) {
    ui.allocate_ui_with_layout(
        Vec2::new(width, 64.0),
        Layout::top_down(Align::Center),
        |ui| {
            ui.set_min_width(width);
            ui.set_max_width(width);
            ui.label(
                RichText::new(value)
                    .color(TN::ON_SURFACE_BRIGHT)
                    .size(21.0)
                    .strong(),
            );
            ui.label(
                RichText::new(caption)
                    .color(TN::ON_SURFACE_VARIANT)
                    .size(12.0),
            );
            ui.add_space(4.0);
            let (bar, _) = ui.allocate_exact_size(Vec2::new(36.0, 4.0), Sense::hover());
            ui.painter()
                .rect_filled(bar, CornerRadius::same(2), underline);
        },
    );
}

fn draw_progress_bar(ui: &mut egui::Ui, label: &str, cur: f32, target: f32, color: Color32) {
    let ratio = if target > 0.0 {
        (cur / target).clamp(0.0, 1.0)
    } else {
        0.0
    };
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).color(TN::ON_SURFACE).size(12.5));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(format!(
                    "{cur:.1} / {}（{:.1}%）",
                    format_credit_target(target),
                    ratio * 100.0
                ))
                .color(TN::ON_SURFACE_VARIANT)
                .size(12.0),
            );
        });
    });
    ui.add_space(3.0);
    let bar_w = ui.available_width().max(120.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(bar_w, 8.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(4), TRACK_SLATE);
    if ratio > 0.0 {
        let fill_rect = Rect::from_min_size(rect.min, Vec2::new((rect.width() * ratio).max(6.0), rect.height()));
        ui.painter()
            .rect_filled(fill_rect, CornerRadius::same(4), color);
    }
}

pub fn render_overview_view(
    ui: &mut egui::Ui,
    student: &StudentInfo,
    current_batch: Option<&BatchInfo>,
    selected_courses: &[Course],
    queue_items: &[GrabItem],
    is_grab_running: bool,
) -> OverviewAction {
    let mut action = OverviewAction::None;
    let panel_w = ui.available_width();

    let school_term = current_batch.map(|b| b.school_term.as_str()).unwrap_or("");
    let plan_total = student.total_credits.max(0.0);
    let selected_sum: f32 = selected_courses.iter().map(|c| c.credits).sum();
    let req_selected_sum: f32 = selected_courses
        .iter()
        .filter(|c| c.course_group() == CourseGroup::Required)
        .map(|c| c.credits)
        .sum();
    let shown_selected = if student.selected_credits > 0.0 || selected_courses.is_empty() {
        student.selected_credits
    } else {
        selected_sum
    };
    let req_target = student.required_target_credits(school_term);
    let shown_req_selected =
        if student.required_selected_credits > 0.0 || selected_courses.is_empty() {
            student.required_selected_credits
        } else {
            req_selected_sum
        };

    // Header
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("学分总览与个人档案")
                .color(TN::ON_SURFACE_BRIGHT)
                .size(19.0)
                .strong(),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if m3_tonal_button(ui, "刷新学分信息").clicked() {
                action = OverviewAction::RefreshInfo;
            }
        });
    });
    ui.add_space(6.0);

    let group_counts = count_course_groups(selected_courses, queue_items);
    let mut selected_credits_by_group: HashMap<CourseGroup, f32> = HashMap::new();
    for c in selected_courses {
        *selected_credits_by_group
            .entry(c.course_group())
            .or_insert(0.0) += c.credits;
    }

    egui::ScrollArea::vertical()
        .id_salt("overview_scroll")
        .max_width(panel_w)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let content_w = (panel_w - 14.0).max(380.0);
            let render_hero = |ui: &mut egui::Ui, card_w: f32, out_action: &mut OverviewAction| {
                ui.allocate_ui_with_layout(
                    Vec2::new(card_w, 0.0),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        ui.set_min_width(card_w);
                        ui.set_max_width(card_w);
                        m3_card(ui, |ui| {
                            // Profile row
                            ui.horizontal(|ui| {
                                draw_avatar_badge(ui);
                                ui.add_space(8.0);
                                ui.vertical(|ui| {
                                    ui.add_space(2.0);
                                    ui.label(
                                        RichText::new(format!("欢迎你 {}", student.name))
                                            .color(TN::ON_SURFACE_BRIGHT)
                                            .size(18.0)
                                            .strong(),
                                    );
                                    let dept = if student.college.is_empty() && student.major.is_empty() {
                                        "学院/专业信息待同步".to_string()
                                    } else if student.major.is_empty() {
                                        student.college.clone()
                                    } else if student.college.is_empty() {
                                        student.major.clone()
                                    } else {
                                        format!("{}/{}", student.college, student.major)
                                    };
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(dept)
                                                .color(TN::ON_SURFACE_VARIANT)
                                                .size(12.5),
                                        )
                                        .wrap(),
                                    );
                                    let mut sub_parts = Vec::new();
                                    if !student.grade.is_empty() {
                                        sub_parts.push(if student.grade.ends_with('级') {
                                            student.grade.clone()
                                        } else {
                                            format!("{}级", student.grade)
                                        });
                                    }
                                    if !student.campus_name.is_empty() {
                                        sub_parts.push(student.campus_name.clone());
                                    }
                                    if !student.student_id.is_empty() {
                                        sub_parts.push(student.student_id.clone());
                                    }
                                    if !sub_parts.is_empty() {
                                        ui.label(
                                            RichText::new(sub_parts.join(" · "))
                                                .color(TN::ON_SURFACE_MUTED)
                                                .size(12.0),
                                        );
                                    }
                                });
                            });

                            ui.add_space(16.0);

                            // Centered Donut Chart
                            ui.vertical_centered(|ui| {
                                draw_credit_donut(ui, shown_selected, plan_total);
                            });

                            ui.add_space(14.0);

                            // 2x2 Credit Summary Grid
                            let grid_inner_w = ui.available_width().max(260.0);
                            let cell_w = ((grid_inner_w - 10.0) * 0.5).max(115.0);

                            ui.horizontal(|ui| {
                                draw_metric_cell(
                                    ui,
                                    format_credit_target(plan_total),
                                    "方案要求总学分",
                                    SLATE_UNDERLINE,
                                    cell_w,
                                );
                                let (div, _) = ui.allocate_exact_size(Vec2::new(1.0, 52.0), Sense::hover());
                                ui.painter().rect_filled(div, CornerRadius::same(0), TN::OUTLINE_VARIANT);
                                draw_metric_cell(
                                    ui,
                                    format!("{shown_selected:.1}"),
                                    "本次已选学分",
                                    TEAL_ACCENT,
                                    cell_w,
                                );
                            });

                            ui.add_space(4.0);
                            let (hdiv, _) = ui.allocate_exact_size(Vec2::new(grid_inner_w, 1.0), Sense::hover());
                            ui.painter().rect_filled(hdiv, CornerRadius::same(0), TN::SURFACE_HIGHEST);
                            ui.add_space(6.0);

                            ui.horizontal(|ui| {
                                draw_metric_cell(
                                    ui,
                                    format_credit_target(req_target),
                                    "本次应选必修学分",
                                    SLATE_UNDERLINE,
                                    cell_w,
                                );
                                let (div, _) = ui.allocate_exact_size(Vec2::new(1.0, 52.0), Sense::hover());
                                ui.painter().rect_filled(div, CornerRadius::same(0), TN::OUTLINE_VARIANT);
                                draw_metric_cell(
                                    ui,
                                    format!("{shown_req_selected:.1}"),
                                    "本次已选必修学分",
                                    TEAL_ACCENT,
                                    cell_w,
                                );
                            });

                            ui.add_space(16.0);
                            if m3_filled_button_full(ui, "选课", 40.0).clicked() {
                                *out_action = OverviewAction::GotoSearch;
                            }
                        });
                    },
                );
            };

            let render_side = |ui: &mut egui::Ui, side_w: f32, out_action: &mut OverviewAction| {
                ui.allocate_ui_with_layout(
                    Vec2::new(side_w, 0.0),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        ui.set_min_width(side_w);
                        ui.set_max_width(side_w);

                        // Card 1: Current Batch & Credit Progress Bars
                        m3_card(ui, |ui| {
                            ui.label(
                                RichText::new("当前选课轮次与学分进度")
                                    .color(TN::ON_SURFACE_BRIGHT)
                                    .size(15.0)
                                    .strong(),
                            );
                            ui.add_space(8.0);
                            if let Some(b) = current_batch {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&b.batch_name)
                                            .color(TN::PRIMARY)
                                            .size(13.5)
                                            .strong(),
                                    )
                                    .wrap(),
                                );
                                let mut meta = Vec::new();
                                if !b.school_term.is_empty() {
                                    meta.push(format!("学期：{}", b.school_term));
                                }
                                if !b.tactic_name.is_empty() {
                                    meta.push(format!("策略：{}", b.tactic_name));
                                }
                                if !meta.is_empty() {
                                    ui.label(
                                        RichText::new(meta.join(" · "))
                                            .color(TN::ON_SURFACE_VARIANT)
                                            .size(12.0),
                                    );
                                }
                                if !b.begin_time.is_empty() || !b.end_time.is_empty() {
                                    ui.label(
                                        RichText::new(format!("时间：{} ~ {}", b.begin_time, b.end_time))
                                            .color(TN::ON_SURFACE_MUTED)
                                            .size(11.8),
                                    );
                                }
                            } else {
                                ui.label(RichText::new("尚未选择选课轮次").color(TN::ON_SURFACE_MUTED));
                            }

                            ui.add_space(12.0);
                            draw_progress_bar(ui, "总学分进度", shown_selected, plan_total, TEAL_ACCENT);
                            ui.add_space(8.0);
                            draw_progress_bar(
                                ui,
                                "必修学分进度",
                                shown_req_selected,
                                req_target,
                                TN::PRIMARY,
                            );

                            ui.add_space(12.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.add_enabled_ui(!is_grab_running, |ui| {
                                    if m3_outlined_button(ui, "切换选课轮次").clicked() {
                                        *out_action = OverviewAction::SwitchBatch;
                                    }
                                });
                                if m3_tonal_button(ui, "抢课清单").clicked() {
                                    *out_action = OverviewAction::GotoQueue;
                                }
                                if m3_tonal_button(ui, "周课表冲突").clicked() {
                                    *out_action = OverviewAction::GotoTimetable;
                                }
                            });
                        });

                        ui.add_space(10.0);

                        // Card 2: Course Category Breakdown
                        m3_card(ui, |ui| {
                            ui.label(
                                RichText::new("各类课程已有分布")
                                    .color(TN::ON_SURFACE_BRIGHT)
                                    .size(15.0)
                                    .strong(),
                            );
                            ui.add_space(8.0);
                            for g in CourseGroup::ALL {
                                let c = group_counts.get(&g).copied().unwrap_or_default();
                                if g == CourseGroup::Other && c.total_active() == 0 && c.queue_paused == 0 {
                                    continue;
                                }
                                let credits = selected_credits_by_group.get(&g).copied().unwrap_or(0.0);
                                let (g_bg, g_fg) = group_badge_colors(g);
                                ui.horizontal_wrapped(|ui| {
                                    m3_status_pill(ui, g.label(), g_bg, g_fg);
                                    let mut line = format!(
                                        "已选 {} 门（{credits:.1} 学分）· 清单启用 {} 门",
                                        c.selected, c.queue_enabled
                                    );
                                    if c.queue_paused > 0 {
                                        line.push_str(&format!(" · 暂停 {} 门", c.queue_paused));
                                    }
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(line)
                                                .color(TN::ON_SURFACE_VARIANT)
                                                .size(12.5),
                                        )
                                        .wrap(),
                                    );
                                });
                                ui.add_space(5.0);
                            }
                        });
                    },
                );
            };

            ui.vertical(|ui| {
                ui.set_min_width(content_w);
                ui.set_max_width(content_w);
                if content_w >= 760.0 {
                    let left_w = (content_w * 0.44).clamp(350.0, 430.0);
                    let right_w = (content_w - left_w - 14.0).max(260.0);
                    ui.horizontal_top(|ui| {
                        render_hero(ui, left_w, &mut action);
                        ui.add_space(6.0);
                        render_side(ui, right_w, &mut action);
                    });
                } else {
                    render_hero(ui, content_w, &mut action);
                    ui.add_space(10.0);
                    render_side(ui, content_w, &mut action);
                }
                ui.add_space(12.0);
            });
        });

    action
}
