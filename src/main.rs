#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Entry point for JLU SmartCourse v2.0 (Rust + Material Design 3 + Tokyo Night).

use eframe::egui;
use jlu_smart_course::ui::app::SmartCourseApp;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("吉林大学智能选课抢课软件 — JLU SmartCourse")
            .with_inner_size([1320.0, 820.0])
            .with_min_inner_size([1040.0, 680.0]),
        ..Default::default()
    };

    eframe::run_native(
        "JLU SmartCourse",
        options,
        Box::new(|cc| Ok(Box::new(SmartCourseApp::new(cc)))),
    )
}
