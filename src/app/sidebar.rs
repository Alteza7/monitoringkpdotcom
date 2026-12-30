use super::{App, NavSection};
use crate::repository::LogbookRepository;
use crate::theme;
use eframe::egui::{self, Color32, Margin, RichText, Stroke, Vec2};

impl App {
    pub(super) fn render_sidebar(&mut self, ui: &mut egui::Ui) {
        let sidebar_frame = egui::Frame::new()
            .fill(theme::SIDEBAR_BG)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .inner_margin(Margin::symmetric(14, 18));

        egui::Panel::left("kp_sidebar")
            .exact_size(204.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(sidebar_frame)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    egui::Frame::new()
                        .fill(theme::TEXT)
                        .corner_radius(egui::CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(9, 5))
                        .show(ui, |ui| {
                            ui.label(RichText::new("KP").size(14.0).strong().color(theme::BG));
                        });
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(
                            RichText::new("Monitoring KP")
                                .size(13.5)
                                .strong()
                                .color(theme::TEXT),
                        );
                        ui.label(
                            RichText::new("Desktop • Monokrom")
                                .size(10.5)
                                .color(theme::MUTED),
                        );
                    });
                });

                ui.add_space(20.0);
                ui.label(RichText::new("MENU").size(10.5).color(theme::DIM).strong());
                ui.add_space(4.0);

                for section in NavSection::ALL {
                    let selected = self.active_section == section;
                    let prefix = if selected { "> " } else { "  " };
                    let suffix = if section == NavSection::Admin && !self.session.can_access_admin()
                    {
                        " [x]"
                    } else {
                        ""
                    };
                    let text_color = if selected { theme::TEXT } else { theme::MUTED };
                    let bg_fill = if selected {
                        theme::SURFACE_BOTTOM
                    } else {
                        Color32::TRANSPARENT
                    };
                    let border = if selected {
                        Stroke::new(1.0, theme::BORDER_STRONG)
                    } else {
                        Stroke::NONE
                    };

                    let btn = egui::Button::new(
                        RichText::new(format!("{prefix}{}{suffix}", section.label()))
                            .size(13.0)
                            .strong()
                            .color(text_color),
                    )
                    .fill(bg_fill)
                    .stroke(border)
                    .corner_radius(egui::CornerRadius::same(theme::CONTROL_RADIUS))
                    .min_size(Vec2::new(ui.available_width(), 34.0));

                    if ui.add(btn).clicked() {
                        self.active_section = section;
                    }
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    egui::Frame::new()
                        .fill(theme::SURFACE_TOP)
                        .stroke(Stroke::new(1.0, theme::BORDER))
                        .corner_radius(egui::CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(10, 10))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 3.0;
                            ui.label(
                                RichText::new(format!(
                                    "{} {}",
                                    self.session.role.icon(),
                                    self.session.role.label()
                                ))
                                .size(11.0)
                                .strong()
                                .color(theme::TEXT),
                            );
                            ui.label(
                                RichText::new(&self.session.display_name)
                                    .size(11.5)
                                    .color(theme::MUTED),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "Sesi {} • {} mnt",
                                    if self.session.active {
                                        "Aktif"
                                    } else {
                                        "Habis"
                                    },
                                    self.session.timeout_minutes
                                ))
                                .size(10.5)
                                .color(theme::DIM),
                            );
                            if self.session.is_read_only() {
                                ui.add_space(2.0);
                                theme::status_badge(ui, "◇", "Read-Only Demo");
                            }
                        });

                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(format!(
                            "TA {} • {}",
                            self.repo.identitas().tahun_ajaran,
                            self.repo.identitas().semester
                        ))
                        .size(10.5)
                        .color(theme::DIM),
                    );
                });
            });
    }
}
