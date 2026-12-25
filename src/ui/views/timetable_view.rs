//! Android Google Calendar-style Material 3 Weekly Timetable + Tokyo Night Conflict Matrix.

use eframe::egui::{self, Align2, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2};

use crate::core::conflict_engine::build_queue_conflict_report;
use crate::models::{Course, GrabItem, TimeSlot, DAY_NAMES, DAY_SHORT};
use crate::ui::components::{
    m3_card, m3_filter_chip, m3_outlined_button, m3_status_pill, m3_tinted_card, m3_tonal_button,
};
use crate::ui::theme::{course_card_colors, TN};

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
struct CellEntry {
    source: &'static str, // "selected" | "queue" | "queue_paused" | "preview"
    course: Course,
    slot: TimeSlot,
}

fn short_title(name: &str, max_chars: usize) -> String {
    let mut chars = name.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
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
                .size(19.0)
                .strong(),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            m3_status_pill(ui, "预览", TN::SECONDARY_CONTAINER, TN::SECONDARY);
            m3_status_pill(ui, "冲突重叠", TN::ERROR_CONTAINER, TN::ERROR);
            m3_status_pill(ui, "每门课程独立配色 (JLU_schedule)", TN::SURFACE_HIGH, TN::ON_SURFACE_VARIANT);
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

    // Populate 12 x 7 cell matrix
    let mut cells: Vec<Vec<Vec<CellEntry>>> = vec![vec![Vec::new(); 7]; 12];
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
                cells[(sec - 1) as usize][d].push(CellEntry {
                    source: src,
                    course: course.clone(),
                    slot: slot.clone(),
                });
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
    let side_w = (total_w * 0.31).clamp(260.0, 360.0);
    let grid_w = (total_w - side_w - 14.0).max(460.0);

    ui.horizontal_top(|ui| {
        // Left: Custom-painted M3 Calendar Weekly Grid
        ui.allocate_ui(Vec2::new(grid_w, total_h), |ui| {
            let header_h = 30.0;
            let time_col_w = 50.0;
            let cell_w = ((grid_w - time_col_w - 8.0) / 7.0).max(52.0);
            let cell_h = ((total_h - header_h - 14.0) / 12.0).max(34.0);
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

                    // Rows (sections 1..=12)
                    for r in 0..12 {
                        let y = rect.top() + header_h + r as f32 * cell_h;
                        let part = if r < 4 { "早" } else if r < 8 { "午" } else { "晚" };
                        let lr = Rect::from_min_size(Pos2::new(rect.left(), y), Vec2::new(time_col_w, cell_h));
                        painter.text(
                            lr.center(),
                            Align2::CENTER_CENTER,
                            format!("{}\n{}", r + 1, part),
                            FontId::proportional(10.5),
                            TN::ON_SURFACE_MUTED,
                        );

                        // Horizontal divider (stronger between morning/afternoon/night)
                        let div_color = if r == 4 || r == 8 { TN::OUTLINE_VARIANT } else { TN::SURFACE_HIGHEST };
                        painter.line_segment(
                            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
                            Stroke::new(if r == 4 || r == 8 { 1.4_f32 } else { 0.8_f32 }, div_color),
                        );

                        for d in 0..7 {
                            let x = rect.left() + time_col_w + d as f32 * cell_w;
                            let cell_rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(cell_w, cell_h));

                            if st.active_cell == Some((r, d)) {
                                painter.rect_stroke(
                                    cell_rect.shrink(1.0),
                                    CornerRadius::same(6),
                                    Stroke::new(1.8_f32, TN::PRIMARY),
                                    egui::StrokeKind::Inside,
                                );
                            }

                            let entries = &cells[r][d];
                            if entries.is_empty() {
                                continue;
                            }

                            let mut has_conflict = false;
                            if st.highlight_conflicts && entries.len() >= 2 {
                                'outer: for i in 0..entries.len() {
                                    for j in (i + 1)..entries.len() {
                                        if entries[i].course.course_id != entries[j].course.course_id
                                            && entries[i].slot.overlaps(&entries[j].slot).is_some()
                                        {
                                            has_conflict = true;
                                            break 'outer;
                                        }
                                    }
                                }
                            }

                            let first = &entries[0];
                            let color_key = if !first.course.course_code.is_empty() {
                                &first.course.course_code
                            } else if !first.course.course_name.is_empty() {
                                &first.course.course_name
                            } else {
                                &first.course.course_id
                            };
                            let (pal_bg, pal_fg) = course_card_colors(color_key);

                            let (bg, accent, text_fg, border) = if has_conflict {
                                (
                                    eframe::egui::Color32::from_rgb(0x4A, 0x21, 0x2A),
                                    TN::ERROR,
                                    TN::ERROR,
                                    Stroke::new(1.4_f32, TN::ERROR),
                                )
                            } else if entries.iter().any(|e| e.source == "preview") {
                                (
                                    pal_bg,
                                    TN::SECONDARY,
                                    pal_fg,
                                    Stroke::new(1.3_f32, TN::SECONDARY),
                                )
                            } else if first.source == "queue_paused" {
                                (
                                    eframe::egui::Color32::from_rgba_unmultiplied(pal_bg.r(), pal_bg.g(), pal_bg.b(), 155),
                                    eframe::egui::Color32::from_rgba_unmultiplied(pal_fg.r(), pal_fg.g(), pal_fg.b(), 155),
                                    eframe::egui::Color32::from_rgba_unmultiplied(pal_fg.r(), pal_fg.g(), pal_fg.b(), 175),
                                    Stroke::NONE,
                                )
                            } else if first.source == "queue" {
                                (
                                    pal_bg,
                                    pal_fg,
                                    pal_fg,
                                    Stroke::new(
                                        1.0_f32,
                                        eframe::egui::Color32::from_rgba_unmultiplied(pal_fg.r(), pal_fg.g(), pal_fg.b(), 110),
                                    ),
                                )
                            } else {
                                // Already selected
                                (pal_bg, pal_fg, pal_fg, Stroke::NONE)
                            };

                            let card = cell_rect.shrink(2.0);
                            painter.rect(card, CornerRadius::same(6), bg, border, egui::StrokeKind::Inside);
                            // Desktop left 3px accent stripe (keeping original shape, JLU_schedule colors!)
                            let bar = Rect::from_min_size(
                                Pos2::new(card.left() + 1.0, card.top() + 3.0),
                                Vec2::new(3.0, (card.height() - 6.0).max(2.0)),
                            );
                            painter.rect_filled(bar, CornerRadius::same(2), accent);

                            let tag = match first.source {
                                "selected" => "已",
                                "queue" => "抢",
                                "queue_paused" => "停",
                                _ => "预",
                            };
                            let label = if entries.len() == 1 {
                                format!("[{tag}]{}", short_title(&first.course.course_name, 5))
                            } else if has_conflict {
                                format!("⚠ {}门冲突", entries.len())
                            } else {
                                format!("{}门课程", entries.len())
                            };
                            painter.text(
                                Pos2::new(card.center().x + 2.0, card.center().y),
                                Align2::CENTER_CENTER,
                                label,
                                FontId::proportional(10.5),
                                text_fg,
                            );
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

        // Right: M3 Side Sheet Inspector + Conflict Matrix
        ui.allocate_ui(Vec2::new(side_w, total_h), |ui| {
            m3_card(ui, |ui| {
                if let Some((r, d)) = st.active_cell {
                    ui.label(
                        RichText::new(format!("{} 第 {} 节", DAY_NAMES[d + 1], r + 1))
                            .color(TN::ON_SURFACE_BRIGHT)
                            .strong(),
                    );
                    ui.add_space(6.0);
                    let entries = &cells[r][d];
                    if entries.is_empty() {
                        ui.label(RichText::new("该节次空闲，无课程安排。").color(TN::ON_SURFACE_MUTED));
                    } else {
                        let mut conflict_lines = Vec::new();
                        for i in 0..entries.len() {
                            for j in (i + 1)..entries.len() {
                                if entries[i].course.course_id != entries[j].course.course_id {
                                    if let Some(ov) = entries[i].slot.overlaps(&entries[j].slot) {
                                        conflict_lines.push(format!(
                                            "• 《{}》⇄《{}》\n  {}",
                                            entries[i].course.display_name(),
                                            entries[j].course.display_name(),
                                            ov.describe()
                                        ));
                                    }
                                }
                            }
                        }
                        if !conflict_lines.is_empty() {
                            m3_tinted_card(ui, TN::ERROR_CONTAINER, TN::ERROR, |ui| {
                                ui.label(
                                    RichText::new(format!("⚠ 时间冲突：\n{}", conflict_lines.join("\n")))
                                        .color(TN::ERROR)
                                        .size(12.0),
                                );
                            });
                            ui.add_space(6.0);
                        }
                        egui::ScrollArea::vertical().id_salt("cell_insp").max_height(190.0).show(ui, |ui| {
                            for e in entries {
                                let ckey = if !e.course.course_code.is_empty() {
                                    &e.course.course_code
                                } else if !e.course.course_name.is_empty() {
                                    &e.course.course_name
                                } else {
                                    &e.course.course_id
                                };
                                let (pbg, pfg) = course_card_colors(ckey);
                                let (badge, bg, fg) = match e.source {
                                    "selected" => ("已选", pbg, pfg),
                                    "queue" => ("清单(启用)", pbg, pfg),
                                    "queue_paused" => ("清单(暂停)", TN::SURFACE_HIGH, TN::ON_SURFACE_MUTED),
                                    _ => ("搜索预览", TN::SECONDARY_CONTAINER, TN::SECONDARY),
                                };
                                egui::Frame::new()
                                    .fill(TN::SURFACE_HIGH)
                                    .stroke(Stroke::new(
                                        1.0_f32,
                                        eframe::egui::Color32::from_rgba_unmultiplied(pfg.r(), pfg.g(), pfg.b(), 70),
                                    ))
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(egui::Margin::same(8))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            m3_status_pill(ui, badge, bg, fg);
                                            ui.label(
                                                RichText::new(e.course.display_name())
                                                    .color(TN::ON_SURFACE_BRIGHT)
                                                    .size(12.5)
                                                    .strong(),
                                            );
                                        });
                                        ui.label(
                                            RichText::new(format!("{} · {}", e.course.teacher, e.slot.short_desc()))
                                                .color(TN::ON_SURFACE_VARIANT)
                                                .size(11.5),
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
                                ui.add_space(4.0);
                            }
                        });
                    }
                } else {
                    ui.label(RichText::new("时段详情").color(TN::ON_SURFACE_BRIGHT).strong());
                    ui.label(RichText::new("点击左侧任意课表格子，查看课程与精确冲突周/节次。").color(TN::ON_SURFACE_MUTED).size(12.5));
                }
            });

            ui.add_space(8.0);

            // Conflict Matrix Card
            let report = build_queue_conflict_report(selected_courses, queue_items);
            m3_card(ui, |ui| {
                ui.label(
                    RichText::new(format!(
                        "冲突矩阵总览（已选 {} | 互冲 {} 对 | 组 {}）",
                        report.selected_conflict_count(),
                        report.total_pairs(),
                        report.groups.len()
                    ))
                    .color(TN::ON_SURFACE_BRIGHT)
                    .strong()
                    .size(13.0),
                );
                ui.add_space(6.0);
                egui::ScrollArea::vertical().id_salt("tt_matrix").max_height(210.0).show(ui, |ui| {
                    let mut has_any = false;
                    for it in queue_items {
                        if let Some(sum) = report.per_course.get(&it.course.course_id) {
                            for d in &sum.selected_conflicts {
                                has_any = true;
                                ui.label(
                                    RichText::new(format!("[已选冲突] {} ⇄ {}", it.course.display_name(), d.course_b_name))
                                        .color(TN::ERROR)
                                        .size(12.0),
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
                        ui.label(
                            RichText::new(format!("[清单互冲] {} ⇄ {}\n  {ov_txt}", d.course_a_name, d.course_b_name))
                                .color(TN::WARNING)
                                .size(12.0),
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
