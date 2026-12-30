use super::{App, NavSection};
use crate::theme;
use eframe::egui::{self, Margin, RichText, Stroke};

impl App {
    pub(super) fn render_top_bar(&mut self, ui: &mut egui::Ui, total_weeks: u32) {
        let heading = match self.active_section {
            NavSection::Ringkas => format!("Minggu {}", self.active_week),
            other => other.label().to_string(),
        };

        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(heading)
                            .size(24.0)
                            .strong()
                            .color(theme::TEXT),
                    );
                    ui.add_space(8.0);
                    if ui
                        .add_enabled(
                            self.active_week > 1,
                            egui::Button::new(RichText::new("<").color(theme::TEXT))
                                .fill(theme::SURFACE_BOTTOM)
                                .stroke(Stroke::new(1.0, theme::BORDER))
                                .corner_radius(egui::CornerRadius::same(6)),
                        )
                        .clicked()
                    {
                        self.active_week -= 1;
                    }
                    ui.label(
                        RichText::new(format!("M{}/{}", self.active_week, total_weeks))
                            .size(11.5)
                            .color(theme::MUTED),
                    );
                    if ui
                        .add_enabled(
                            self.active_week < total_weeks,
                            egui::Button::new(RichText::new(">").color(theme::TEXT))
                                .fill(theme::SURFACE_BOTTOM)
                                .stroke(Stroke::new(1.0, theme::BORDER))
                                .corner_radius(egui::CornerRadius::same(6)),
                        )
                        .clicked()
                    {
                        self.active_week += 1;
                    }
                });
                ui.label(
                    RichText::new(self.active_section.subtitle())
                        .size(12.0)
                        .color(theme::MUTED),
                );
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::primary_button(ui, "+ Logbook").clicked() {
                    if self.session.is_read_only() {
                        self.notice = Some(
                            "Mode Tamu bersifat READ-ONLY. Login mahasiswa tersedia pada Tahap 4."
                                .to_string(),
                        );
                    } else {
                        self.notice = Some(
                            "Form tambah logbook beserta validasi penuh dikerjakan pada Tahap 2."
                                .to_string(),
                        );
                    }
                    self.active_section = NavSection::Logbook;
                }
                if theme::secondary_button(ui, "Info Data").clicked() {
                    self.notice = Some(format!(
                        "Repository aktif: MockRepository ({})",
                        self.repo.storage_path_label()
                    ));
                }
            });
        });

        if let Some(msg) = self.notice.clone() {
            ui.add_space(10.0);
            egui::Frame::new()
                .fill(theme::SURFACE_TOP)
                .stroke(Stroke::new(1.0, theme::BORDER_STRONG))
                .corner_radius(egui::CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 7))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("›").color(theme::TEXT).strong());
                        ui.label(RichText::new(msg).size(11.5).color(theme::MUTED));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("×").size(12.0).color(theme::MUTED),
                                    )
                                    .frame(false),
                                )
                                .clicked()
                            {
                                self.notice = None;
                            }
                        });
                    });
                });
        }
    }
}
