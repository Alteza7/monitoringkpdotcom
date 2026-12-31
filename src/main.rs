mod ui;

use eframe::egui;
use monitoringkpdotcom::{
    announcements::{self, SheetResponse},
    api::launcher,
};
use std::sync::mpsc;
use std::thread;

fn main() -> eframe::Result {
    dotenvy::dotenv().ok();
    let _backend_guard = launcher::ensure_local_backend_running();
    let (pengumuman_tx, pengumuman_rx) = mpsc::channel();
    let initial_fetch_tx = pengumuman_tx.clone();
    thread::spawn(move || {
        let result = (|| {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|error| format!("Runtime jaringan gagal dibuat: {error}"))?;
            runtime
                .block_on(announcements::get_pengumuman())
                .map_err(|error| format!("Gagal memuat pengumuman Google Sheets: {error}"))
        })();
        let _ = initial_fetch_tx.send(SheetResponse::Snapshot(result));
    });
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
            Ok(Box::new(ui::app::App::new(pengumuman_tx, pengumuman_rx)))
        }),
    )
}
