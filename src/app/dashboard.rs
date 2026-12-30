use super::{table::render_rekap_table, App, DEMO_TODAY};
use crate::models::LogbookEntry;
use crate::repository::LogbookRepository;
use crate::theme;
use eframe::egui::{self, RichText};

impl App {
    pub(super) fn render_ringkas(&mut self, ui: &mut egui::Ui) {
        let summary = self.repo.summary(self.active_week, DEMO_TODAY);
        let identitas = self.repo.identitas().clone();
        let week_entries: Vec<LogbookEntry> = self
            .repo
            .logbooks_by_week(self.active_week)
            .into_iter()
            .cloned()
            .collect();

        ui.columns(3, |cols| {
            theme::stat_card(
                &mut cols[0],
                "Entri",
                &format!("{}", summary.entri_minggu_ini),
                &format!(
                    "Hari ini {}  •  Total {} entri",
                    summary.entri_hari_ini, summary.total_entri
                ),
                "≡",
            );
            theme::stat_card(
                &mut cols[1],
                "Foto",
                &format!("{}", summary.foto_minggu_ini),
                &format!("Total {} file JPG/JPEG (maks 500 KB)", summary.total_foto),
                "[IMG]",
            );
            theme::stat_card(
                &mut cols[2],
                "PDF",
                &format!("{}", summary.pdf_minggu_ini),
                &format!("Total {} file PDF (min 1x/minggu)", summary.total_pdf),
                "[PDF]",
            );
        });

        ui.add_space(12.0);
        theme::window_card(
            ui,
            &format!("Tabel Rekap — Minggu {}", self.active_week),
            Some(&format!("{} entri", week_entries.len())),
            |ui| render_rekap_table(ui, &week_entries),
        );

        ui.add_space(12.0);
        ui.columns(2, |cols| {
            theme::window_card(
                &mut cols[0],
                "Kelengkapan & Identitas KP",
                Some("Demo"),
                |ui| {
                    let logbook_pct = (summary.kelengkapan_logbook_pct * 100.0).round() as u32;
                    let dok_pct = (summary.kelengkapan_dokumentasi_pct * 100.0).round() as u32;

                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Logbook Mingguan")
                                .size(12.0)
                                .color(theme::MUTED),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("{logbook_pct}%"))
                                    .size(12.0)
                                    .strong()
                                    .color(theme::TEXT),
                            );
                        });
                    });
                    theme::progress_bar(ui, summary.kelengkapan_logbook_pct, 8.0);
                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Dokumentasi Mingguan (PDF + Foto)")
                                .size(12.0)
                                .color(theme::MUTED),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("{dok_pct}%"))
                                    .size(12.0)
                                    .strong()
                                    .color(theme::TEXT),
                            );
                        });
                    });
                    theme::progress_bar(ui, summary.kelengkapan_dokumentasi_pct, 8.0);
                    ui.add_space(12.0);

                    egui::Grid::new("identitas_grid")
                        .num_columns(2)
                        .spacing([14.0, 6.0])
                        .show(ui, |ui| {
                            info_row(ui, "Nama", &identitas.nama);
                            info_row(ui, "NRP", &identitas.nrp);
                            info_row(ui, "Pembimbing PENS", &identitas.pembimbing_pens);
                            info_row(ui, "Tempat KP", &identitas.tempat_kp);
                            info_row(
                                ui,
                                "Periode",
                                &format!(
                                    "{} s.d. {}",
                                    identitas.tanggal_mulai, identitas.tanggal_selesai
                                ),
                            );
                            info_row(
                                ui,
                                "Tahun / Semester",
                                &format!("{} ({})", identitas.tahun_ajaran, identitas.semester),
                            );
                        });
                },
            );

            theme::window_card(&mut cols[1], "Riwayat Aktivitas", Some("Terbaru"), |ui| {
                for activity in self.repo.activities().iter().take(5) {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("•").color(theme::TEXT));
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&activity.aksi)
                                        .size(12.0)
                                        .strong()
                                        .color(theme::TEXT),
                                );
                                ui.label(RichText::new("—").size(11.0).color(theme::DIM));
                                ui.label(
                                    RichText::new(&activity.detail)
                                        .size(11.5)
                                        .color(theme::MUTED),
                                );
                            });
                            ui.label(
                                RichText::new(format!("{}  •  {}", activity.waktu, activity.aktor))
                                    .size(10.5)
                                    .color(theme::DIM),
                            );
                        });
                    });
                    ui.add_space(6.0);
                }
            });
        });
    }
}

fn info_row(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.label(RichText::new(label).size(11.5).color(theme::DIM));
    ui.label(RichText::new(value).size(12.0).color(theme::TEXT));
    ui.end_row();
}
