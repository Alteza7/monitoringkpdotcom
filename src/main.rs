mod app;
mod auth;
mod backend_launcher;
mod chat;
mod database;
mod form;
mod models;
mod monitor;
mod monitoring_api_client;
mod monitoring_types;
mod portal;
mod repository;
mod theme;
mod validation;
mod widgets;

use eframe::egui;

fn main() -> eframe::Result {
    dotenvy::dotenv().ok(); // periode logbook PENS_LOGBOOK_* dibaca dari .env
    let _backend_guard = backend_launcher::ensure_local_backend_running();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Monitoring KP")
            .with_inner_size([1220.0, 760.0])
            .with_min_inner_size([920.0, 620.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Monitoring KP",
        options,
        Box::new(|cc| {
            chat::pasang_font_tebal(&cc.egui_ctx);
            theme::apply_theme(&cc.egui_ctx);
            cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
            Ok(Box::new(app::App::new()))
        }),
    )
}
