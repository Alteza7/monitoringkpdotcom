use crate::ui::theme;
use crate::ui::widgets::pop;
use eframe::egui::{self, Align2, FontId, RichText, Sense, Vec2};

#[derive(Default)]
pub struct LoginForm {
    pub username: String,
    pub password: String,
    pub error: Option<String>,
    muncul: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct LoginCredentials {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Clone)]
pub enum LoginAction {
    Submit(LoginCredentials),
    OpenMonitoring,
}

pub fn login_screen(
    ui: &mut egui::Ui,
    form: &mut LoginForm,
    busy: bool,
) -> Option<LoginAction> {
    let mut result = None;
    let now = ui.input(|i| i.time);
    let umur = Some((now - *form.muncul.get_or_insert(now)) as f32).filter(|u| *u < 1.2);
    let frame = egui::Frame::new().fill(theme::bg());
    egui::CentralPanel::default().frame(frame).show(ui, |ui| {
        theme::draw_dot_grid(ui.painter(), ui.max_rect());
        ui.add_space((ui.available_height() * 0.5 - 230.0).max(16.0));
        ui.vertical_centered(|ui| {
            ui.set_max_width(340.0);
            pop(ui, 0, umur, |ui| {
                let t = ui.input(|i| i.time) as f32;
                let (rect, _) = ui.allocate_exact_size(Vec2::new(80.0, 80.0), Sense::hover());
                let badge = egui::Rect::from_center_size(
                    rect.center() + Vec2::new(0.0, (t * 2.5).sin() * 5.0),
                    Vec2::splat(60.0),
                );
                ui.painter().rect_filled(badge, 16, theme::text());
                ui.painter().text(
                    badge.center(),
                    Align2::CENTER_CENTER,
                    "KP",
                    FontId::proportional(24.0),
                    theme::bg(),
                );
                if ui.input(|i| i.focused) {
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(33));
                }
            });
            pop(ui, 1, umur, |ui| {
                ui.label(RichText::new("Halo! Masuk dulu yuk").size(22.0).strong());
                ui.label(
                    RichText::new("Akun online.mis.pens.ac.id")
                        .size(12.0)
                        .color(theme::muted()),
                );
            });
            ui.add_space(8.0);
            pop(ui, 2, umur, |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut form.username)
                        .hint_text("Email / NetID")
                        .desired_width(f32::INFINITY)
                        .margin(egui::Margin::symmetric(10, 8)),
                );
            });
            pop(ui, 3, umur, |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut form.password)
                        .password(true)
                        .hint_text("Password")
                        .desired_width(f32::INFINITY)
                        .margin(egui::Margin::symmetric(10, 8)),
                );
            });
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            pop(ui, 4, umur, |ui| {
                let label = if busy {
                    "Menghubungkan…"
                } else {
                    "   Masuk   "
                };
                let klik = ui
                    .add_enabled_ui(!busy, |ui| theme::primary_button(ui, label))
                    .inner
                    .clicked();
                if klik || (enter && !busy)
                {
                    result = Some(LoginAction::Submit(LoginCredentials {
                        username: form.username.trim().to_string(),
                        password: std::mem::take(&mut form.password),
                    }));
                    form.error = None;
                }
                if busy {
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(100));
                }
            });
            ui.add_space(8.0);
            pop(ui, 5, umur, |ui| {
                if theme::secondary_button(ui, "Buka Monitoring Cepat").clicked() {
                    form.error = None;
                    result = Some(LoginAction::OpenMonitoring);
                }
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Monitoring Cepat dapat diakses tanpa login CAS")
                        .size(10.5)
                        .color(theme::dim()),
                );
            });
            pop(ui, 6, umur, |ui| {
                if let Some(msg) = &form.error {
                    ui.label(RichText::new(msg).size(12.0));
                }
            });
        });
    });
    result
}
