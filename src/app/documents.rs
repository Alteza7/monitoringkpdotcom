use super::App;
use crate::models::DocumentKind;
use crate::repository::LogbookRepository;
use crate::theme;
use eframe::egui::{self, Margin, RichText, Stroke};

impl App {
    pub(super) fn render_dokumen_preview(&mut self, ui: &mut egui::Ui) {
        let docs = self.repo.documents_by_week(self.active_week);
        theme::window_card(
            ui,
            &format!("Dokumentasi — Minggu {}", self.active_week),
            Some("Tahap 3: Upload & Buka File"),
            |ui| {
                ui.label(
                    RichText::new("Aturan aktif pada modul validasi: PDF progres maks 1 MB (minimal 1x seminggu), foto JPG/JPEG maks 500 KB.")
                        .size(12.0)
                        .color(theme::MUTED),
                );
                ui.add_space(10.0);

                if docs.is_empty() {
                    ui.label(RichText::new("Belum ada dokumen pada minggu ini.").color(theme::DIM));
                    return;
                }

                for doc in docs {
                    egui::Frame::new()
                        .fill(theme::SURFACE_TOP)
                        .stroke(Stroke::new(1.0, theme::BORDER))
                        .corner_radius(egui::CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(12, 10))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                theme::status_badge(ui, doc.kind.icon(), doc.kind.label());
                                ui.label(
                                    RichText::new(&doc.file_name)
                                        .size(12.5)
                                        .strong()
                                        .color(theme::TEXT),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let kb = doc.size_bytes as f32 / 1024.0;
                                        ui.label(
                                            RichText::new(format!(
                                                "{kb:.0} KB • {}",
                                                doc.tanggal_upload
                                            ))
                                            .size(11.0)
                                            .color(theme::MUTED),
                                        );
                                    },
                                );
                            });
                        });
                    ui.add_space(6.0);
                }

                let has_pdf = self
                    .repo
                    .documents_by_week(self.active_week)
                    .iter()
                    .any(|d| d.kind == DocumentKind::ProgresPdf);
                ui.add_space(4.0);
                if has_pdf {
                    theme::status_badge(ui, "✓", "Minimal 1 PDF minggu ini terpenuhi");
                } else {
                    theme::status_badge(ui, "!", "Belum ada PDF progres minggu ini");
                }
            },
        );
    }
}
