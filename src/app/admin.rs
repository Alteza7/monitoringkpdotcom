use super::App;
use crate::repository::LogbookRepository;
use crate::theme;
use eframe::egui::{self, RichText};

impl App {
    pub(super) fn render_admin_gate(&mut self, ui: &mut egui::Ui) {
        if !self.session.can_access_admin() {
            theme::window_card(ui, "Akses Terbatas", Some("Tahap 4: Auth & Role"), |ui| {
                theme::status_badge(ui, "[x]", "Khusus Role Admin");
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Sesi saat ini adalah Tamu (READ-ONLY) dengan data demo. Mode tamu tidak pernah mendapat akses admin maupun manajemen hak akses.")
                        .size(12.5)
                        .color(theme::MUTED),
                );
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Login akun (mock), sesi + timeout, dan manajemen role akan dibangun pada Tahap 4.")
                        .size(11.5)
                        .color(theme::DIM),
                );
            });
            return;
        }

        theme::window_card(ui, "Manajemen Akun & Hak Akses", Some("Admin"), |ui| {
            for acc in self.repo.accounts() {
                ui.horizontal(|ui| {
                    theme::status_badge(ui, acc.role.icon(), acc.role.label());
                    ui.label(RichText::new(&acc.display_name).color(theme::TEXT));
                    ui.label(RichText::new(format!("({})", acc.username)).color(theme::DIM));
                });
            }
        });
    }
}
