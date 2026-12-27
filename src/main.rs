#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use caimeng_workshop::model::{APP_NAME, APP_VERSION};
use caimeng_workshop::ui::app::WorkshopApp;
use eframe::egui;

fn load_icon() -> Option<egui::IconData> {
    let image = image::load_from_memory(include_bytes!("../assets/icon.png"))
        .ok()?
        .into_rgba8();
    let (width, height) = image.dimensions();
    Some(egui::IconData {
        rgba: image.into_raw(),
        width,
        height,
    })
}

fn main() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(format!("{APP_NAME} {APP_VERSION}"))
        .with_app_id("caimeng-workshop")
        .with_inner_size([1320.0, 840.0])
        .with_min_inner_size([1040.0, 700.0]);
    if let Some(icon) = load_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        APP_NAME,
        options,
        Box::new(|cc| Ok(Box::new(WorkshopApp::new(cc)?))),
    )
}
