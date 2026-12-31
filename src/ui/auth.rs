use crate::ui::theme;
use crate::ui::widgets::pop;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, RichText, Sense, Stroke, StrokeKind,
    Vec2, epaint::Shadow,
};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickAccount {
    pub index: usize,
    pub label: Option<String>,
    pub email: String,
    pub password: String,
}

#[derive(Default)]
pub struct LoginForm {
    pub username: String,
    pub password: String,
    pub error: Option<String>,
    muncul: Option<f64>,
    mode_muncul: Option<f64>,
    quick_mode: bool,
    quick_accounts: Vec<QuickAccount>,
    right_clicks: u8,
    last_right_click: f64,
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

fn parse_registered_accounts<I>(vars: I) -> Vec<QuickAccount>
where
    I: IntoIterator<Item = (String, String)>,
{
    let mut grouped: BTreeMap<usize, (Option<String>, Option<String>, Option<String>)> =
        BTreeMap::new();
    for (key, val) in vars {
        let Some(rest) = key.strip_prefix("PENS_ACCOUNT_") else {
            continue;
        };
        if let Some(idx_str) = rest.strip_suffix("_EMAIL") {
            if let Ok(idx) = idx_str.parse::<usize>() {
                let entry = grouped.entry(idx).or_default();
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    entry.0 = Some(trimmed.to_string());
                }
            }
        } else if let Some(idx_str) = rest.strip_suffix("_PASSWORD") {
            if let Ok(idx) = idx_str.parse::<usize>() {
                let entry = grouped.entry(idx).or_default();
                if !val.trim().is_empty() {
                    entry.1 = Some(val);
                }
            }
        } else if let Some(idx_str) = rest.strip_suffix("_NAME") {
            if let Ok(idx) = idx_str.parse::<usize>() {
                let entry = grouped.entry(idx).or_default();
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    entry.2 = Some(trimmed.to_string());
                }
            }
        }
    }

    grouped
        .into_iter()
        .filter_map(
            |(index, (email, password, label))| match (email, password) {
                (Some(email), Some(password)) => Some(QuickAccount {
                    index,
                    label,
                    email,
                    password,
                }),
                _ => None,
            },
        )
        .collect()
}

fn load_registered_accounts() -> Vec<QuickAccount> {
    let mut vars: BTreeMap<String, String> = std::env::vars().collect();
    let env_path = std::env::var("BACKEND_ENV_FILE")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .or_else(|| {
            ["mis.backend.env", "backend.env", ".env"]
                .into_iter()
                .map(PathBuf::from)
                .find(|p| p.is_file())
        });

    if let Some(path) = env_path {
        if let Ok(iter) = dotenvy::from_path_iter(&path) {
            for item in iter.flatten() {
                vars.insert(item.0, item.1);
            }
        }
    }

    parse_registered_accounts(vars)
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |u: u8, v: u8| (u as f32 + (v as f32 - u as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

fn account_button(ui: &mut egui::Ui, idx: usize, email: &str, enabled: bool) -> egui::Response {
    let w = ui.available_width().max(120.0);
    let h = 44.0;
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (slot_rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), sense);
    let resp = if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    };

    let hovered = enabled && resp.hovered();
    let down = enabled && resp.is_pointer_button_down_on();

    let spring_id = ui.id().with(("acc_spring", idx));
    let (mut scale, mut vel): (f32, f32) = ui.data(|d| d.get_temp(spring_id)).unwrap_or((1.0, 0.0));
    let target_scale = if down {
        0.94
    } else if hovered {
        1.035
    } else {
        1.0
    };
    if resp.clicked() {
        vel += 4.5;
    }

    let dt = ui.input(|i| i.stable_dt).min(1.0 / 30.0);
    vel += ((target_scale - scale) * 380.0 - vel * 16.0) * dt;
    scale += vel * dt;
    if (target_scale - scale).abs() > 0.0005 || vel.abs() > 0.005 {
        ui.ctx().request_repaint();
    } else {
        scale = target_scale;
        vel = 0.0;
    }
    ui.data_mut(|d| d.insert_temp(spring_id, (scale, vel)));

    let hover_t = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("hov"), hovered, 0.14);
    let down_t = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("dn"), down, 0.08);
    let lift_y = -2.0 * hover_t + 3.0 * down_t;

    let draw_rect = egui::Rect::from_center_size(
        slot_rect.center() + Vec2::new(0.0, lift_y),
        slot_rect.size() * scale,
    );
    let radius = CornerRadius::same(10);
    let fill = lerp_color(
        lerp_color(theme::surface_bottom(), theme::surface_hover(), hover_t),
        theme::surface_elevated(),
        down_t,
    );
    let stroke_col = lerp_color(theme::border(), theme::border_strong(), hover_t.max(down_t));
    let text_col = if enabled {
        lerp_color(theme::muted(), theme::text(), 0.75 + 0.25 * hover_t)
    } else {
        theme::dim()
    };

    let painter = ui.painter();
    let shadow = Shadow {
        offset: [0, (2.0 + 4.0 * hover_t - 3.0 * down_t).round() as i8],
        blur: (6.0 + 10.0 * hover_t - 4.0 * down_t).round() as u8,
        spread: 0,
        color: Color32::from_black_alpha((40.0 + 45.0 * hover_t) as u8),
    };
    painter.add(shadow.as_shape(draw_rect, radius));
    painter.rect_filled(draw_rect, radius, fill);
    painter.rect_stroke(
        draw_rect,
        radius,
        Stroke::new(1.0 + 0.5 * hover_t, stroke_col),
        StrokeKind::Inside,
    );
    painter.text(
        draw_rect.center(),
        Align2::CENTER_CENTER,
        email,
        FontId::proportional(14.5 * scale),
        text_col,
    );

    resp
}

pub fn login_screen(ui: &mut egui::Ui, form: &mut LoginForm, busy: bool) -> Option<LoginAction> {
    let mut result = None;
    let now = ui.input(|i| i.time);
    let umur = Some((now - *form.muncul.get_or_insert(now)) as f32).filter(|u| *u < 1.2);
    let mode_umur = form
        .mode_muncul
        .map(|start| (now - start) as f32)
        .filter(|u| *u < 1.2);
    let section_umur = mode_umur.or(umur);
    if umur.is_some() || mode_umur.is_some() {
        ui.ctx().request_repaint();
    }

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

            if form.quick_mode {
                let base_step = if mode_umur.is_some() { 0 } else { 2 };
                ui.push_id("quick_login_mode", |ui| {
                    if form.quick_accounts.is_empty() {
                        pop(ui, base_step, section_umur, |ui| {
                            ui.label(
                                RichText::new("Belum ada akun terdaftar pada file .env.")
                                    .size(12.0)
                                    .color(theme::muted()),
                            );
                        });
                    } else {
                        for (idx, acc) in form.quick_accounts.iter().enumerate() {
                            pop(ui, base_step + idx, section_umur, |ui| {
                                let resp = account_button(ui, acc.index, &acc.email, !busy);
                                if resp.clicked() && !busy {
                                    result = Some(LoginAction::Submit(LoginCredentials {
                                        username: acc.email.clone(),
                                        password: acc.password.clone(),
                                    }));
                                    form.error = None;
                                }
                            });
                        }
                    }
                    let back_step = base_step + form.quick_accounts.len().max(1);
                    pop(ui, back_step, section_umur, |ui| {
                        ui.add_space(4.0);
                        if ui
                            .add_enabled_ui(!busy, |ui| theme::secondary_button(ui, "Login manual"))
                            .inner
                            .clicked()
                        {
                            form.quick_mode = false;
                            form.mode_muncul = Some(now);
                            form.right_clicks = 0;
                            form.error = None;
                        }
                        if busy {
                            ui.ctx()
                                .request_repaint_after(std::time::Duration::from_millis(100));
                        }
                    });
                });
            } else {
                let step = if mode_umur.is_some() { 0 } else { 2 };
                ui.push_id("manual_login_mode", |ui| {
                    pop(ui, step, section_umur, |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut form.username)
                                .hint_text("Email / NetID")
                                .desired_width(f32::INFINITY)
                                .margin(egui::Margin::symmetric(10, 8)),
                        );
                    });
                    pop(ui, step + 1, section_umur, |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut form.password)
                                .password(true)
                                .hint_text("Password")
                                .desired_width(f32::INFINITY)
                                .margin(egui::Margin::symmetric(10, 8)),
                        );
                    });
                    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                    pop(ui, step + 2, section_umur, |ui| {
                        let label = if busy {
                            "Menghubungkan…"
                        } else {
                            "   Masuk   "
                        };
                        let btn_resp = ui
                            .add_enabled_ui(!busy, |ui| theme::primary_button(ui, label))
                            .inner;
                        if btn_resp.secondary_clicked() && !busy {
                            if now - form.last_right_click <= 1.2 {
                                form.right_clicks += 1;
                            } else {
                                form.right_clicks = 1;
                            }
                            form.last_right_click = now;
                            if form.right_clicks >= 2 {
                                form.right_clicks = 0;
                                form.quick_accounts = load_registered_accounts();
                                form.quick_mode = true;
                                form.mode_muncul = Some(now);
                                form.error = None;
                            }
                        } else if btn_resp.clicked() || (enter && !busy) {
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
                });
            }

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_registered_accounts_sorted_and_skips_incomplete() {
        let vars = vec![
            (
                "PENS_ACCOUNT_10_EMAIL".to_string(),
                "ten@pens.ac.id".to_string(),
            ),
            ("PENS_ACCOUNT_10_PASSWORD".to_string(), "pw10".to_string()),
            (
                "PENS_ACCOUNT_2_EMAIL".to_string(),
                "two@pens.ac.id".to_string(),
            ),
            ("PENS_ACCOUNT_2_PASSWORD".to_string(), "pw2".to_string()),
            (
                "PENS_ACCOUNT_1_EMAIL".to_string(),
                "one@pens.ac.id".to_string(),
            ),
            ("PENS_ACCOUNT_1_PASSWORD".to_string(), "pw1".to_string()),
            ("PENS_ACCOUNT_1_NAME".to_string(), "Akun Satu".to_string()),
            (
                "PENS_ACCOUNT_3_EMAIL".to_string(),
                "incomplete@pens.ac.id".to_string(),
            ),
        ];

        let accounts = parse_registered_accounts(vars);
        assert_eq!(accounts.len(), 3);
        assert_eq!(accounts[0].index, 1);
        assert_eq!(accounts[0].label.as_deref(), Some("Akun Satu"));
        assert_eq!(accounts[1].index, 2);
        assert_eq!(accounts[2].index, 10);
    }

    #[test]
    fn quick_mode_renders_without_panicking() {
        let ctx = egui::Context::default();
        let mut form = LoginForm {
            quick_mode: true,
            quick_accounts: vec![
                QuickAccount {
                    index: 1,
                    label: None,
                    email: "satu@pens.ac.id".to_string(),
                    password: "secret".to_string(),
                },
                QuickAccount {
                    index: 2,
                    label: Some("Akun Dua".to_string()),
                    email: "dua@pens.ac.id".to_string(),
                    password: "secret".to_string(),
                },
            ],
            ..Default::default()
        };

        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let _ = login_screen(ui, &mut form, false);
        });
        out.textures_delta.clear();
    }
}
