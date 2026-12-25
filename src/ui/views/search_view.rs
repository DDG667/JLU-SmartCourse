//! Material 3 + Tokyo Night Full-Catalog Course Search view with all JLU web categories.

use eframe::egui::{self, Align, Color32, Layout, RichText, Vec2};

use crate::core::conflict_engine::analyze_course_conflicts;
use crate::models::{
    course_type_label, BatchInfo, ConflictSeverity, Course, GrabItem, DAY_NAMES,
};
use crate::ui::components::{
    format_capacity_pill, m3_card, m3_filled_button, m3_filter_chip, m3_outlined_button,
    m3_status_pill, m3_text_input, m3_tonal_button, truncate_chars,
};
use crate::ui::theme::TN;

const WEB_CATEGORY_ORDER: &[&str] = &[
    "TJKC",
    "ALLKC",
    "TSJYHXKC",
    "TSJYFHXKC",
    "MYLKC",
    "SZXZBXK",
    "DYKZKC",
    "XGKC",
    "FANKC",
    "FAWKC",
    "TYKC",
    "CXKC",
    "FXKC",
    "YJSKC",
];

pub enum SearchAction {
    None,
    Query {
        class_type: String,
        page: usize,
        page_size: usize,
        keyword: String,
        only_available: bool,
    },
    AddToQueue(Course),
    AddToFavorite(Course),
    PreviewOnTimetable(Course),
}

pub struct SearchViewState {
    pub tab_types: Vec<(String, String)>, // (code, display_name)
    pub active_tab: String,
    pub keyword: String,
    pub day_filter: u8,
    pub hide_sel_conflict: bool,
    pub hide_queue_conflict: bool,
    pub only_available: bool,
    pub page: usize,
    pub page_size: usize,
    pub total: usize,
    pub results: Vec<Course>,
    pub loading: bool,
}

impl Default for SearchViewState {
    fn default() -> Self {
        let tabs: Vec<(String, String)> = [
            "TJKC", "ALLKC", "TSJYHXKC", "TSJYFHXKC", "MYLKC", "SZXZBXK", "XGKC", "TYKC",
        ]
        .iter()
        .map(|c| ((*c).to_string(), course_type_label(c).to_string()))
        .collect();
        Self {
            tab_types: tabs,
            active_tab: "ALLKC".into(),
            keyword: String::new(),
            day_filter: 0,
            hide_sel_conflict: false,
            hide_queue_conflict: false,
            only_available: false,
            page: 1,
            page_size: 30,
            total: 0,
            results: Vec::new(),
            loading: false,
        }
    }
}

impl SearchViewState {
    /// Populate tabs from batch-advertised categories; fall back to defaults only if empty.
    pub fn set_available_types(&mut self, batch: &BatchInfo) {
        let mut codes: Vec<String> = Vec::new();
        for c in &batch.clazz_type_list {
            if !matches!(c.as_str(), "YXKC" | "SCKC" | "") && !codes.iter().any(|x| x == c) {
                codes.push(c.clone());
            }
        }
        if codes.is_empty() {
            codes = vec![
                "TJKC".into(),
                "ALLKC".into(),
                "TSJYHXKC".into(),
                "TSJYFHXKC".into(),
                "MYLKC".into(),
                "SZXZBXK".into(),
                "XGKC".into(),
            ];
        }
        // Sort following official JLU web ordering while keeping unknown codes at the end
        codes.sort_by_key(|c| {
            WEB_CATEGORY_ORDER
                .iter()
                .position(|x| *x == c.as_str())
                .unwrap_or(99)
        });

        self.tab_types = codes
            .into_iter()
            .map(|code| {
                let label = batch
                    .custom_type_names
                    .get(&code)
                    .filter(|s| !s.is_empty())
                    .cloned()
                    .unwrap_or_else(|| course_type_label(&code).to_string());
                (code, label)
            })
            .collect();

        if !self.tab_types.iter().any(|(c, _)| c == &self.active_tab) {
            self.active_tab = self
                .tab_types
                .first()
                .map(|(c, _)| c.clone())
                .unwrap_or_else(|| "ALLKC".into());
        }
    }
}

pub fn render_search_view(
    ui: &mut egui::Ui,
    st: &mut SearchViewState,
    selected_courses: &[Course],
    queue_items: &[GrabItem],
) -> SearchAction {
    let mut action = SearchAction::None;
    let panel_w = ui.available_width();

    // Header
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("全校课程搜索与冲突预检")
                .color(TN::ON_SURFACE_BRIGHT)
                .size(18.5)
                .strong(),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let status = if st.loading {
                "正在查询…".to_string()
            } else {
                format!("接口共 {} 条", st.total)
            };
            m3_status_pill(ui, &status, TN::SURFACE_HIGH, TN::ON_SURFACE_VARIANT);
        });
    });
    ui.add_space(6.0);

    // Full JLU web category chips
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        for (code, label) in st.tab_types.clone() {
            let selected = st.active_tab == code;
            if m3_filter_chip(ui, &label, selected).clicked() && !selected {
                st.active_tab = code.clone();
                st.page = 1;
                action = SearchAction::Query {
                    class_type: st.active_tab.clone(),
                    page: 1,
                    page_size: st.page_size,
                    keyword: st.keyword.clone(),
                    only_available: st.only_available,
                };
            }
        }
    });
    ui.add_space(6.0);

    // Search & Filter Card
    m3_card(ui, |ui| {
        ui.horizontal(|ui| {
            let input_w = (ui.available_width() - 196.0).max(160.0);
            let resp = m3_text_input(
                ui,
                &mut st.keyword,
                "搜索课程名 / 课程号 / 教师 / 教室…",
                input_w,
                false,
            );
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));

            egui::ComboBox::from_id_salt("search_day_filter")
                .selected_text(if st.day_filter == 0 {
                    "全部星期"
                } else {
                    DAY_NAMES[st.day_filter as usize]
                })
                .width(106.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut st.day_filter, 0, "全部星期");
                    for d in 1u8..=7 {
                        ui.selectable_value(&mut st.day_filter, d, DAY_NAMES[d as usize]);
                    }
                });

            if m3_filled_button(ui, "搜索").clicked() || enter {
                st.page = 1;
                action = SearchAction::Query {
                    class_type: st.active_tab.clone(),
                    page: 1,
                    page_size: st.page_size,
                    keyword: st.keyword.clone(),
                    only_available: st.only_available,
                };
            }
        });
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if m3_filter_chip(ui, "隐藏与已选冲突", st.hide_sel_conflict).clicked() {
                st.hide_sel_conflict = !st.hide_sel_conflict;
            }
            if m3_filter_chip(ui, "隐藏与清单冲突", st.hide_queue_conflict).clicked() {
                st.hide_queue_conflict = !st.hide_queue_conflict;
            }
            if m3_filter_chip(ui, "仅看有余量", st.only_available).clicked() {
                st.only_available = !st.only_available;
                st.page = 1;
                action = SearchAction::Query {
                    class_type: st.active_tab.clone(),
                    page: 1,
                    page_size: st.page_size,
                    keyword: st.keyword.clone(),
                    only_available: st.only_available,
                };
            }
        });
    });
    ui.add_space(8.0);

    // Filter rows
    let queued_courses: Vec<Course> = queue_items.iter().map(|it| it.course.clone()).collect();
    let visible: Vec<(Course, crate::models::CourseConflictSummary)> = st
        .results
        .iter()
        .filter(|c| st.day_filter == 0 || c.time_slots.iter().any(|s| s.day_of_week == st.day_filter))
        .filter_map(|c| {
            let sum = analyze_course_conflicts(c, selected_courses, &queued_courses);
            if st.hide_sel_conflict && !sum.selected_conflicts.is_empty() {
                return None;
            }
            if st.hide_queue_conflict && !sum.queue_conflicts.is_empty() {
                return None;
            }
            Some((c.clone(), sum))
        })
        .collect();

    // Course Cards List
    let avail_h = (ui.available_height() - 42.0).max(160.0);
    egui::ScrollArea::vertical()
        .id_salt("search_results_scroll")
        .max_height(avail_h)
        .max_width(panel_w)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if visible.is_empty() {
                ui.add_space(24.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("当前筛选条件下暂无课程，试试切换分类或清空筛选条件。")
                            .color(TN::ON_SURFACE_MUTED),
                    );
                });
                return;
            }

            let card_outer_w = (panel_w - 12.0).max(420.0);
            let inner_w = (card_outer_w - 28.0).max(360.0);
            let right_w = 204.0_f32;
            let left_w = (inner_w - right_w - 10.0).max(160.0);

            for (c, summary) in &visible {
                let in_queue = queue_items.iter().any(|it| it.course.course_id == c.course_id);
                let is_sel = c.is_selected || selected_courses.iter().any(|s| s.course_id == c.course_id);

                egui::Frame::new()
                    .fill(TN::SURFACE)
                    .stroke(egui::Stroke::new(1.0_f32, TN::SURFACE_HIGHEST))
                    .corner_radius(egui::CornerRadius::same(10))
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_min_width(inner_w);
                        ui.set_max_width(inner_w);
                        ui.horizontal(|ui| {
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
                                                .size(14.0)
                                                .strong(),
                                        );
                                        m3_status_pill(
                                            ui,
                                            &format!("{:.1}学分", c.credits),
                                            TN::SURFACE_HIGH,
                                            TN::ON_SURFACE_VARIANT,
                                        );
                                        let (cap_lbl, cap_bg, cap_fg) = format_capacity_pill(c);
                                        m3_status_pill(ui, &cap_lbl, cap_bg, cap_fg);

                                        let pill_resp = if is_sel {
                                            m3_status_pill(ui, "已选课程", TN::TERTIARY_CONTAINER, TN::TERTIARY)
                                        } else {
                                            match summary.severity() {
                                                ConflictSeverity::Selected => m3_status_pill(
                                                    ui,
                                                    &summary.badge_text(),
                                                    TN::ERROR_CONTAINER,
                                                    TN::ERROR,
                                                ),
                                                ConflictSeverity::QueueOnly => m3_status_pill(
                                                    ui,
                                                    &summary.badge_text(),
                                                    TN::WARNING_CONTAINER,
                                                    TN::WARNING,
                                                ),
                                                ConflictSeverity::None => m3_status_pill(
                                                    ui,
                                                    "无冲突",
                                                    TN::SUCCESS_CONTAINER,
                                                    TN::SUCCESS,
                                                ),
                                            }
                                        };
                                        pill_resp.on_hover_text(summary.tooltip_text());
                                    });

                                    let full_sched = c.schedule_summary();
                                    let (short_sched, was_trunc) = truncate_chars(&full_sched, 105);
                                    let sub_text = format!(
                                        "{} · {} · {} · {}",
                                        c.type_label(),
                                        if c.teacher.is_empty() { "教师待定" } else { &c.teacher },
                                        if c.campus.is_empty() { "校区未知" } else { &c.campus },
                                        short_sched
                                    );
                                    let sub_resp = ui.add(
                                        egui::Label::new(
                                            RichText::new(sub_text)
                                                .color(TN::ON_SURFACE_VARIANT)
                                                .size(12.2),
                                        )
                                        .wrap(),
                                    );
                                    if was_trunc {
                                        sub_resp.on_hover_text(full_sched);
                                    }
                                },
                            );

                            let row_h = left_resp.response.rect.height().max(34.0);
                            ui.allocate_ui_with_layout(
                                Vec2::new(right_w, row_h),
                                Layout::right_to_left(Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    if m3_outlined_button(ui, "课表").on_hover_text("在周课表中预览位置与冲突").clicked() {
                                        action = SearchAction::PreviewOnTimetable(c.clone());
                                    }
                                    let fav_label = if c.is_favorited { "★" } else { "☆" };
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(fav_label)
                                                    .color(if c.is_favorited { TN::WARNING } else { TN::ON_SURFACE_VARIANT })
                                                    .size(15.0),
                                            )
                                            .fill(Color32::TRANSPARENT)
                                            .stroke(egui::Stroke::new(1.0_f32, TN::OUTLINE_VARIANT))
                                            .corner_radius(egui::CornerRadius::same(8))
                                            .min_size(Vec2::new(34.0, 32.0)),
                                        )
                                        .on_hover_text("同步收藏到选课官网（受官网数量限制）")
                                        .clicked()
                                    {
                                        action = SearchAction::AddToFavorite(c.clone());
                                    }

                                    ui.add_enabled_ui(!is_sel && !in_queue, |ui| {
                                        let lbl = if is_sel {
                                            "已选"
                                        } else if in_queue {
                                            "已在清单"
                                        } else {
                                            "+ 清单"
                                        };
                                        if m3_tonal_button(ui, lbl).clicked() {
                                            action = SearchAction::AddToQueue(c.clone());
                                        }
                                    });
                                },
                            );
                        });
                    });
                ui.add_space(5.0);
            }
        });

    // Pagination footer
    let total_pages = (st.total + st.page_size - 1).max(1) / st.page_size.max(1);
    let total_pages = total_pages.max(1);
    ui.add_space(6.0);
    ui.allocate_ui_with_layout(
        Vec2::new(panel_w, 34.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_max_width(panel_w);
            ui.label(
                RichText::new(format!("显示 {} 条 / 共 {} 条", visible.len(), st.total))
                    .color(TN::ON_SURFACE_MUTED)
                    .size(12.0),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(st.page < total_pages, |ui| {
                    if m3_outlined_button(ui, "下一页").clicked() {
                        st.page += 1;
                        action = SearchAction::Query {
                            class_type: st.active_tab.clone(),
                            page: st.page,
                            page_size: st.page_size,
                            keyword: st.keyword.clone(),
                            only_available: st.only_available,
                        };
                    }
                });
                ui.label(
                    RichText::new(format!("第 {} / {} 页", st.page, total_pages))
                        .color(TN::ON_SURFACE_VARIANT)
                        .size(12.5),
                );
                ui.add_enabled_ui(st.page > 1, |ui| {
                    if m3_outlined_button(ui, "上一页").clicked() {
                        st.page -= 1;
                        action = SearchAction::Query {
                            class_type: st.active_tab.clone(),
                            page: st.page,
                            page_size: st.page_size,
                            keyword: st.keyword.clone(),
                            only_available: st.only_available,
                        };
                    }
                });
            });
        },
    );

    action
}
