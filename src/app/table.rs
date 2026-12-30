use crate::models::LogbookEntry;
use crate::theme;
use eframe::egui::{self, Color32, RichText, Stroke, StrokeKind, Vec2};

pub(super) fn render_rekap_table(ui: &mut egui::Ui, entries: &[LogbookEntry]) {
    if entries.is_empty() {
        ui.label(
            RichText::new("Belum ada entri logbook pada periode ini.")
                .size(12.0)
                .color(theme::DIM),
        );
        return;
    }

    egui::ScrollArea::horizontal().show(ui, |ui| {
        egui::Grid::new("rekap_table_grid")
            .num_columns(8)
            .striped(false)
            .spacing([14.0, 10.0])
            .show(ui, |ui| {
                let headers = [
                    "No",
                    "Tanggal",
                    "Jam",
                    "Kegiatan",
                    "Matkul",
                    "File Progres",
                    "File Foto",
                    "Status",
                ];
                for header in headers {
                    ui.label(
                        RichText::new(header)
                            .size(11.5)
                            .strong()
                            .color(theme::MUTED),
                    );
                }
                ui.end_row();

                for (idx, entry) in entries.iter().enumerate() {
                    let row_rect = ui.available_rect_before_wrap();
                    ui.painter().rect_stroke(
                        egui::Rect::from_min_size(
                            egui::Pos2::new(row_rect.left(), row_rect.top() - 4.0),
                            Vec2::new(row_rect.width(), 1.0),
                        ),
                        egui::CornerRadius::ZERO,
                        Stroke::new(0.5, Color32::from_rgb(0x23, 0x23, 0x23)),
                        StrokeKind::Inside,
                    );

                    ui.label(
                        RichText::new(format!("{}", idx + 1))
                            .size(12.0)
                            .color(theme::DIM),
                    );
                    ui.label(RichText::new(&entry.tanggal).size(12.0).color(theme::TEXT));
                    ui.label(
                        RichText::new(format!("{}-{}", entry.jam_mulai, entry.jam_selesai))
                            .size(11.5)
                            .color(theme::MUTED),
                    );
                    ui.label(
                        RichText::new(truncate_chars(&entry.kegiatan, 56))
                            .size(12.0)
                            .color(theme::TEXT),
                    );
                    let matkul = if entry.sesuai_matkul {
                        entry.matkul_terkait.as_str()
                    } else {
                        "—"
                    };
                    ui.label(RichText::new(matkul).size(11.5).color(theme::MUTED));
                    ui.label(
                        RichText::new(entry.file_progres.as_deref().unwrap_or("—"))
                            .size(11.5)
                            .color(theme::MUTED),
                    );
                    ui.label(
                        RichText::new(entry.file_foto.as_deref().unwrap_or("—"))
                            .size(11.5)
                            .color(theme::MUTED),
                    );
                    theme::status_badge(
                        ui,
                        entry.status_simpan.icon(),
                        entry.status_simpan.label(),
                    );
                    ui.end_row();
                }
            });
    });
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}...")
    } else {
        collected
    }
}
