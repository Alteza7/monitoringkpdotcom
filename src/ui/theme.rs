use eframe::egui::{
    self, Color32, CornerRadius, Margin, Painter, Pos2, Rect, Response, RichText, Sense, Shape,
    Stroke, StrokeKind, Vec2,
    epaint::{Mesh, Vertex},
};
use crate::ui::widgets::{membal, pegas_langkah};
use std::f32::consts::{FRAC_PI_2, PI};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

static LIGHT: AtomicBool = AtomicBool::new(false);

pub fn is_light() -> bool {
    LIGHT.load(Ordering::Relaxed)
}

pub fn toggle(ctx: &egui::Context) {
    let start = (ctx.input(|i| i.time), bg());
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("theme_fade"), start));
    LIGHT.store(!is_light(), Ordering::Relaxed);
    apply_theme(ctx);
}

fn pick(dark: u8, light: u8) -> Color32 {
    Color32::from_gray(if is_light() { light } else { dark })
}

pub fn shade(v: u8) -> Color32 {
    pick(v, 255 - v)
}

pub fn bg() -> Color32 {
    pick(0x0a, 0xf2)
}
pub fn sidebar_bg() -> Color32 {
    pick(0x0e, 0xfa)
}
pub fn surface_top() -> Color32 {
    pick(0x14, 0xff)
}
pub fn surface_bottom() -> Color32 {
    pick(0x1c, 0xf6)
}
pub fn surface_elevated() -> Color32 {
    pick(0x20, 0xfc)
}
pub fn surface_hover() -> Color32 {
    pick(0x26, 0xe8)
}
pub fn border() -> Color32 {
    pick(0x2a, 0xda)
}
pub fn border_strong() -> Color32 {
    pick(0x40, 0xb4)
}
pub fn text() -> Color32 {
    pick(0xf5, 0x12)
}
pub fn muted() -> Color32 {
    pick(0x8a, 0x58)
}
pub fn dim() -> Color32 {
    pick(0x5c, 0x80)
}
pub fn dot_grid() -> Color32 {
    pick(0x1b, 0xdc)
}
pub fn window_dot_1() -> Color32 {
    pick(0x3a, 0xc8)
}
pub fn window_dot_2() -> Color32 {
    pick(0x4c, 0xb4)
}
pub fn window_dot_3() -> Color32 {
    pick(0x5e, 0xa0)
}

pub const CARD_RADIUS: u8 = 12;
pub const CONTROL_RADIUS: u8 = 8;

pub fn apply_theme(ctx: &egui::Context) {
    ctx.set_theme(if is_light() {
        egui::Theme::Light
    } else {
        egui::Theme::Dark
    });
    sync_title_bar(ctx, 0);
    let theme = if is_light() {
        egui::Theme::Light
    } else {
        egui::Theme::Dark
    };
    let mut style = (*ctx.style_of(theme)).clone();
    let mut visuals = if is_light() {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };

    visuals.dark_mode = !is_light();
    visuals.override_text_color = Some(text());
    visuals.panel_fill = bg();
    visuals.window_fill = surface_top();
    visuals.faint_bg_color = shade(0x18);
    visuals.extreme_bg_color = bg();
    visuals.window_stroke = Stroke::new(1.0, border());
    visuals.window_corner_radius = CornerRadius::same(CARD_RADIUS);
    visuals.menu_corner_radius = CornerRadius::same(CONTROL_RADIUS);
    visuals.hyperlink_color = text();
    visuals.warn_fg_color = text();
    visuals.error_fg_color = text();

    visuals.selection.bg_fill = shade(0x34);
    visuals.selection.stroke = Stroke::new(1.0, text());

    visuals.widgets.noninteractive.bg_fill = surface_top();
    visuals.widgets.noninteractive.weak_bg_fill = surface_top();
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, border());
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, muted());
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(CONTROL_RADIUS);

    visuals.widgets.inactive.bg_fill = surface_bottom();
    visuals.widgets.inactive.weak_bg_fill = surface_bottom();
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, border());
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, text());
    visuals.widgets.inactive.corner_radius = CornerRadius::same(CONTROL_RADIUS);

    visuals.widgets.hovered.bg_fill = surface_hover();
    visuals.widgets.hovered.weak_bg_fill = surface_hover();
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, border_strong());
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, text());
    visuals.widgets.hovered.corner_radius = CornerRadius::same(CONTROL_RADIUS);

    visuals.widgets.active.bg_fill = shade(0x30);
    visuals.widgets.active.weak_bg_fill = shade(0x30);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, muted());
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, text());
    visuals.widgets.active.corner_radius = CornerRadius::same(CONTROL_RADIUS);

    visuals.widgets.open.bg_fill = surface_elevated();
    visuals.widgets.open.weak_bg_fill = surface_elevated();
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, border_strong());
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, text());
    visuals.widgets.open.corner_radius = CornerRadius::same(CONTROL_RADIUS);

    style.visuals = visuals;
    style.spacing.item_spacing = Vec2::new(10.0, 10.0);
    style.spacing.button_padding = Vec2::new(12.0, 7.0);
    style.spacing.window_margin = Margin::same(14);
    style.spacing.interact_size = Vec2::new(40.0, 28.0);
    style.spacing.scroll = egui::style::ScrollStyle::solid();
    style.spacing.scroll.bar_width = 0.0;
    style.interaction.selectable_labels = false;

    ctx.set_style_of(egui::Theme::Dark, style.clone());
    ctx.set_style_of(egui::Theme::Light, style);
}

pub fn draw_dot_grid(painter: &Painter, rect: Rect) {
    // Satu mesh yang disimpan, hanya dibuat ulang jika ukuran atau tema berubah
    let id = egui::Id::new("dot_grid");
    let warna = dot_grid();
    let lama = painter
        .ctx()
        .data(|d| d.get_temp::<(Rect, Color32, Arc<Mesh>)>(id));
    let mesh = match lama {
        Some((r, w, m)) if r == rect && w == warna => m,
        _ => {
            let spacing = 22.0;
            let mut mesh = Mesh::default();
            let mut y = rect.top() + spacing * 0.5;
            while y < rect.bottom() {
                let mut x = rect.left() + spacing * 0.5;
                while x < rect.right() {
                    let titik = Rect::from_center_size(Pos2::new(x, y), Vec2::splat(1.8));
                    mesh.add_colored_rect(titik, warna);
                    x += spacing;
                }
                y += spacing;
            }
            let mesh = Arc::new(mesh);
            painter
                .ctx()
                .data_mut(|d| d.insert_temp(id, (rect, warna, mesh.clone())));
            mesh
        }
    };
    painter.add(Shape::mesh(mesh));
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let lerp = |u: u8, v: u8| (u as f32 + (v as f32 - u as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        lerp(a.r(), b.r()),
        lerp(a.g(), b.g()),
        lerp(a.b(), b.b()),
        lerp(a.a(), b.a()),
    )
}

pub fn paint_window_dots(ui: &mut egui::Ui) {
    let desired = Vec2::new(34.0, 10.0);
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
    let painter = ui.painter();
    let cy = rect.center().y;
    let r = 3.5;
    let colors = [window_dot_1(), window_dot_2(), window_dot_3()];
    for (idx, color) in colors.into_iter().enumerate() {
        let cx = rect.left() + r + idx as f32 * 12.0;
        painter.circle_filled(Pos2::new(cx, cy), r, color);
    }
}

pub fn window_card<R>(
    ui: &mut egui::Ui,
    title: &str,
    right_meta: Option<&str>,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let bg_idx = ui.painter().add(Shape::Noop);
    let inner = egui::Frame::new()
        .inner_margin(Margin::symmetric(16, 14))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                paint_window_dots(ui);
                ui.add_space(6.0);
                ui.label(RichText::new(title).size(12.5).color(muted()).strong());
                if let Some(meta) = right_meta {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(meta).size(11.5).color(dim()));
                    });
                }
            });
            ui.add_space(6.0);
            let sep_rect = ui.available_rect_before_wrap();
            let y = sep_rect.top();
            ui.painter().line_segment(
                [
                    Pos2::new(sep_rect.left(), y),
                    Pos2::new(sep_rect.right(), y),
                ],
                Stroke::new(1.0, shade(0x22)),
            );
            ui.add_space(10.0);
            add_contents(ui)
        });

    let card_rect = inner.response.rect;
    let painter = ui.painter().clone();
    let mut bg_shapes = Vec::new();
    let r = (CARD_RADIUS as f32)
        .min(card_rect.width() * 0.5)
        .min(card_rect.height() * 0.5);
    bg_shapes.push(build_gradient_mesh_shape(
        card_rect,
        r,
        surface_top(),
        surface_bottom(),
    ));
    bg_shapes.push(Shape::rect_stroke(
        card_rect,
        CornerRadius::same(CARD_RADIUS),
        Stroke::new(1.0, border()),
        StrokeKind::Inside,
    ));
    painter.set(bg_idx, Shape::Vec(bg_shapes));

    inner.inner
}

fn build_gradient_mesh_shape(rect: Rect, r: f32, top: Color32, bottom: Color32) -> Shape {
    let segments = 8usize;
    let mut points = Vec::with_capacity((segments + 1) * 4);
    let corners = [
        (Pos2::new(rect.right() - r, rect.top() + r), -FRAC_PI_2, 0.0),
        (
            Pos2::new(rect.right() - r, rect.bottom() - r),
            0.0,
            FRAC_PI_2,
        ),
        (Pos2::new(rect.left() + r, rect.bottom() - r), FRAC_PI_2, PI),
        (
            Pos2::new(rect.left() + r, rect.top() + r),
            PI,
            3.0 * FRAC_PI_2,
        ),
    ];
    for (center, start_a, end_a) in corners {
        for i in 0..=segments {
            let frac = i as f32 / segments as f32;
            let angle = start_a + (end_a - start_a) * frac;
            points.push(Pos2::new(
                center.x + r * angle.cos(),
                center.y + r * angle.sin(),
            ));
        }
    }

    let h = rect.height().max(1.0);
    let mut mesh = Mesh::default();
    let center = rect.center();
    let center_t = ((center.y - rect.top()) / h).clamp(0.0, 1.0);
    mesh.vertices.push(Vertex {
        pos: center,
        uv: egui::epaint::WHITE_UV,
        color: lerp_color(top, bottom, center_t),
    });
    for &pt in &points {
        let t = ((pt.y - rect.top()) / h).clamp(0.0, 1.0);
        mesh.vertices.push(Vertex {
            pos: pt,
            uv: egui::epaint::WHITE_UV,
            color: lerp_color(top, bottom, t),
        });
    }
    let n = points.len() as u32;
    for i in 0..n {
        let next = (i + 1) % n;
        mesh.add_triangle(0, 1 + i, 1 + next);
    }
    Shape::mesh(mesh)
}

pub fn stat_card(ui: &mut egui::Ui, label: &str, value: &str, subtitle: &str, icon: &str) {
    window_card(ui, label, Some(icon), |ui| {
        ui.label(RichText::new(value).size(30.0).strong().color(text()));
        ui.add_space(2.0);
        ui.label(RichText::new(subtitle).size(11.5).color(muted()));
    });
}

/// Tombol yang membesar membal saat disentuh dan mengempis saat ditekan.
fn tombol(
    ui: &mut egui::Ui,
    label: &str,
    ukuran: f32,
    (huruf, isi, garis): (Color32, Color32, Color32),
    sudut: u8,
    min: Vec2,
) -> Response {
    let tepi = ui.spacing().button_padding;
    let teks = ui.painter().layout_no_wrap(
        label.to_owned(),
        egui::FontId::proportional(ukuran),
        huruf,
    );
    let (rect, resp) = ui.allocate_exact_size((teks.size() + tepi * 2.0).max(min), Sense::click());
    let aktif = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, aktif, label));

    let naik = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("naik"), aktif && resp.hovered(), 0.2);
    let tekan = ui.ctx().animate_bool_with_time(
        resp.id.with("tekan"),
        aktif && resp.is_pointer_button_down_on(),
        0.08,
    );
    let skala = 1.0 + 0.05 * membal(naik) - 0.08 * tekan;
    let badan = Rect::from_center_size(
        rect.center() - Vec2::new(0.0, 1.5 * membal(naik)),
        rect.size() * skala,
    );
    let garis = if resp.has_focus() {
        text()
    } else if naik > 0.0 {
        border_strong()
    } else {
        garis
    };
    let painter = ui.painter();
    painter.rect_filled(badan, sudut, isi);
    painter.rect_stroke(badan, sudut, Stroke::new(1.0, garis), StrokeKind::Inside);
    painter.galley(badan.center() - teks.size() * 0.5, teks, huruf);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn primary_button(ui: &mut egui::Ui, label: &str) -> Response {
    let warna = (bg(), text(), text());
    tombol(ui, label, 13.0, warna, CONTROL_RADIUS, Vec2::new(0.0, 32.0))
}

pub fn secondary_button(ui: &mut egui::Ui, label: &str) -> Response {
    let warna = (text(), surface_bottom(), border());
    tombol(ui, label, 12.5, warna, CONTROL_RADIUS, Vec2::new(0.0, 30.0))
}

/// Tombol pil untuk tab halaman dan pilihan mahasiswa.
pub fn pill_button(ui: &mut egui::Ui, label: &str, terpilih: bool) -> Response {
    let warna = if terpilih {
        (bg(), text(), text())
    } else {
        (text(), Color32::TRANSPARENT, Color32::TRANSPARENT)
    };
    tombol(ui, label, 13.5, warna, 99, Vec2::new(78.0, 34.0))
}

pub fn status_badge(ui: &mut egui::Ui, icon: &str, label: &str) {
    egui::Frame::new()
        .fill(shade(0x1f))
        .stroke(Stroke::new(1.0, border_strong()))
        .corner_radius(CornerRadius::same(99))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(RichText::new(icon).size(11.0).color(text()));
                ui.label(RichText::new(label).size(11.0).color(text()));
            });
        });
}

pub fn progress_bar(ui: &mut egui::Ui, fraction: f32, height: f32) {
    let frac = fraction.clamp(0.0, 1.0);
    let width = ui.available_width().max(40.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();
    let radius = CornerRadius::same((height * 0.5).round() as u8);
    painter.rect_filled(rect, radius, shade(0x22));
    painter.rect_stroke(rect, radius, Stroke::new(1.0, border()), StrokeKind::Inside);
    if frac > 0.0 {
        let filled = Rect::from_min_size(rect.min, Vec2::new(rect.width() * frac, rect.height()));
        painter.rect_filled(filled, radius, text());
    }
}

pub fn theme_switch(ui: &mut egui::Ui) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(60.0, 30.0), Sense::click());
    let hint = if is_light() {
        "Ganti ke mode gelap"
    } else {
        "Ganti ke mode terang"
    };
    let resp = resp
        .on_hover_text(hint)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.clicked() {
        toggle(ui.ctx());
    }
    let t = ui.ctx().animate_bool_with_time(resp.id, !is_light(), 0.2);
    let painter = ui.painter();
    painter.rect_filled(rect, 15, surface_hover());
    painter.rect_stroke(
        rect,
        15,
        Stroke::new(1.0, border_strong()),
        StrokeKind::Inside,
    );

    let left = Pos2::new(rect.left() + 15.0, rect.center().y);
    let right = Pos2::new(rect.right() - 15.0, rect.center().y);
    // Ancang-ancang lalu melewati sedikit, ke dua arah
    let lentur = t - 0.12 * (t * 2.0 * PI).sin();
    let knob = Pos2::new(left.x + (right.x - left.x) * lentur, left.y);
    painter.circle_filled(knob, 12.0, text());

    let sun = if is_light() { bg() } else { muted() };
    painter.circle_filled(left, 3.5, sun);
    for i in 0..8 {
        let angle = i as f32 * PI / 4.0;
        let dir = Vec2::new(angle.cos(), angle.sin());
        painter.line_segment([left + dir * 5.5, left + dir * 8.0], Stroke::new(1.4, sun));
    }
    let (moon, behind) = if is_light() {
        (muted(), surface_hover())
    } else {
        (bg(), text())
    };
    painter.circle_filled(right, 6.5, moon);
    painter.circle_filled(right + Vec2::new(3.5, -2.5), 5.5, behind);
}

pub fn paint_fade(ctx: &egui::Context) {
    const DURATION: f32 = 0.45;
    let id = egui::Id::new("theme_fade");
    let Some((start, old)) = ctx.data(|d| d.get_temp::<(f64, Color32)>(id)) else {
        return;
    };
    let t = ((ctx.input(|i| i.time) - start) as f32 / DURATION).clamp(0.0, 1.0);
    if t >= 1.0 {
        ctx.data_mut(|d| d.remove::<(f64, Color32)>(id));
        return;
    }
    let eased = t * t * (3.0 - 2.0 * t);
    ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, id))
        .rect_filled(ctx.content_rect(), 0, old.gamma_multiply(1.0 - eased));
    ctx.request_repaint_after(std::time::Duration::from_millis(16));
}

/// Windows kadang baru menggambar ulang title bar jika temanya benar-benar berubah,
/// jadi pada frame ke-3 dikirim tema kebalikannya dulu.
pub fn sync_title_bar(ctx: &egui::Context, frame: u8) {
    let terang = is_light() != (frame == 3);
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(if terang {
        egui::SystemTheme::Light
    } else {
        egui::SystemTheme::Dark
    }));
    ctx.request_repaint();
}

const ZOOM_FILE: &str = "data/zoom.txt";
const ZOOM_AWAL: f32 = 1.25;
const ZOOM_MIN: f32 = 0.8;
const ZOOM_MAKS: f32 = 2.2;

/// Ukuran seluruh GUI: Ctrl+scroll, Ctrl +/-, dan Ctrl+0 untuk kembali ke awal.
pub struct Zoom {
    target: f32,
    nilai: f32,
    laju: f32,
    tersimpan: f32,
    diubah: f64,
}

impl Zoom {
    pub fn load() -> Self {
        let target = std::fs::read_to_string(ZOOM_FILE)
            .ok()
            .and_then(|s| s.trim().parse::<f32>().ok())
            .filter(|z| z.is_finite())
            .map_or(ZOOM_AWAL, |z| z.clamp(ZOOM_MIN, ZOOM_MAKS));
        Self {
            target,
            nilai: 0.0,
            laju: 0.0,
            tersimpan: target,
            diubah: -10.0,
        }
    }

    pub fn atur(&mut self, ctx: &egui::Context) {
        let (now, dt, roda, besar, kecil, awal) = ctx.input(|i| {
            let ctrl = i.modifiers.command;
            (
                i.time,
                i.stable_dt.min(1.0 / 30.0),
                i.zoom_delta(),
                ctrl && (i.key_pressed(egui::Key::Plus) || i.key_pressed(egui::Key::Equals)),
                ctrl && i.key_pressed(egui::Key::Minus),
                ctrl && i.key_pressed(egui::Key::Num0),
            )
        });

        let jendela = ctx.content_rect().size() * ctx.zoom_factor();
        let maks = (jendela.x / 800.0)
            .min(jendela.y / 480.0)
            .clamp(1.0, ZOOM_MAKS);

        let mut faktor = roda;
        if besar {
            faktor *= 1.1;
        }
        if kecil {
            faktor /= 1.1;
        }
        if faktor != 1.0 {
            self.target = (self.target.min(maks) * faktor).clamp(ZOOM_MIN, maks);
            self.diubah = now;
        }
        if awal {
            self.target = ZOOM_AWAL;
            self.diubah = now;
        }

        let tujuan = self.target.min(maks);
        if self.nilai == 0.0 {
            self.nilai = tujuan;
        }
        if pegas_langkah(&mut self.nilai, &mut self.laju, tujuan, dt, (240.0, 22.0), 0.002) {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
        let pakai = if self.nilai == tujuan {
            tujuan
        } else {
            (self.nilai * 50.0).round() / 50.0
        };
        if (ctx.zoom_factor() - pakai).abs() > 0.0005 {
            ctx.set_zoom_factor(pakai);
        }

        let umur = (now - self.diubah) as f32;
        if umur < 1.2 {
            self.label(ctx, maks, ((1.2 - umur) / 0.3).min(1.0));
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
        } else if self.target != self.tersimpan {
            let _ = std::fs::create_dir_all("data")
                .and_then(|_| std::fs::write(ZOOM_FILE, self.target.to_string()));
            self.tersimpan = self.target;
        }
    }

    /// Gelembung persentase di bawah layar.
    fn label(&self, ctx: &egui::Context, maks: f32, terang: f32) {
        let mentok = if self.target >= maks - 0.001 {
            " (maks)"
        } else {
            ""
        };
        let teks = format!("{:.0}%{mentok}", self.nilai * 100.0);
        let layar = ctx.content_rect();
        let mut p = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::new("zoom_label"),
        ));
        p.set_opacity(terang);
        let huruf = egui::FontId::proportional(14.0);
        let isi = p.layout_no_wrap(teks, huruf, text());
        let kotak = Rect::from_center_size(
            Pos2::new(layar.center().x, layar.bottom() - 42.0),
            isi.size() + Vec2::new(32.0, 16.0),
        );
        p.rect_filled(kotak, 99, surface_top());
        p.rect_stroke(
            kotak,
            99,
            Stroke::new(1.0, border_strong()),
            StrokeKind::Inside,
        );
        p.galley(kotak.center() - isi.size() * 0.5, isi, text());
    }
}
