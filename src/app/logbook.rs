use super::{table::render_rekap_table, App};
use crate::models::LogbookEntry;
use crate::repository::LogbookRepository;
use crate::theme;
use eframe::egui::{self, RichText};

impl App {
    pub(super) fn render_logbook_preview(&mut self, ui: &mut egui::Ui) {
        let entries: Vec<LogbookEntry> = self.repo.logbooks().to_vec();
        theme::window_card(
            ui,
            "Daftar Logbook Harian",
            Some("Tahap 2: Form & CRUD"),
            |ui| {
                ui.label(
                    RichText::new("Tahap 1 menampilkan data dummy dari MockRepository. Form input (maks 4000 karakter, validasi HH:MM, matkul wajib jika 'Ya', peringatan kata SQL, status simpan, dan hapus dengan konfirmasi) akan diaktifkan pada Tahap 2.")
                        .size(12.0)
                        .color(theme::MUTED),
                );
                ui.add_space(10.0);
                render_rekap_table(ui, &entries);
            },
        );
    }
}
