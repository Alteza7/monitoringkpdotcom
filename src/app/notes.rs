use super::App;
use crate::repository::LogbookRepository;
use crate::theme;
use eframe::egui::{self, Margin, RichText, Stroke};

impl App {
    pub(super) fn render_catatan_preview(&mut self, ui: &mut egui::Ui) {
        let notes = self.repo.notes_by_week(self.active_week);
        theme::window_card(
            ui,
            &format!("Catatan Pembimbing — Minggu {}", self.active_week),
            Some("Tahap 3: Tambah & Riwayat"),
            |ui| {
                if notes.is_empty() {
                    ui.label(
                        RichText::new("Belum ada catatan pembimbing pada minggu ini.")
                            .color(theme::DIM),
                    );
                    return;
                }
                for note in notes {
                    egui::Frame::new()
                        .fill(theme::SURFACE_TOP)
                        .stroke(Stroke::new(1.0, theme::BORDER))
                        .corner_radius(egui::CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(12, 10))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.horizontal(|ui| {
                                theme::status_badge(ui, "▪", note.source.label());
                                ui.label(
                                    RichText::new(&note.author)
                                        .size(12.0)
                                        .strong()
                                        .color(theme::TEXT),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            RichText::new(&note.tanggal)
                                                .size(11.0)
                                                .color(theme::DIM),
                                        );
                                    },
                                );
                            });
                            ui.add_space(6.0);
                            ui.label(RichText::new(&note.isi).size(12.0).color(theme::MUTED));
                        });
                    ui.add_space(8.0);
                }
            },
        );
    }
}
