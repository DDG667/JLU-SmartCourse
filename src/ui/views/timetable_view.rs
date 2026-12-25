//! Weekly Timetable with per-course deduplication, block merging, Green/Yellow/Red
//! conflict coloring, and clipped auto-wrapping text.

use std::collections::HashMap;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2,
};

use crate::core::conflict_engine::build_queue_conflict_report;
use crate::models::{
    count_course_groups, format_week_mask, Course, CourseGroup, GrabItem, TimeSlot, DAY_NAMES,
    DAY_SHORT,
};
use crate::ui::components::{
    m3_card, m3_filter_chip, m3_outlined_button, m3_status_pill, m3_tinted_card, m3_tonal_button,
};
use crate::ui::theme::TN;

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

// Conflict color scheme (derived from JLU_schedule dark pastel tones):
//   0 conflicting courses -> Green
//   2 conflicting courses -> Yellow
//   3+ conflicting courses -> Red
const GREEN_BG: Color32 = Color32::from_rgb(0x2B, 0x46, 0x25);
const GREEN_FG: Color32 = Color32::from_rgb(0xD8, 0xF4, 0xD2);
const YELLOW_BG: Color32 = Color32::from_rgb(0x4A, 0x3E, 0x21);
const YELLOW_FG: Color32 = Color32::from_rgb(0xFF, 0xE6, 0xA8);
const RED_BG: Color32 = Color32::from_rgb(0x4A, 0x21, 0x2A);
const RED_FG: Color32 = Color32::from_rgb(0xFF, 0xD7, 0xE0);

pub enum TimetableAction {
    None,
    ToggleQueueItem(String, bool),
    AddPreviewToQueue(Course),
}

pub struct TimetableViewState {
    pub week_filter: u8, // 0 = all weeks
    pub show_selected: bool,
    pub show_queue: bool,
    pub only_enabled: bool,
    pub highlight_conflicts: bool,
    pub preview_course: Option<Course>,
    pub active_cell: Option<(usize, usize)>, // (sec_idx 0..12, day_idx 0..7)
}

impl Default for TimetableViewState {
    fn default() -> Self {
        Self {
            week_filter: 0,
            show_selected: true,
            show_queue: true,
            only_enabled: false,
            highlight_conflicts: true,
            preview_course: None,
            active_cell: None,
        }
    }
}

#[derive(Clone)]
struct CellCourse {
    source: &'static str, // "selected" | "queue" | "queue_paused" | "preview"
    course: Course,
    combined_week_mask: u64,
    slots: Vec<TimeSlot>,
}

/// Count how many distinct courses in `entries` genuinely overlap in week mask with at least one other distinct course.
fn count_conflicting_courses(entries: &[CellCourse]) -> usize {
    if entries.len() < 2 {
        return 0;
    }
    let mut conflicting = 0usize;
    for i in 0..entries.len() {
        let mut hits_other = false;
        for j in 0..entries.len() {
            if i != j && (entries[i].combined_week_mask & entries[j].combined_week_mask) != 0 {
                hits_other = true;
                break;
            }
        }
        if hits_other {
            conflicting += 1;
        }
    }
    conflicting
}

fn cell_signature(entries: &[CellCourse], highlight_conflicts: bool) -> (Vec<String>, usize) {
    let mut ids: Vec<String> = entries.iter().map(|e| e.course.course_id.clone()).collect();
    ids.sort();
    let conflict_cnt = if highlight_conflicts {
        count_conflicting_courses(entries)
    } else {
        0
    };
    (ids, conflict_cnt)
}

fn source_tag(source: &str) -> &'static str {
    match source {
        "selected" => "已",
        "queue" => "抢",
        "queue_paused" => "停",
        _ => "预",
    }
}

fn first_location(entries: &[CellCourse]) -> &str {
    entries
        .first()
        .and_then(|e| e.slots.iter().find(|s| !s.location.is_empty()))
        .map(|s| s.location.as_str())
        .unwrap_or("")
}

pub fn render_timetable_view(
    ui: &mut egui::Ui,
    st: &mut TimetableViewState,
    selected_courses: &[Course],
    queue_items: &[GrabItem],
) -> TimetableAction {
    let mut action = TimetableAction::None;

    ui.horizontal(|ui| {
        ui.label(
            RichText::new("周课表与冲突分析矩阵")
                .color(TN::ON_SURFACE_BRIGHT)
                .size(18.5)
                .strong(),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            m3_status_pill(ui, "预览", TN::SECONDARY_CONTAINER, TN::SECONDARY);
            m3_status_pill(ui, "3+门冲突", RED_BG, TN::ERROR);
            m3_status_pill(ui, "2门冲突", YELLOW_BG, TN::WARNING);
            m3_status_pill(ui, "无冲突", GREEN_BG, TN::SUCCESS);
        });
    });
    ui.add_space(6.0);

    // Filter chips bar
    m3_card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("tt_week_combo")
                .selected_text(if st.week_filter == 0 {
                    "全部周次总览".to_string()
                } else {
                    format!("第 {} 周", st.week_filter)
                })
                .width(124.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut st.week_filter, 0, "全部周次总览");
                    for w in 1u8..=20 {
                        ui.selectable_value(&mut st.week_filter, w, format!("第 {w} 周"));
                    }
                });

            if m3_filter_chip(ui, "已选课程", st.show_selected).clicked() {
                st.show_selected = !st.show_selected;
            }
            if m3_filter_chip(ui, "抢课清单", st.show_queue).clicked() {
                st.show_queue = !st.show_queue;
            }
            if m3_filter_chip(ui, "仅启用项", st.only_enabled).clicked() {
                st.only_enabled = !st.only_enabled;
            }
            if m3_filter_chip(ui, "高亮冲突", st.highlight_conflicts).clicked() {
                st.highlight_conflicts = !st.highlight_conflicts;
            }
            if st.preview_course.is_some() && m3_outlined_button(ui, "清除预览").clicked() {
                st.preview_course = None;
            }
        });
    });
    ui.add_space(8.0);

    // Populate 12 x 7 cell matrix with deduplication by course_id
    let mut cells: Vec<Vec<Vec<CellCourse>>> = vec![vec![Vec::new(); 7]; 12];
    let mut place = |src: &'static str, course: &Course| {
        for slot in &course.time_slots {
            if !slot.matches_week(st.week_filter) {
                continue;
            }
            if slot.day_of_week == 0 || slot.day_of_week > 7 {
                continue;
            }
            let d = (slot.day_of_week - 1) as usize;
            for sec in slot.start_section.max(1)..=slot.end_section.min(12) {
                let bucket = &mut cells[(sec - 1) as usize][d];
                if let Some(existing) = bucket.iter_mut().find(|e| e.course.course_id == course.course_id) {
                    existing.combined_week_mask |= slot.week_mask;
                    if !existing.slots.contains(slot) {
                        existing.slots.push(slot.clone());
                    }
                } else {
                    bucket.push(CellCourse {
                        source: src,
                        course: course.clone(),
                        combined_week_mask: slot.week_mask,
                        slots: vec![slot.clone()],
                    });
                }
            }
        }
    };

    if st.show_selected {
        for c in selected_courses {
            place("selected", c);
        }
    }
    if st.show_queue {
        for it in queue_items {
            if st.only_enabled && !it.enabled {
                continue;
            }
            place(if it.enabled { "queue" } else { "queue_paused" }, &it.course);
        }
    }
    if let Some(ref pc) = st.preview_course {
        place("preview", pc);
    }

    let total_w = ui.available_width();
    let total_h = ui.available_height().max(420.0);
    let side_w = (total_w * 0.30).clamp(260.0, 350.0);
    let grid_w = (total_w - side_w - 14.0).max(460.0);
    let group_counts = count_course_groups(selected_courses, queue_items);
    let get_counts = |g: CourseGroup| group_counts.get(&g).copied().unwrap_or_default();

    ui.horizontal_top(|ui| {
        // Left: Merged-block rounded desktop timetable grid
        ui.allocate_ui_with_layout(
            Vec2::new(grid_w, total_h),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                ui.set_max_width(grid_w);
            let header_h = 30.0_f32;
            let time_col_w = 48.0_f32;
            let cell_w = ((grid_w - time_col_w - 8.0) / 7.0).max(56.0_f32);
            let cell_h = ((total_h - header_h - 14.0) / 12.0).max(36.0_f32);
            let full_size = Vec2::new(time_col_w + cell_w * 7.0, header_h + cell_h * 12.0);

            egui::Frame::new()
                .fill(TN::SURFACE)
                .stroke(Stroke::new(1.0_f32, TN::SURFACE_HIGHEST))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(egui::Margin::same(4))
                .show(ui, |ui| {
                    let (rect, resp) = ui.allocate_exact_size(full_size, Sense::click());
                    let painter = ui.painter_at(rect);

                    // Day header row
                    for d in 0..7 {
                        let hr = Rect::from_min_size(
                            Pos2::new(rect.left() + time_col_w + d as f32 * cell_w, rect.top()),
                            Vec2::new(cell_w, header_h),
                        );
                        painter.text(
                            hr.center(),
                            Align2::CENTER_CENTER,
                            DAY_SHORT[d + 1],
                            FontId::proportional(12.5),
                            TN::ON_SURFACE_BRIGHT,
                        );
                    }

                    // Section labels & horizontal dividers
                    for r in 0..12 {
                        let y = rect.top() + header_h + r as f32 * cell_h;
                        let part = if r < 4 { "早" } else if r < 8 { "午" } else { "晚" };
                        let lr = Rect::from_min_size(
                            Pos2::new(rect.left(), y),
                            Vec2::new(time_col_w, cell_h),
                        );
                        painter.text(
                            lr.center(),
                            Align2::CENTER_CENTER,
                            format!("{}\n{}", r + 1, part),
                            FontId::proportional(10.5),
                            TN::ON_SURFACE_MUTED,
                        );
                        let div_color = if r == 4 || r == 8 {
                            TN::OUTLINE_VARIANT
                        } else {
                            TN::SURFACE_HIGHEST
                        };
                        painter.line_segment(
                            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
                            Stroke::new(if r == 4 || r == 8 { 1.4_f32 } else { 0.8_f32 }, div_color),
                        );
                    }

                    // Draw merged vertical course blocks per day column
                    for d in 0..7 {
                        let x = rect.left() + time_col_w + d as f32 * cell_w;
                        let mut r = 0usize;
                        while r < 12 {
                            let entries = &cells[r][d];
                            if entries.is_empty() {
                                // Show active selection highlight even on empty cell
                                if st.active_cell == Some((r, d)) {
                                    let y = rect.top() + header_h + r as f32 * cell_h;
                                    let cr = Rect::from_min_size(Pos2::new(x, y), Vec2::new(cell_w, cell_h));
                                    painter.rect_stroke(
                                        cr.shrink(1.5),
                                        CornerRadius::same(6),
                                        Stroke::new(1.6_f32, TN::PRIMARY),
                                        egui::StrokeKind::Inside,
                                    );
                                }
                                r += 1;
                                continue;
                            }

                            let (sig_ids, conflict_cnt) = cell_signature(entries, st.highlight_conflicts);
                            let mut r_end = r;
                            while r_end + 1 < 12 {
                                let next_entries = &cells[r_end + 1][d];
                                if next_entries.is_empty() {
                                    break;
                                }
                                let (nsig, ncnt) = cell_signature(next_entries, st.highlight_conflicts);
                                if nsig == sig_ids && ncnt == conflict_cnt {
                                    r_end += 1;
                                } else {
                                    break;
                                }
                            }

                            let span_rows = (r_end - r + 1) as f32;
                            let y_top = rect.top() + header_h + r as f32 * cell_h;
                            let block_rect = Rect::from_min_size(
                                Pos2::new(x, y_top),
                                Vec2::new(cell_w, span_rows * cell_h),
                            );
                            let card = block_rect.shrink(2.5);

                            let has_preview = entries.iter().any(|e| e.source == "preview");
                            let all_paused = entries.iter().all(|e| e.source == "queue_paused");

                            // Green = no conflict, Yellow = 2 conflicting courses, Red = 3+ conflicting courses
                            let (bg, text_fg, border) = if conflict_cnt >= 3 {
                                (RED_BG, RED_FG, Stroke::new(1.5_f32, TN::ERROR))
                            } else if conflict_cnt == 2 {
                                (YELLOW_BG, YELLOW_FG, Stroke::new(1.3_f32, TN::WARNING))
                            } else if has_preview {
                                (
                                    GREEN_BG,
                                    GREEN_FG,
                                    Stroke::new(1.3_f32, TN::SECONDARY),
                                )
                            } else if all_paused {
                                (
                                    Color32::from_rgba_unmultiplied(GREEN_BG.r(), GREEN_BG.g(), GREEN_BG.b(), 145),
                                    Color32::from_rgba_unmultiplied(GREEN_FG.r(), GREEN_FG.g(), GREEN_FG.b(), 170),
                                    Stroke::NONE,
                                )
                            } else if entries.iter().any(|e| e.source == "queue") {
                                (
                                    GREEN_BG,
                                    GREEN_FG,
                                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0x9e, 0xce, 0x6a, 110)),
                                )
                            } else {
                                (GREEN_BG, GREEN_FG, Stroke::NONE)
                            };

                            painter.rect(card, CornerRadius::same(6), bg, border, egui::StrokeKind::Inside);

                            // Highlight active cell selection border if any merged row is selected
                            if let Some((ar, ad)) = st.active_cell {
                                if ad == d && (r..=r_end).contains(&ar) {
                                    painter.rect_stroke(
                                        card,
                                        CornerRadius::same(6),
                                        Stroke::new(2.0_f32, TN::PRIMARY),
                                        egui::StrokeKind::Inside,
                                    );
                                }
                            }

                            // Compose auto-wrapped label
                            let label = if entries.len() == 1 {
                                let e = &entries[0];
                                let base = format!("[{}]{}", source_tag(e.source), e.course.course_name);
                                if r_end > r {
                                    let loc = first_location(entries);
                                    if !loc.is_empty() {
                                        format!("{base}\n{loc}")
                                    } else {
                                        base
                                    }
                                } else {
                                    base
                                }
                            } else if conflict_cnt >= 2 {
                                let names: Vec<&str> = entries.iter().map(|e| e.course.course_name.as_str()).collect();
                                let preview_names = if names.len() > 2 && r_end == r {
                                    format!("{} / {}…", names[0], names[1])
                                } else {
                                    names.join(" / ")
                                };
                                format!("⚠ {conflict_cnt}门冲突\n{preview_names}")
                            } else {
                                // Multiple courses in same slot, different weeks (no overlap!)
                                let names: Vec<&str> = entries.iter().map(|e| e.course.course_name.as_str()).collect();
                                names.join(" / ")
                            };

                            // Clipped auto-wrapping text layout (never overflows card bounds!)
                            let inner_rect = Rect::from_min_max(
                                Pos2::new(card.left() + 5.0, card.top() + 3.0),
                                Pos2::new(card.right() - 5.0, card.bottom() - 3.0),
                            );
                            if inner_rect.width() > 10.0 && inner_rect.height() > 10.0 {
                                let wrap_w = inner_rect.width().max(18.0);
                                let font_size = if entries.len() >= 2 && r_end == r {
                                    9.8_f32
                                } else {
                                    10.8_f32
                                };
                                let clipped = painter.with_clip_rect(inner_rect);
                                let galley = clipped.layout(
                                    label,
                                    FontId::proportional(font_size),
                                    text_fg,
                                    wrap_w,
                                );
                                let text_pos = Pos2::new(
                                    inner_rect.left() + ((inner_rect.width() - galley.size().x) * 0.5).max(0.0),
                                    inner_rect.top() + ((inner_rect.height() - galley.size().y) * 0.5).max(0.0),
                                );
                                clipped.galley(text_pos, galley, text_fg);
                            }

                            r = r_end + 1;
                        }
                    }

                    // Handle cell click
                    if resp.clicked() {
                        if let Some(pos) = resp.interact_pointer_pos() {
                            let gx = pos.x - rect.left() - time_col_w;
                            let gy = pos.y - rect.top() - header_h;
                            if gx >= 0.0 && gy >= 0.0 {
                                let col = (gx / cell_w) as usize;
                                let row = (gy / cell_h) as usize;
                                if col < 7 && row < 12 {
                                    st.active_cell = Some((row, col));
                                }
                            }
                        }
                    }
                });
        });

        ui.add_space(6.0);

        // Right: Side Sheet Inspector + Conflict Matrix
        ui.allocate_ui_with_layout(
            Vec2::new(side_w, total_h),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                ui.set_max_width(side_w);
            m3_card(ui, |ui| {
                if let Some((r, d)) = st.active_cell {
                    let entries = &cells[r][d];
                    let conflict_cnt = count_conflicting_courses(entries);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{} 第 {} 节", DAY_NAMES[d + 1], r + 1))
                                .color(TN::ON_SURFACE_BRIGHT)
                                .strong(),
                        );
                        if conflict_cnt >= 3 {
                            m3_status_pill(ui, &format!("{conflict_cnt}门冲突"), RED_BG, TN::ERROR);
                        } else if conflict_cnt == 2 {
                            m3_status_pill(ui, "2门冲突", YELLOW_BG, TN::WARNING);
                        } else if !entries.is_empty() {
                            m3_status_pill(ui, "无冲突", GREEN_BG, TN::SUCCESS);
                        }
                    });
                    ui.add_space(6.0);

                    if entries.is_empty() {
                        ui.label(RichText::new("该节次空闲，无课程安排。").color(TN::ON_SURFACE_MUTED));
                    } else {
                        let mut conflict_lines = Vec::new();
                        for i in 0..entries.len() {
                            for j in (i + 1)..entries.len() {
                                let overlap_mask = entries[i].combined_week_mask & entries[j].combined_week_mask;
                                if overlap_mask != 0 {
                                    let ga = entries[i].course.course_group();
                                    let gb = entries[j].course.course_group();
                                    let ca = get_counts(ga);
                                    let cb = get_counts(gb);
                                    conflict_lines.push(format!(
                                        "• 《{}》[{}｜{}]\n  ⇄ 《{}》[{}｜{}]\n  重叠周次：{}",
                                        entries[i].course.display_name(),
                                        ga.label(),
                                        ca.compact_text(),
                                        entries[j].course.display_name(),
                                        gb.label(),
                                        cb.compact_text(),
                                        format_week_mask(overlap_mask)
                                    ));
                                }
                            }
                        }
                        if !conflict_lines.is_empty() {
                            let (warn_bg, warn_fg) = if conflict_cnt >= 3 {
                                (RED_BG, TN::ERROR)
                            } else {
                                (YELLOW_BG, TN::WARNING)
                            };
                            m3_tinted_card(ui, warn_bg, warn_fg, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(format!("⚠ 时间冲突：\n{}", conflict_lines.join("\n")))
                                            .color(warn_fg)
                                            .size(12.0),
                                    )
                                    .wrap(),
                                );
                            });
                            ui.add_space(6.0);
                        }

                        let insp_max_h = (total_h * 0.44).clamp(220.0, 340.0);
                        egui::ScrollArea::vertical().id_salt("cell_insp").max_height(insp_max_h).show(ui, |ui| {
                            for e in entries {
                                let (badge, bg, fg) = match e.source {
                                    "selected" => ("已选", GREEN_BG, GREEN_FG),
                                    "queue" => ("清单(启用)", GREEN_BG, TN::SUCCESS),
                                    "queue_paused" => ("清单(暂停)", TN::SURFACE_HIGH, TN::ON_SURFACE_MUTED),
                                    _ => ("搜索预览", TN::SECONDARY_CONTAINER, TN::SECONDARY),
                                };
                                let grp = e.course.course_group();
                                let (g_bg, g_fg) = group_badge_colors(grp);
                                let cnt = get_counts(grp);
                                let combined_wk = format_week_mask(e.combined_week_mask);
                                let loc = e
                                    .slots
                                    .iter()
                                    .find(|s| !s.location.is_empty())
                                    .map(|s| s.location.as_str())
                                    .unwrap_or("");
                                egui::Frame::new()
                                    .fill(TN::SURFACE_HIGH)
                                    .stroke(Stroke::new(1.0_f32, TN::OUTLINE_VARIANT))
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(egui::Margin::same(8))
                                    .show(ui, |ui| {
                                        let inner_w = (ui.available_width() - 4.0).max(120.0);
                                        ui.vertical(|ui| {
                                            ui.set_min_width(inner_w);
                                            ui.set_max_width(inner_w);
                                            ui.horizontal_wrapped(|ui| {
                                                m3_status_pill(ui, badge, bg, fg);
                                                m3_status_pill(ui, grp.label(), g_bg, g_fg);
                                                ui.label(
                                                    RichText::new(e.course.display_name())
                                                        .color(TN::ON_SURFACE_BRIGHT)
                                                        .size(12.5)
                                                        .strong(),
                                                );
                                            });
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(format!(
                                                        "{}类已有：{}",
                                                        grp.label(),
                                                        cnt.detail_text()
                                                    ))
                                                    .color(g_fg)
                                                    .size(11.5),
                                                )
                                                .wrap(),
                                            );
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(format!(
                                                        "{} · {}{}",
                                                        if e.course.teacher.is_empty() { "教师待定" } else { &e.course.teacher },
                                                        combined_wk,
                                                        if loc.is_empty() { String::new() } else { format!(" · {loc}") }
                                                    ))
                                                    .color(TN::ON_SURFACE_VARIANT)
                                                    .size(11.5),
                                                )
                                                .wrap(),
                                            );
                                            if e.source == "queue" {
                                                if m3_outlined_button(ui, "暂停抢课").clicked() {
                                                    action = TimetableAction::ToggleQueueItem(e.course.course_id.clone(), false);
                                                }
                                            } else if e.source == "queue_paused" {
                                                if m3_tonal_button(ui, "重新启用").clicked() {
                                                    action = TimetableAction::ToggleQueueItem(e.course.course_id.clone(), true);
                                                }
                                            } else if e.source == "preview"
                                                && !queue_items.iter().any(|q| q.course.course_id == e.course.course_id)
                                                && m3_tonal_button(ui, "加入本地清单").clicked()
                                            {
                                                action = TimetableAction::AddPreviewToQueue(e.course.clone());
                                            }
                                        });
                                    });
                                ui.add_space(4.0);
                            }
                        });
                    }
                } else {
                    ui.label(RichText::new("时段详情").color(TN::ON_SURFACE_BRIGHT).strong());
                    ui.label(
                        RichText::new("点击左侧任意课表格子，查看课程与精确冲突周/节次。")
                            .color(TN::ON_SURFACE_MUTED)
                            .size(12.5),
                    );
                }
            });

            ui.add_space(8.0);

            // Conflict Matrix Card
            let report = build_queue_conflict_report(selected_courses, queue_items);
            let mut course_by_id: HashMap<&str, &Course> = HashMap::new();
            for c in selected_courses {
                course_by_id.insert(c.course_id.as_str(), c);
            }
            for it in queue_items {
                course_by_id
                    .entry(it.course.course_id.as_str())
                    .or_insert(&it.course);
            }
            let fmt_tag = |cid: &str| -> String {
                if let Some(c) = course_by_id.get(cid) {
                    let g = c.course_group();
                    format!("[{}｜{}]", g.label(), get_counts(g).compact_text())
                } else {
                    String::new()
                }
            };
            m3_card(ui, |ui| {
                ui.label(
                    RichText::new(format!(
                        "冲突矩阵（已选 {} | 互冲 {} 对 | 组 {}）",
                        report.selected_conflict_count(),
                        report.total_pairs(),
                        report.groups.len()
                    ))
                    .color(TN::ON_SURFACE_BRIGHT)
                    .strong()
                    .size(13.0),
                );
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(5.0, 4.0);
                    for g in CourseGroup::ALL {
                        let c = get_counts(g);
                        if g == CourseGroup::Other && c.total_active() == 0 && c.queue_paused == 0 {
                            continue;
                        }
                        let (g_bg, g_fg) = group_badge_colors(g);
                        m3_status_pill(
                            ui,
                            &format!("{} {}/{}", g.label(), c.selected, c.queue_enabled),
                            g_bg,
                            g_fg,
                        )
                        .on_hover_text(format!("{}类：{}", g.label(), c.detail_text()));
                    }
                });
                ui.add_space(6.0);
                let matrix_max_h = (total_h * 0.28).clamp(150.0, 240.0);
                egui::ScrollArea::vertical().id_salt("tt_matrix").max_height(matrix_max_h).show(ui, |ui| {
                    let mut has_any = false;
                    for it in queue_items {
                        if let Some(sum) = report.per_course.get(&it.course.course_id) {
                            for d in &sum.selected_conflicts {
                                has_any = true;
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(format!(
                                            "[已选冲突] {}{} ⇄ {}{}",
                                            it.course.display_name(),
                                            fmt_tag(&it.course.course_id),
                                            d.course_b_name,
                                            fmt_tag(&d.course_b_id)
                                        ))
                                        .color(TN::ERROR)
                                        .size(12.0),
                                    )
                                    .wrap(),
                                );
                            }
                        }
                    }
                    for d in &report.edges {
                        has_any = true;
                        let ov_txt = if d.overlaps.is_empty() {
                            "同一课程号".to_string()
                        } else {
                            d.overlaps.iter().map(|o| o.describe()).collect::<Vec<_>>().join("；")
                        };
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!(
                                    "[清单互冲] {}{} ⇄ {}{}\n  {ov_txt}",
                                    d.course_a_name,
                                    fmt_tag(&d.course_a_id),
                                    d.course_b_name,
                                    fmt_tag(&d.course_b_id),
                                    ov_txt = ov_txt
                                ))
                                .color(TN::WARNING)
                                .size(12.0),
                            )
                            .wrap(),
                        );
                    }
                    if !has_any {
                        ui.label(RichText::new("✓ 零冲突！").color(TN::SUCCESS).size(12.5));
                    }
                });
            });
        });
    });

    action
}
