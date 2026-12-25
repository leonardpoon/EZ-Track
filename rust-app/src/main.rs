#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use chrono::Local;
use eframe::egui::ViewportBuilder;
use ez_track::config::DbConfig;
use ez_track::settings::Settings;
use ez_track::store::Backend;
use ez_track::ui::App;

fn main() -> eframe::Result {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"));
    let mut viewport = ViewportBuilder::default()
        .with_inner_size([1280.0, 820.0])
        .with_min_inner_size([1000.0, 600.0]);
    if let Ok(icon) = icon {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "EZ-Track",
        options,
        Box::new(|cc| {
            let settings = Settings::load(Settings::default_path());
            let ctx = cc.egui_ctx.clone();
            let backend = Backend::spawn(DbConfig::load(), move || ctx.request_repaint());
            Ok(Box::new(App::new(
                &cc.egui_ctx,
                backend,
                Local::now().date_naive(),
                settings,
            )))
        }),
    )
}
