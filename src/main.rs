mod ui;

use eframe::egui;
use monitoringkpdotcom::api::launcher;

fn main() -> eframe::Result {
    dotenvy::dotenv().ok();
    let _backend_guard = launcher::ensure_local_backend_running();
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
            ui::chat::pasang_font_tebal(&cc.egui_ctx);
            ui::theme::apply_theme(&cc.egui_ctx);
            cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
            Ok(Box::new(ui::app::App::new()))
        }),
    )
}
