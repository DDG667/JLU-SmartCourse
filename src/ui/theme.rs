//! Tokyo Night color system & Material Design 3 (Android) egui theme + CJK font loader.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke};

/// Tokyo Night palette mapped to Material Design 3 semantic roles.
pub struct TN;

impl TN {
    // Surfaces & Neutrals
    pub const BG_BASE: Color32 = Color32::from_rgb(0x1a, 0x1b, 0x26);          // #1a1b26
    pub const SURFACE_LOW: Color32 = Color32::from_rgb(0x16, 0x16, 0x1e);      // #16161e
    pub const SURFACE: Color32 = Color32::from_rgb(0x1f, 0x23, 0x35);          // #1f2335
    pub const SURFACE_HIGH: Color32 = Color32::from_rgb(0x24, 0x28, 0x3b);     // #24283b
    pub const SURFACE_HIGHEST: Color32 = Color32::from_rgb(0x29, 0x2e, 0x42);  // #292e42
    pub const OUTLINE_VARIANT: Color32 = Color32::from_rgb(0x3b, 0x42, 0x61);  // #3b4261
    pub const OUTLINE: Color32 = Color32::from_rgb(0x54, 0x5c, 0x7e);          // #545c7e

    // Text
    pub const ON_SURFACE: Color32 = Color32::from_rgb(0xc0, 0xca, 0xf5);       // #c0caf5
    pub const ON_SURFACE_BRIGHT: Color32 = Color32::from_rgb(0xdb, 0xe4, 0xff);// #dbe4ff
    pub const ON_SURFACE_VARIANT: Color32 = Color32::from_rgb(0x9a, 0xa5, 0xce);// #9aa5ce
    pub const ON_SURFACE_MUTED: Color32 = Color32::from_rgb(0x78, 0x7c, 0x99); // #787c99

    // Brand / Primary (Tokyo Blue)
    pub const PRIMARY: Color32 = Color32::from_rgb(0x7a, 0xa2, 0xf7);          // #7aa2f7
    pub const ON_PRIMARY: Color32 = Color32::from_rgb(0x15, 0x16, 0x1e);       // #15161e
    pub const PRIMARY_CONTAINER: Color32 = Color32::from_rgb(0x28, 0x34, 0x57);// #283457

    // Secondary (Tokyo Purple)
    pub const SECONDARY: Color32 = Color32::from_rgb(0xbb, 0x9a, 0xf7);        // #bb9af7
    pub const SECONDARY_CONTAINER: Color32 = Color32::from_rgb(0x2f, 0x26, 0x48);// #2f2648

    // Tertiary (Tokyo Cyan)
    pub const TERTIARY: Color32 = Color32::from_rgb(0x7d, 0xcf, 0xff);         // #7dcfff
    pub const TERTIARY_CONTAINER: Color32 = Color32::from_rgb(0x1d, 0x36, 0x4d);// #1d364d

    // Semantic Status
    pub const SUCCESS: Color32 = Color32::from_rgb(0x9e, 0xce, 0x6a);          // #9ece6a
    pub const SUCCESS_CONTAINER: Color32 = Color32::from_rgb(0x23, 0x33, 0x24);// #233324
    pub const WARNING: Color32 = Color32::from_rgb(0xe0, 0xaf, 0x68);          // #e0af68
    pub const WARNING_CONTAINER: Color32 = Color32::from_rgb(0x38, 0x2e, 0x1e);// #382e1e
    pub const ERROR: Color32 = Color32::from_rgb(0xf7, 0x76, 0x8e);            // #f7768e
    pub const ERROR_CONTAINER: Color32 = Color32::from_rgb(0x3d, 0x20, 0x2b);  // #3d202b
}

/// 8-color dark timetable course card palette matching `DDG667/JLU_schedule` (`CourseCardColors.kt`).
/// Tuple layout: `(dark_bg, pastel_fg)`.
pub const COURSE_PALETTE: [(Color32, Color32); 8] = [
    (Color32::from_rgb(0x4A, 0x32, 0x21), Color32::from_rgb(0xFA, 0xD8, 0xC0)), // Warm Peach
    (Color32::from_rgb(0x21, 0x38, 0x4A), Color32::from_rgb(0xC9, 0xE7, 0xFF)), // Sky Blue
    (Color32::from_rgb(0x2B, 0x46, 0x25), Color32::from_rgb(0xD8, 0xF4, 0xD2)), // Mint Leaf
    (Color32::from_rgb(0x4A, 0x3E, 0x21), Color32::from_rgb(0xFF, 0xE6, 0xA8)), // Amber Gold
    (Color32::from_rgb(0x30, 0x21, 0x4A), Color32::from_rgb(0xE6, 0xD7, 0xFF)), // Lavender
    (Color32::from_rgb(0x4A, 0x21, 0x2A), Color32::from_rgb(0xFF, 0xD7, 0xE0)), // Rose Pink
    (Color32::from_rgb(0x2A, 0x41, 0x3F), Color32::from_rgb(0xD8, 0xF0, 0xEE)), // Teal Cyan
    (Color32::from_rgb(0x4A, 0x35, 0x21), Color32::from_rgb(0xFF, 0xE1, 0xC4)), // Soft Apricot
];

/// Deterministically assign a `(dark_bg, pastel_fg)` pair from `COURSE_PALETTE`.
pub fn course_card_colors(course_key: &str) -> (Color32, Color32) {
    let mut hash: u64 = 14695981039346656037;
    for b in course_key.bytes() {
        hash ^= b as u64;
        hash = hash.wrapping_mul(1099511628211);
    }
    COURSE_PALETTE[(hash as usize) % COURSE_PALETTE.len()]
}

pub fn apply_tokyo_night_m3_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.dark_mode = true;
    visuals.panel_fill = TN::BG_BASE;
    visuals.window_fill = TN::SURFACE;
    visuals.faint_bg_color = TN::SURFACE_HIGH;
    visuals.extreme_bg_color = TN::SURFACE_LOW;
    visuals.code_bg_color = TN::SURFACE_LOW;

    visuals.window_corner_radius = CornerRadius::same(12);
    visuals.window_stroke = Stroke::new(1.0_f32, TN::OUTLINE_VARIANT);
    visuals.menu_corner_radius = CornerRadius::same(10);
    visuals.override_text_color = Some(TN::ON_SURFACE);

    visuals.selection.bg_fill = TN::PRIMARY_CONTAINER;
    visuals.selection.stroke = Stroke::new(1.0_f32, TN::PRIMARY);
    visuals.hyperlink_color = TN::PRIMARY;
    visuals.warn_fg_color = TN::WARNING;
    visuals.error_fg_color = TN::ERROR;

    // Non-interactive widgets
    visuals.widgets.noninteractive.bg_fill = TN::SURFACE;
    visuals.widgets.noninteractive.weak_bg_fill = TN::SURFACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, TN::OUTLINE_VARIANT);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TN::ON_SURFACE);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);

    // Inactive widgets (outlined fields / tonal controls)
    visuals.widgets.inactive.bg_fill = TN::SURFACE_HIGH;
    visuals.widgets.inactive.weak_bg_fill = TN::SURFACE_HIGH;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, TN::OUTLINE_VARIANT);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TN::ON_SURFACE);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(8);

    // Hovered
    visuals.widgets.hovered.bg_fill = TN::SURFACE_HIGHEST;
    visuals.widgets.hovered.weak_bg_fill = TN::SURFACE_HIGHEST;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.2_f32, TN::PRIMARY);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TN::ON_SURFACE_BRIGHT);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(8);

    // Active / pressed
    visuals.widgets.active.bg_fill = TN::PRIMARY_CONTAINER;
    visuals.widgets.active.weak_bg_fill = TN::PRIMARY_CONTAINER;
    visuals.widgets.active.bg_stroke = Stroke::new(1.5_f32, TN::PRIMARY);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, TN::ON_SURFACE_BRIGHT);
    visuals.widgets.active.corner_radius = CornerRadius::same(8);

    // Open combo/menu
    visuals.widgets.open.bg_fill = TN::SURFACE_HIGHEST;
    visuals.widgets.open.weak_bg_fill = TN::SURFACE_HIGHEST;
    visuals.widgets.open.bg_stroke = Stroke::new(1.2_f32, TN::PRIMARY);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, TN::ON_SURFACE_BRIGHT);
    visuals.widgets.open.corner_radius = CornerRadius::same(8);

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.window_margin = egui::Margin::same(14);
    style.spacing.interact_size = egui::vec2(32.0, 30.0);
    style.spacing.slider_width = 160.0;
    style.spacing.scroll.bar_width = 6.0;
    style.spacing.scroll.floating = true;

    use egui::{FontId, TextStyle};
    style.text_styles.insert(TextStyle::Heading, FontId::proportional(20.0));
    style.text_styles.insert(TextStyle::Body, FontId::proportional(13.5));
    style.text_styles.insert(TextStyle::Button, FontId::proportional(13.5));
    style.text_styles.insert(TextStyle::Small, FontId::proportional(11.5));
    style.text_styles.insert(TextStyle::Monospace, FontId::monospace(12.5));

    ctx.set_style(style);
}

/// Apply live user UI preferences (density & scrollbar visibility).
pub fn apply_ui_preferences(ctx: &egui::Context, compact_ui: bool, always_show_scrollbar: bool) {
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = if compact_ui {
        egui::vec2(6.0, 5.0)
    } else {
        egui::vec2(8.0, 8.0)
    };
    style.spacing.button_padding = if compact_ui {
        egui::vec2(10.0, 4.0)
    } else {
        egui::vec2(12.0, 6.0)
    };
    style.spacing.interact_size = if compact_ui {
        egui::vec2(28.0, 26.0)
    } else {
        egui::vec2(32.0, 30.0)
    };
    style.spacing.scroll.floating = !always_show_scrollbar;
    style.spacing.scroll.bar_width = if always_show_scrollbar { 8.0 } else { 6.0 };
    ctx.set_style(style);
}

/// Shared semantic badge colors `(bg, fg)` for the 5 JLU course groups (+ fallback).
pub fn course_group_colors(g: crate::models::CourseGroup) -> (Color32, Color32) {
    use crate::models::CourseGroup;
    match g {
        CourseGroup::Required => (TN::PRIMARY_CONTAINER, TN::PRIMARY),
        CourseGroup::Tongshi => (TN::TERTIARY_CONTAINER, TN::TERTIARY),
        CourseGroup::NonTongshi => (TN::SURFACE_HIGHEST, TN::ON_SURFACE),
        CourseGroup::Meiyu => (TN::SECONDARY_CONTAINER, TN::SECONDARY),
        CourseGroup::Sizheng => (TN::WARNING_CONTAINER, TN::WARNING),
        CourseGroup::Other => (TN::SURFACE_HIGH, TN::ON_SURFACE_MUTED),
    }
}

fn candidate_cjk_font_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    #[cfg(target_os = "windows")]
    {
        for p in [
            r"C:\Windows\Fonts\msyh.ttc",
            r"C:\Windows\Fonts\msyh.ttf",
            r"C:\Windows\Fonts\Deng.ttf",
            r"C:\Windows\Fonts\simhei.ttf",
            r"C:\Windows\Fonts\simsun.ttc",
        ] {
            paths.push(PathBuf::from(p));
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        for p in [
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/TTF/LXGWWenKai-Regular.ttf",
            "/usr/share/fonts/TTF/LXGWWenKai-Medium.ttf",
            "/usr/share/fonts/wenquanyi/wqy-microhei/wqy-microhei.ttc",
            "/usr/share/fonts/wenquanyi/wqy-zenhei/wqy-zenhei.ttc",
            "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
            "/usr/share/fonts/noto-cjk/NotoSansCJK-DemiLight.ttc",
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Light.ttc",
        ] {
            paths.push(PathBuf::from(p));
        }
        // Fallback: ask fontconfig
        if let Ok(out) = std::process::Command::new("fc-match")
            .args([":lang=zh", "-f", "%{file}"])
            .output()
        {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !s.is_empty() {
                    paths.push(PathBuf::from(s));
                }
            }
        }
    }
    paths
}

pub fn build_cjk_font_definitions() -> (FontDefinitions, Option<String>) {
    let mut fonts = FontDefinitions::default();
    for path in candidate_cjk_font_paths() {
        if path.exists() {
            if let Ok(bytes) = std::fs::read(&path) {
                let name = "system_cjk".to_string();
                fonts
                    .font_data
                    .insert(name.clone(), Arc::new(FontData::from_owned(bytes)));
                fonts
                    .families
                    .entry(FontFamily::Proportional)
                    .or_default()
                    .insert(0, name.clone());
                fonts
                    .families
                    .entry(FontFamily::Monospace)
                    .or_default()
                    .push(name);
                return (fonts, Some(path.display().to_string()));
            }
        }
    }
    (fonts, None)
}

pub fn install_cjk_fonts(ctx: &egui::Context) -> Option<String> {
    let (fonts, loaded) = build_cjk_font_definitions();
    ctx.set_fonts(fonts);
    loaded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cjk_font_discovery() {
        let (defs, path) = build_cjk_font_definitions();
        assert!(!defs.families.is_empty());
        // On Linux hosts with Noto/LXGW installed, verify a real font was found
        if cfg!(target_os = "linux") && PathBuf::from("/usr/share/fonts/TTF/LXGWWenKai-Regular.ttf").exists() {
            assert!(path.is_some());
            assert!(defs.font_data.contains_key("system_cjk"));
        }
    }
}
