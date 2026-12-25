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
    Settings,
    Profile,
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
            let hy = body.top() + body.height() * 0.34;
            painter.line_segment([Pos2::new(body.left(), hy), Pos2::new(body.right(), hy)], stroke);
            for dx in [-0.24_f32, 0.24_f32] {
                let px = center.x + size * dx;
                painter.line_segment(
                    [Pos2::new(px, body.top() - s * 0.18), Pos2::new(px, body.top() + s * 0.14)],
                    stroke,
                );
            }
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
            painter.rect_filled(sq, CornerRadius::same(2), color);
        }
        M3Icon::Settings => {
            let outer_r = s * 0.54;
            let inner_r = s * 0.24;
            let ring_stroke = Stroke::new((sw * 1.15).max(1.5_f32), color);
            let tooth_stroke = Stroke::new((sw * 1.35).max(1.8_f32), color);
            painter.circle_stroke(center, outer_r, ring_stroke);
            painter.circle_stroke(center, inner_r, ring_stroke);
            let r1 = s * 0.62;
            let r2 = s * 0.88;
            for i in 0..8 {
                let angle = (i as f32) * std::f32::consts::FRAC_PI_4;
                let (cs, sn) = (angle.cos(), angle.sin());
                painter.line_segment(
                    [
                        Pos2::new(center.x + r1 * cs, center.y + r1 * sn),
                        Pos2::new(center.x + r2 * cs, center.y + r2 * sn),
                    ],
                    tooth_stroke,
                );
            }
        }
        M3Icon::Profile => {
            let head_c = Pos2::new(center.x, center.y - s * 0.30);
            painter.circle_stroke(head_c, s * 0.34, stroke);
            let mut pts = Vec::with_capacity(13);
            let rx = s * 0.72;
            let ry = s * 0.56;
            let base_y = center.y + s * 0.85;
            for i in 0..=12 {
                let angle = std::f32::consts::PI * (1.0 - i as f32 / 12.0);
                pts.push(Pos2::new(
                    center.x + rx * angle.cos(),
                    base_y - ry * angle.sin(),
                ));
            }
            painter.add(egui::Shape::line(pts, stroke));
        }
    }
}

/// Core painted button helper guaranteeing 100% mathematically centered text in every layout.
#[allow(clippy::too_many_arguments)]
fn m3_button_painted(
    ui: &mut Ui,
    label: &str,
    width_opt: Option<f32>,
    height: f32,
    radius: u8,
    fill: Color32,
    hover_fill: Color32,
    stroke: Stroke,
    fg: Color32,
    font_size: f32,
) -> Response {
    let font_id = FontId::proportional(font_size);
    let galley = ui.painter().layout_no_wrap(label.to_string(), font_id.clone(), fg);
    let auto_w = (galley.size().x + 24.0).max(40.0);
    let w = width_opt.unwrap_or(auto_w).max(auto_w.min(width_opt.unwrap_or(auto_w)));
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, height), Sense::click());
    if ui.is_rect_visible(rect) {
        let enabled = ui.is_enabled();
        let bg = if !enabled {
            TN::SURFACE_HIGH
        } else if resp.is_pointer_button_down_on() {
            TN::PRIMARY_CONTAINER
        } else if resp.hovered() {
            hover_fill
        } else {
            fill
        };
        let eff_fg = if enabled { fg } else { TN::ON_SURFACE_MUTED };
        let eff_stroke = if !enabled {
            Stroke::new(1.0_f32, TN::OUTLINE_VARIANT)
        } else if resp.hovered() && stroke.width > 0.0 {
            Stroke::new(stroke.width.max(1.0_f32), TN::PRIMARY)
        } else {
            stroke
        };
        ui.painter().rect(
            rect,
            CornerRadius::same(radius),
            bg,
            eff_stroke,
            egui::StrokeKind::Inside,
        );
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, font_id, eff_fg);
    }
    resp
}

/// Crisp single-line text input with vertically centered text and blue focus ring.
pub fn m3_text_input(
    ui: &mut Ui,
    value: &mut String,
    hint: &str,
    width: f32,
    password: bool,
) -> Response {
    let h = 36.0_f32;
    let id = ui.next_auto_id();
    let has_focus = ui.memory(|m| m.has_focus(id));
    let stroke = if has_focus {
        Stroke::new(1.4_f32, TN::PRIMARY)
    } else {
        Stroke::new(1.0_f32, TN::OUTLINE_VARIANT)
    };
    let mut inner_resp: Option<Response> = None;
    Frame::new()
        .fill(TN::SURFACE_LOW)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(11, 0))
        .show(ui, |ui| {
            let iw = (width - 22.0).max(40.0);
            ui.set_min_size(Vec2::new(iw, h));
            ui.set_max_size(Vec2::new(iw, h));
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let r = ui.add_sized(
                    [iw, h],
                    egui::TextEdit::singleline(value)
                        .id(id)
                        .password(password)
                        .hint_text(RichText::new(hint).color(TN::ON_SURFACE_MUTED))
                        .vertical_align(Align::Center)
                        .frame(false),
                );
                inner_resp = Some(r);
            });
        });
    inner_resp.unwrap()
}

/// Clean multiline text input with `8px` radius and focus border.
pub fn m3_text_multiline(
    ui: &mut Ui,
    value: &mut String,
    hint: &str,
    width: f32,
    height: f32,
) -> Response {
    let id = ui.next_auto_id();
    let has_focus = ui.memory(|m| m.has_focus(id));
    let stroke = if has_focus {
        Stroke::new(1.4_f32, TN::PRIMARY)
    } else {
        Stroke::new(1.0_f32, TN::OUTLINE_VARIANT)
    };
    let mut inner_resp: Option<Response> = None;
    Frame::new()
        .fill(TN::SURFACE_LOW)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            let r = ui.add_sized(
                [(width - 20.0).max(60.0), (height - 16.0).max(36.0)],
                egui::TextEdit::multiline(value)
                    .id(id)
                    .hint_text(RichText::new(hint).color(TN::ON_SURFACE_MUTED))
                    .frame(false),
            );
            inner_resp = Some(r);
        });
    inner_resp.unwrap()
}

/// Elevated tonal card container (crisp `10px` radius, full width).
pub fn m3_card<R>(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    let target_w = ui.available_width();
    Frame::new()
        .fill(TN::SURFACE)
        .stroke(Stroke::new(1.0_f32, TN::SURFACE_HIGHEST))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            let inner_w = (target_w - 28.0).max(0.0);
            ui.vertical(|ui| {
                ui.set_min_width(inner_w);
                ui.set_max_width(inner_w);
                add_contents(ui)
            })
            .inner
        })
        .inner
}

/// Tinted card container (`10px` radius, full width).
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
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            let inner_w = (target_w - 28.0).max(0.0);
            ui.vertical(|ui| {
                ui.set_min_width(inner_w);
                ui.set_max_width(inner_w);
                add_contents(ui)
            })
            .inner
        })
        .inner
}

/// Filled Primary Button (Tokyo Blue, `8px` radius, dead-center text).
pub fn m3_filled_button(ui: &mut Ui, label: &str) -> Response {
    m3_button_painted(
        ui,
        label,
        None,
        34.0,
        8,
        TN::PRIMARY,
        Color32::from_rgb(0x8d, 0xb1, 0xff),
        Stroke::NONE,
        TN::ON_PRIMARY,
        13.5,
    )
}

/// Full-width Filled Primary Button (dead-center text).
pub fn m3_filled_button_full(ui: &mut Ui, label: &str, height: f32) -> Response {
    let w = ui.available_width();
    m3_button_painted(
        ui,
        label,
        Some(w),
        height,
        8,
        TN::PRIMARY,
        Color32::from_rgb(0x8d, 0xb1, 0xff),
        Stroke::NONE,
        TN::ON_PRIMARY,
        14.0,
    )
}

/// Tonal Button (Primary Container, `8px` radius, dead-center text).
pub fn m3_tonal_button(ui: &mut Ui, label: &str) -> Response {
    m3_button_painted(
        ui,
        label,
        None,
        32.0,
        8,
        TN::PRIMARY_CONTAINER,
        Color32::from_rgb(0x31, 0x40, 0x6b),
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0x7a, 0xa2, 0xf7, 70)),
        TN::PRIMARY,
        13.0,
    )
}

/// Outlined Button (`8px` radius, dead-center text).
pub fn m3_outlined_button(ui: &mut Ui, label: &str) -> Response {
    m3_button_painted(
        ui,
        label,
        None,
        32.0,
        8,
        Color32::TRANSPARENT,
        TN::SURFACE_HIGH,
        Stroke::new(1.0_f32, TN::OUTLINE_VARIANT),
        TN::ON_SURFACE,
        13.0,
    )
}

/// Success Button (Tokyo Green, `8px` radius, dead-center text).
pub fn m3_success_button(ui: &mut Ui, label: &str) -> Response {
    m3_button_painted(
        ui,
        label,
        None,
        34.0,
        8,
        TN::SUCCESS_CONTAINER,
        Color32::from_rgb(0x2d, 0x44, 0x2f),
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0x9e, 0xce, 0x6a, 120)),
        TN::SUCCESS,
        13.0,
    )
}

/// Danger Button (Tokyo Coral Red, `8px` radius, dead-center text).
pub fn m3_danger_button(ui: &mut Ui, label: &str) -> Response {
    m3_button_painted(
        ui,
        label,
        None,
        32.0,
        8,
        TN::ERROR_CONTAINER,
        Color32::from_rgb(0x4d, 0x26, 0x33),
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0xf7, 0x76, 0x8e, 120)),
        TN::ERROR,
        13.0,
    )
}

/// Extended Floating Action Button (`8px` radius, mathematically centered icon + label).
pub fn m3_fab(ui: &mut Ui, icon: M3Icon, label: &str, is_running: bool) -> Response {
    let fill = if is_running { TN::ERROR_CONTAINER } else { TN::PRIMARY };
    let hover_fill = if is_running {
        Color32::from_rgb(0x4d, 0x26, 0x33)
    } else {
        Color32::from_rgb(0x8d, 0xb1, 0xff)
    };
    let fg = if is_running { TN::ERROR } else { TN::ON_PRIMARY };
    let stroke = if is_running {
        Stroke::new(1.2_f32, TN::ERROR)
    } else {
        Stroke::NONE
    };
    let desired = Vec2::new(ui.available_width(), 40.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if ui.is_rect_visible(rect) {
        let bg = if resp.hovered() { hover_fill } else { fill };
        ui.painter()
            .rect(rect, CornerRadius::same(8), bg, stroke, egui::StrokeKind::Inside);
        let font = FontId::proportional(13.5);
        let text_w = ui.painter().layout_no_wrap(label.to_string(), font.clone(), fg).size().x;
        let icon_sz = 15.0_f32;
        let gap = 7.0_f32;
        let total = icon_sz + gap + text_w;
        let start_x = rect.center().x - total * 0.5;
        draw_m3_icon(
            ui.painter(),
            Pos2::new(start_x + icon_sz * 0.5, rect.center().y),
            icon_sz,
            icon,
            fg,
        );
        ui.painter().text(
            Pos2::new(start_x + icon_sz + gap, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            font,
            fg,
        );
    }
    resp
}

/// Filter / Category Chip (`8px` radius, dead-center text).
pub fn m3_filter_chip(ui: &mut Ui, label: &str, selected: bool) -> Response {
    let text = if selected {
        format!("✓ {label}")
    } else {
        label.to_string()
    };
    let (fill, hover_fill, stroke, fg) = if selected {
        (
            TN::PRIMARY_CONTAINER,
            Color32::from_rgb(0x31, 0x40, 0x6b),
            Stroke::new(1.2_f32, TN::PRIMARY),
            TN::ON_SURFACE_BRIGHT,
        )
    } else {
        (
            TN::SURFACE_HIGH,
            TN::SURFACE_HIGHEST,
            Stroke::new(1.0_f32, TN::OUTLINE_VARIANT),
            TN::ON_SURFACE_VARIANT,
        )
    };
    m3_button_painted(ui, &text, None, 28.0, 8, fill, hover_fill, stroke, fg, 12.2)
}

/// Compact status pill badge (`6px` radius).
pub fn m3_status_pill(ui: &mut Ui, text: &str, bg: Color32, fg: Color32) -> Response {
    Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(fg).size(11.8).strong())
        })
        .response
}

/// Sleek compact Android Toggle Switch (`38x20` pill track).
pub fn m3_switch(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        let desired = Vec2::new(38.0, 20.0);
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
                Stroke::new(1.4_f32, TN::OUTLINE)
            };
            ui.painter().rect(
                rect,
                CornerRadius::same(10),
                track_fill,
                track_stroke,
                egui::StrokeKind::Inside,
            );

            let thumb_r = egui::lerp(6.0_f32..=7.5_f32, t);
            let thumb_x = egui::lerp((rect.left() + 10.0)..=(rect.right() - 10.0), t);
            let thumb_color = if *on { TN::ON_PRIMARY } else { TN::ON_SURFACE_VARIANT };
            ui.painter()
                .circle_filled(egui::pos2(thumb_x, rect.center().y), thumb_r, thumb_color);
        }
        if !label.is_empty() {
            let lbl_resp = ui.add(
                egui::Label::new(RichText::new(label).color(TN::ON_SURFACE).size(13.0))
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

/// Connected Segmented Button (2 options, `10px` outer / `7px` inner, dead-center labels).
pub fn m3_segmented_2(ui: &mut Ui, left_label: &str, right_label: &str, select_right: &mut bool) -> bool {
    let mut changed = false;
    let total_w = ui.available_width().clamp(220.0, 560.0);
    let inner_w = (total_w - 8.0).max(200.0);
    let half_w = (inner_w - 4.0) / 2.0;

    Frame::new()
        .fill(TN::SURFACE_LOW)
        .stroke(Stroke::new(1.0_f32, TN::OUTLINE_VARIANT))
        .corner_radius(CornerRadius::same(10))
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
                if m3_button_painted(
                    ui,
                    &left_txt,
                    Some(half_w),
                    30.0,
                    7,
                    if !*select_right { TN::PRIMARY_CONTAINER } else { Color32::TRANSPARENT },
                    if !*select_right { TN::PRIMARY_CONTAINER } else { TN::SURFACE_HIGH },
                    Stroke::NONE,
                    if !*select_right { TN::ON_SURFACE_BRIGHT } else { TN::ON_SURFACE_VARIANT },
                    13.0,
                )
                .clicked()
                    && *select_right
                {
                    *select_right = false;
                    changed = true;
                }

                if m3_button_painted(
                    ui,
                    &right_txt,
                    Some(half_w),
                    30.0,
                    7,
                    if *select_right { TN::PRIMARY_CONTAINER } else { Color32::TRANSPARENT },
                    if *select_right { TN::PRIMARY_CONTAINER } else { TN::SURFACE_HIGH },
                    Stroke::NONE,
                    if *select_right { TN::ON_SURFACE_BRIGHT } else { TN::ON_SURFACE_VARIANT },
                    13.0,
                )
                .clicked()
                    && !*select_right
                {
                    *select_right = true;
                    changed = true;
                }
            });
        });
    changed
}

/// Navigation Rail destination item (`8px` radius, vector icon, badge).
pub fn m3_nav_item(ui: &mut Ui, icon: M3Icon, label: &str, badge: Option<&str>, active: bool) -> Response {
    let width = ui.available_width();
    let desired = Vec2::new(width, 38.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());

    if ui.is_rect_visible(rect) {
        let fill = if active {
            TN::PRIMARY_CONTAINER
        } else if resp.hovered() {
            TN::SURFACE_HIGH
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
        if active {
            let bar = egui::Rect::from_min_size(
                egui::pos2(rect.left() + 4.0, rect.center().y - 9.0),
                Vec2::new(3.0, 18.0),
            );
            ui.painter().rect_filled(bar, CornerRadius::same(2), TN::PRIMARY);
        }

        let fg = if active { TN::ON_SURFACE_BRIGHT } else { TN::ON_SURFACE_VARIANT };
        let icon_color = if active { TN::PRIMARY } else { TN::ON_SURFACE_MUTED };
        draw_m3_icon(
            ui.painter(),
            egui::pos2(rect.left() + 24.0, rect.center().y),
            15.5,
            icon,
            icon_color,
        );
        ui.painter().text(
            egui::pos2(rect.left() + 44.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.5),
            fg,
        );
        if let Some(b) = badge {
            let b_rect = egui::Rect::from_center_size(
                egui::pos2(rect.right() - 20.0, rect.center().y),
                Vec2::new(26.0, 18.0),
            );
            ui.painter().rect_filled(
                b_rect,
                CornerRadius::same(6),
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

/// Floating Snackbar (`8px` radius, colored left accent stripe).
pub fn m3_snackbar(ui: &mut Ui, message: &str, accent: Color32, on_dismiss: &mut bool) {
    Frame::new()
        .fill(TN::SURFACE_HIGHEST)
        .stroke(Stroke::new(1.0_f32, TN::OUTLINE_VARIANT))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(14, 9))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (stripe_rect, _) = ui.allocate_exact_size(Vec2::new(4.0, 18.0), Sense::hover());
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

/// Unified Material 3 modal confirmation dialog with translucent scrim and Escape-to-cancel.
/// Returns `Some(true)` on confirm, `Some(false)` on cancel/Escape, or `None` while still open.
pub fn m3_confirm_dialog(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    message: &str,
    detail: Option<&str>,
    confirm_label: &str,
) -> Option<bool> {
    let mut result = None;
    let screen = ctx.screen_rect();
    egui::Area::new(egui::Id::new((id, "scrim")))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(
                rect,
                CornerRadius::same(0),
                Color32::from_rgba_unmultiplied(10, 11, 18, 150),
            );
        });

    egui::Window::new(title)
        .id(egui::Id::new(id))
        .order(egui::Order::Foreground)
        .collapsible(false)
        .resizable(false)
        .title_bar(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .min_width(420.0)
        .max_width(420.0)
        .frame(
            Frame::new()
                .fill(TN::SURFACE)
                .stroke(Stroke::new(1.0_f32, TN::OUTLINE_VARIANT))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::same(18)),
        )
        .show(ctx, |ui| {
            ui.set_min_width(384.0);
            ui.set_max_width(384.0);
            ui.horizontal(|ui| {
                m3_status_pill(ui, "二次确认", TN::ERROR_CONTAINER, TN::ERROR);
                ui.label(
                    RichText::new(title)
                        .color(TN::ON_SURFACE_BRIGHT)
                        .size(15.5)
                        .strong(),
                );
            });
            ui.add_space(10.0);
            ui.add(
                egui::Label::new(RichText::new(message).color(TN::ON_SURFACE).size(13.5)).wrap(),
            );
            if let Some(d) = detail {
                if !d.trim().is_empty() {
                    ui.add_space(8.0);
                    Frame::new()
                        .fill(TN::SURFACE_LOW)
                        .stroke(Stroke::new(1.0_f32, TN::SURFACE_HIGHEST))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.set_min_width(360.0);
                            ui.set_max_width(360.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(d).color(TN::ON_SURFACE_VARIANT).size(12.0),
                                )
                                .wrap(),
                            );
                        });
                }
            }
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if m3_danger_button(ui, confirm_label).clicked() {
                        result = Some(true);
                    }
                    if m3_outlined_button(ui, "取消").clicked() {
                        result = Some(false);
                    }
                });
            });
        });

    if result.is_none() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        result = Some(false);
    }
    result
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
