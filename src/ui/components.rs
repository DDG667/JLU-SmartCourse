//! Reusable Modern Android (Material Design 3) widgets styled in Tokyo Night.

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Painter, Pos2, Rect,
    Response, RichText, Sense, Stroke, Ui, Vec2,
};

use crate::ui::theme::TN;

/// Crisp cross-platform vector icons painted with `egui::Painter` (zero missing-glyph boxes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum M3Icon {
    Search,
    Star,
    Calendar,
    Bolt,
    Check,
    Stop,
}

pub fn draw_m3_icon(painter: &Painter, center: Pos2, size: f32, icon: M3Icon, color: Color32) {
    let s = size * 0.5;
    let sw = (size * 0.12).max(1.4_f32);
    let stroke = Stroke::new(sw, color);

    match icon {
        M3Icon::Search => {
            let r = s * 0.58;
            let c = Pos2::new(center.x - s * 0.16, center.y - s * 0.16);
            painter.circle_stroke(c, r, stroke);
            let h_start = Pos2::new(c.x + r * 0.72, c.y + r * 0.72);
            let h_end = Pos2::new(center.x + s * 0.85, center.y + s * 0.85);
            painter.line_segment([h_start, h_end], stroke);
        }
        M3Icon::Star => {
            let mut pts = Vec::with_capacity(10);
            for i in 0..10 {
                let angle = -std::f32::consts::FRAC_PI_2 + (i as f32) * std::f32::consts::PI / 5.0;
                let r = if i % 2 == 0 { s * 0.9 } else { s * 0.42 };
                pts.push(Pos2::new(center.x + r * angle.cos(), center.y + r * angle.sin()));
            }
            painter.add(egui::Shape::closed_line(pts, stroke));
        }
        M3Icon::Calendar => {
            let body = Rect::from_center_size(
                Pos2::new(center.x, center.y + s * 0.08),
                Vec2::new(size * 0.82, size * 0.74),
            );
            painter.rect_stroke(body, CornerRadius::same(2), stroke, egui::StrokeKind::Inside);
            // Header divider
            let hy = body.top() + body.height() * 0.34;
            painter.line_segment([Pos2::new(body.left(), hy), Pos2::new(body.right(), hy)], stroke);
            // Binding pegs
            for dx in [-0.24_f32, 0.24_f32] {
                let px = center.x + size * dx;
                painter.line_segment(
                    [Pos2::new(px, body.top() - s * 0.18), Pos2::new(px, body.top() + s * 0.14)],
                    stroke,
                );
            }
            // Tiny day dots
            for dy in [0.55_f32, 0.78_f32] {
                for dx in [0.28_f32, 0.5_f32, 0.72_f32] {
                    painter.circle_filled(
                        Pos2::new(body.left() + body.width() * dx, body.top() + body.height() * dy),
                        (size * 0.065).max(1.0_f32),
                        color,
                    );
                }
            }
        }
        M3Icon::Bolt => {
            let pts = vec![
                Pos2::new(center.x + s * 0.14, center.y - s * 0.92),
                Pos2::new(center.x - s * 0.56, center.y + s * 0.08),
                Pos2::new(center.x - s * 0.02, center.y + s * 0.08),
                Pos2::new(center.x - s * 0.18, center.y + s * 0.92),
                Pos2::new(center.x + s * 0.58, center.y - s * 0.10),
                Pos2::new(center.x + s * 0.02, center.y - s * 0.10),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        M3Icon::Check => {
            let pts = vec![
                Pos2::new(center.x - s * 0.70, center.y + s * 0.04),
                Pos2::new(center.x - s * 0.18, center.y + s * 0.56),
                Pos2::new(center.x + s * 0.74, center.y - s * 0.48),
            ];
            painter.add(egui::Shape::line(pts, Stroke::new((sw * 1.15).max(1.8_f32), color)));
        }
        M3Icon::Stop => {
            let sq = Rect::from_center_size(center, Vec2::splat(size * 0.62));
            painter.rect_filled(sq, CornerRadius::same(3), color);
        }
    }
}

/// Elevated Material 3 tonal card container (always fills available width cleanly).
pub fn m3_card<R>(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    let target_w = ui.available_width();
    Frame::new()
        .fill(TN::SURFACE)
        .stroke(Stroke::new(1.0_f32, TN::SURFACE_HIGHEST))
        .corner_radius(CornerRadius::same(16))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_min_width((target_w - 32.0).max(0.0));
            add_contents(ui)
        })
        .inner
}

/// Elevated M3 card with custom fill & border (flush full width).
pub fn m3_tinted_card<R>(
    ui: &mut Ui,
    fill: Color32,
    border: Color32,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> R {
    let target_w = ui.available_width();
    Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_min_width((target_w - 28.0).max(0.0));
            add_contents(ui)
        })
        .inner
}

/// M3 Filled Primary Pill Button (Tokyo Blue).
pub fn m3_filled_button(ui: &mut Ui, label: &str) -> Response {
    let btn = egui::Button::new(RichText::new(label).color(TN::ON_PRIMARY).strong())
        .fill(TN::PRIMARY)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(20))
        .min_size(Vec2::new(72.0, 34.0));
    ui.add(btn)
}

/// M3 Tonal Pill Button (Primary Container).
pub fn m3_tonal_button(ui: &mut Ui, label: &str) -> Response {
    let btn = egui::Button::new(RichText::new(label).color(TN::PRIMARY).strong())
        .fill(TN::PRIMARY_CONTAINER)
        .stroke(Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(0x7a, 0xa2, 0xf7, 60),
        ))
        .corner_radius(CornerRadius::same(20))
        .min_size(Vec2::new(64.0, 32.0));
    ui.add(btn)
}

/// M3 Outlined Pill Button.
pub fn m3_outlined_button(ui: &mut Ui, label: &str) -> Response {
    let btn = egui::Button::new(RichText::new(label).color(TN::ON_SURFACE))
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::new(1.0_f32, TN::OUTLINE_VARIANT))
        .corner_radius(CornerRadius::same(20))
        .min_size(Vec2::new(56.0, 32.0));
    ui.add(btn)
}

/// M3 Success Pill Button (Tokyo Green).
pub fn m3_success_button(ui: &mut Ui, label: &str) -> Response {
    let btn = egui::Button::new(RichText::new(label).color(TN::SUCCESS).strong())
        .fill(TN::SUCCESS_CONTAINER)
        .stroke(Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(0x9e, 0xce, 0x6a, 110),
        ))
        .corner_radius(CornerRadius::same(20))
        .min_size(Vec2::new(96.0, 34.0));
    ui.add(btn)
}

/// M3 Danger Pill Button (Tokyo Coral Red).
pub fn m3_danger_button(ui: &mut Ui, label: &str) -> Response {
    let btn = egui::Button::new(RichText::new(label).color(TN::ERROR).strong())
        .fill(TN::ERROR_CONTAINER)
        .stroke(Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(0xf7, 0x76, 0x8e, 110),
        ))
        .corner_radius(CornerRadius::same(20))
        .min_size(Vec2::new(60.0, 32.0));
    ui.add(btn)
}

/// M3 Extended Floating Action Button with crisp vector icon.
pub fn m3_fab(ui: &mut Ui, icon: M3Icon, label: &str, is_running: bool) -> Response {
    let fill = if is_running { TN::ERROR_CONTAINER } else { TN::PRIMARY };
    let fg = if is_running { TN::ERROR } else { TN::ON_PRIMARY };
    let stroke = if is_running {
        Stroke::new(1.2_f32, TN::ERROR)
    } else {
        Stroke::NONE
    };
    let desired = Vec2::new(ui.available_width(), 44.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if ui.is_rect_visible(rect) {
        let bg = if resp.hovered() {
            if is_running {
                Color32::from_rgb(0x4d, 0x26, 0x33)
            } else {
                Color32::from_rgb(0x8d, 0xb1, 0xff)
            }
        } else {
            fill
        };
        ui.painter()
            .rect(rect, CornerRadius::same(16), bg, stroke, egui::StrokeKind::Inside);
        let icon_center = Pos2::new(rect.center().x - 38.0, rect.center().y);
        draw_m3_icon(ui.painter(), icon_center, 16.0, icon, fg);
        ui.painter().text(
            Pos2::new(rect.center().x - 22.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.5),
            fg,
        );
    }
    resp
}

/// M3 Filter / Category Chip (pill with ✓ prefix when selected).
pub fn m3_filter_chip(ui: &mut Ui, label: &str, selected: bool) -> Response {
    let text = if selected {
        format!("✓ {label}")
    } else {
        label.to_string()
    };
    let (fill, stroke, fg) = if selected {
        (
            TN::PRIMARY_CONTAINER,
            Stroke::new(1.2_f32, TN::PRIMARY),
            TN::ON_SURFACE_BRIGHT,
        )
    } else {
        (
            TN::SURFACE_HIGH,
            Stroke::new(1.0_f32, TN::OUTLINE_VARIANT),
            TN::ON_SURFACE_VARIANT,
        )
    };
    let btn = egui::Button::new(RichText::new(text).color(fg).size(12.5))
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(16))
        .min_size(Vec2::new(40.0, 28.0));
    ui.add(btn)
}

/// Compact M3 status pill badge.
pub fn m3_status_pill(ui: &mut Ui, text: &str, bg: Color32, fg: Color32) -> Response {
    Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(10, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(fg).size(12.0).strong())
        })
        .response
}

/// Custom-drawn Android Material Design 3 Toggle Switch.
pub fn m3_switch(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let desired = Vec2::new(44.0, 24.0);
        let (rect, mut resp) = ui.allocate_exact_size(desired, Sense::click());
        if resp.clicked() {
            *on = !*on;
            resp.mark_changed();
        }
        let t = ui.ctx().animate_bool(resp.id, *on);
        if ui.is_rect_visible(rect) {
            let track_fill = if *on { TN::PRIMARY } else { TN::SURFACE_HIGHEST };
            let track_stroke = if *on {
                Stroke::NONE
            } else {
                Stroke::new(1.5_f32, TN::OUTLINE)
            };
            ui.painter().rect(
                rect,
                CornerRadius::same(12),
                track_fill,
                track_stroke,
                egui::StrokeKind::Inside,
            );

            let thumb_r = egui::lerp(7.0_f32..=9.0_f32, t);
            let thumb_x = egui::lerp((rect.left() + 12.0)..=(rect.right() - 12.0), t);
            let thumb_color = if *on { TN::ON_PRIMARY } else { TN::ON_SURFACE_VARIANT };
            ui.painter()
                .circle_filled(egui::pos2(thumb_x, rect.center().y), thumb_r, thumb_color);
        }
        if !label.is_empty() {
            let lbl_resp = ui.add(
                egui::Label::new(RichText::new(label).color(TN::ON_SURFACE))
                    .sense(Sense::click()),
            );
            if lbl_resp.clicked() {
                *on = !*on;
                resp.mark_changed();
            }
        }
        resp
    })
    .inner
}

/// Connected M3 Segmented Button (2 options), expanding cleanly up to 560px.
pub fn m3_segmented_2(ui: &mut Ui, left_label: &str, right_label: &str, select_right: &mut bool) -> bool {
    let mut changed = false;
    let total_w = ui.available_width().clamp(220.0, 560.0);
    let inner_w = (total_w - 8.0).max(200.0);
    let half_w = (inner_w - 4.0) / 2.0;

    Frame::new()
        .fill(TN::SURFACE_LOW)
        .stroke(Stroke::new(1.0_f32, TN::OUTLINE_VARIANT))
        .corner_radius(CornerRadius::same(20))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let left_txt = if !*select_right {
                    format!("✓ {left_label}")
                } else {
                    left_label.to_string()
                };
                let right_txt = if *select_right {
                    format!("✓ {right_label}")
                } else {
                    right_label.to_string()
                };
                let l_btn = egui::Button::new(
                    RichText::new(left_txt)
                        .color(if !*select_right { TN::ON_SURFACE_BRIGHT } else { TN::ON_SURFACE_VARIANT })
                        .strong(),
                )
                .fill(if !*select_right { TN::PRIMARY_CONTAINER } else { Color32::TRANSPARENT })
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(16))
                .min_size(Vec2::new(half_w, 32.0));
                if ui.add(l_btn).clicked() && *select_right {
                    *select_right = false;
                    changed = true;
                }

                let r_btn = egui::Button::new(
                    RichText::new(right_txt)
                        .color(if *select_right { TN::ON_SURFACE_BRIGHT } else { TN::ON_SURFACE_VARIANT })
                        .strong(),
                )
                .fill(if *select_right { TN::PRIMARY_CONTAINER } else { Color32::TRANSPARENT })
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(16))
                .min_size(Vec2::new(half_w, 32.0));
                if ui.add(r_btn).clicked() && !*select_right {
                    *select_right = true;
                    changed = true;
                }
            });
        });
    changed
}

/// M3 Navigation Rail destination item with rounded stadium pill indicator and vector icon.
pub fn m3_nav_item(ui: &mut Ui, icon: M3Icon, label: &str, badge: Option<&str>, active: bool) -> Response {
    let width = ui.available_width();
    let desired = Vec2::new(width, 40.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());

    if ui.is_rect_visible(rect) {
        let fill = if active {
            TN::PRIMARY_CONTAINER
        } else if resp.hovered() {
            TN::SURFACE_HIGH
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(rect, CornerRadius::same(20), fill);
        if active {
            let bar = egui::Rect::from_min_size(
                egui::pos2(rect.left() + 6.0, rect.center().y - 9.0),
                Vec2::new(3.5, 18.0),
            );
            ui.painter().rect_filled(bar, CornerRadius::same(2), TN::PRIMARY);
        }

        let fg = if active { TN::ON_SURFACE_BRIGHT } else { TN::ON_SURFACE_VARIANT };
        let icon_color = if active { TN::PRIMARY } else { TN::ON_SURFACE_MUTED };
        draw_m3_icon(
            ui.painter(),
            egui::pos2(rect.left() + 26.0, rect.center().y),
            16.0,
            icon,
            icon_color,
        );
        ui.painter().text(
            egui::pos2(rect.left() + 46.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.5),
            fg,
        );
        if let Some(b) = badge {
            let b_rect = egui::Rect::from_center_size(
                egui::pos2(rect.right() - 22.0, rect.center().y),
                Vec2::new(28.0, 20.0),
            );
            ui.painter().rect_filled(
                b_rect,
                CornerRadius::same(10),
                if active { TN::PRIMARY } else { TN::SURFACE_HIGHEST },
            );
            ui.painter().text(
                b_rect.center(),
                Align2::CENTER_CENTER,
                b,
                FontId::proportional(11.0),
                if active { TN::ON_PRIMARY } else { TN::ON_SURFACE_VARIANT },
            );
        }
    }
    resp
}

/// Floating Material 3 Snackbar with colored left accent stripe.
pub fn m3_snackbar(ui: &mut Ui, message: &str, accent: Color32, on_dismiss: &mut bool) {
    Frame::new()
        .fill(TN::SURFACE_HIGHEST)
        .stroke(Stroke::new(1.0_f32, TN::OUTLINE_VARIANT))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(14, 9))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (stripe_rect, _) = ui.allocate_exact_size(Vec2::new(4.0, 20.0), Sense::hover());
                ui.painter().rect_filled(stripe_rect, CornerRadius::same(2), accent);
                ui.add_space(4.0);
                ui.label(RichText::new(message).color(TN::ON_SURFACE_BRIGHT).size(13.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("关闭").color(accent).strong().size(12.5))
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE),
                        )
                        .clicked()
                    {
                        *on_dismiss = true;
                    }
                });
            });
        });
}

/// Format course capacity clearly without misleading "余量 0/300".
pub fn format_capacity_pill(course: &crate::models::Course) -> (String, Color32, Color32) {
    if course.capacity <= 0 {
        if course.selected_count > 0 {
            (format!("已选 {}/不限", course.selected_count), TN::SURFACE_HIGH, TN::TERTIARY)
        } else {
            ("容量未知".to_string(), TN::SURFACE_HIGH, TN::ON_SURFACE_MUTED)
        }
    } else if course.is_full() {
        (format!("已满 {}/{}", course.selected_count, course.capacity), TN::ERROR_CONTAINER, TN::ERROR)
    } else {
        (format!("已选 {}/{}", course.selected_count, course.capacity), TN::SURFACE_HIGH, TN::TERTIARY)
    }
}

/// Truncate long text cleanly by Unicode character count.
pub fn truncate_chars(text: &str, max_chars: usize) -> (String, bool) {
    let mut chars = text.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        (format!("{head}…"), true)
    } else {
        (head, false)
    }
}
