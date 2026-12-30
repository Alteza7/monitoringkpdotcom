use eframe::egui::{
    self, Color32, CornerRadius, Margin, Painter, Pos2, Rect, Response, RichText, Sense, Shape,
    Stroke, StrokeKind, Vec2,
    epaint::{Mesh, Vertex},
};
use std::f32::consts::{FRAC_PI_2, PI};

// Strict monochrome palette: black, white, gray, and gradients only.
pub const BG: Color32 = Color32::from_rgb(0x0a, 0x0a, 0x0a);
pub const SIDEBAR_BG: Color32 = Color32::from_rgb(0x0e, 0x0e, 0x0e);
pub const SURFACE_TOP: Color32 = Color32::from_rgb(0x14, 0x14, 0x14);
pub const SURFACE_BOTTOM: Color32 = Color32::from_rgb(0x1c, 0x1c, 0x1c);
pub const SURFACE_ELEVATED: Color32 = Color32::from_rgb(0x20, 0x20, 0x20);
pub const SURFACE_HOVER: Color32 = Color32::from_rgb(0x26, 0x26, 0x26);
pub const BORDER: Color32 = Color32::from_rgb(0x2a, 0x2a, 0x2a);
pub const BORDER_STRONG: Color32 = Color32::from_rgb(0x40, 0x40, 0x40);
pub const TEXT: Color32 = Color32::from_rgb(0xf5, 0xf5, 0xf5);
pub const MUTED: Color32 = Color32::from_rgb(0x8a, 0x8a, 0x8a);
pub const DIM: Color32 = Color32::from_rgb(0x5c, 0x5c, 0x5c);
pub const DOT_GRID: Color32 = Color32::from_rgb(0x1b, 0x1b, 0x1b);
pub const WINDOW_DOT_1: Color32 = Color32::from_rgb(0x3a, 0x3a, 0x3a);
pub const WINDOW_DOT_2: Color32 = Color32::from_rgb(0x4c, 0x4c, 0x4c);
pub const WINDOW_DOT_3: Color32 = Color32::from_rgb(0x5e, 0x5e, 0x5e);

pub const CARD_RADIUS: u8 = 12;
pub const CONTROL_RADIUS: u8 = 8;

/// Apply the monochrome dark theme globally to the egui context.
pub fn apply_theme(ctx: &egui::Context) {
    let mut style = (*ctx.global_style()).clone();
    let mut visuals = egui::Visuals::dark();

    visuals.dark_mode = true;
    visuals.override_text_color = Some(TEXT);
    visuals.panel_fill = BG;
    visuals.window_fill = SURFACE_TOP;
    visuals.faint_bg_color = Color32::from_rgb(0x18, 0x18, 0x18);
    visuals.extreme_bg_color = BG;
    visuals.window_stroke = Stroke::new(1.0, BORDER);
    visuals.window_corner_radius = CornerRadius::same(CARD_RADIUS);
    visuals.menu_corner_radius = CornerRadius::same(CONTROL_RADIUS);
    visuals.hyperlink_color = TEXT;
    visuals.warn_fg_color = TEXT;
    visuals.error_fg_color = TEXT;

    visuals.selection.bg_fill = Color32::from_rgb(0x34, 0x34, 0x34);
    visuals.selection.stroke = Stroke::new(1.0, TEXT);

    visuals.widgets.noninteractive.bg_fill = SURFACE_TOP;
    visuals.widgets.noninteractive.weak_bg_fill = SURFACE_TOP;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, MUTED);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(CONTROL_RADIUS);

    visuals.widgets.inactive.bg_fill = SURFACE_BOTTOM;
    visuals.widgets.inactive.weak_bg_fill = SURFACE_BOTTOM;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(CONTROL_RADIUS);

    visuals.widgets.hovered.bg_fill = SURFACE_HOVER;
    visuals.widgets.hovered.weak_bg_fill = SURFACE_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, BORDER_STRONG);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(CONTROL_RADIUS);

    visuals.widgets.active.bg_fill = Color32::from_rgb(0x30, 0x30, 0x30);
    visuals.widgets.active.weak_bg_fill = Color32::from_rgb(0x30, 0x30, 0x30);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, MUTED);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.active.corner_radius = CornerRadius::same(CONTROL_RADIUS);

    visuals.widgets.open.bg_fill = SURFACE_ELEVATED;
    visuals.widgets.open.weak_bg_fill = SURFACE_ELEVATED;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, BORDER_STRONG);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.open.corner_radius = CornerRadius::same(CONTROL_RADIUS);

    style.visuals = visuals;
    style.spacing.item_spacing = Vec2::new(10.0, 10.0);
    style.spacing.button_padding = Vec2::new(12.0, 7.0);
    style.spacing.window_margin = Margin::same(14);
    style.spacing.interact_size = Vec2::new(40.0, 28.0);
    // Scrollbar punya ruang sendiri, tidak menimpa konten
    style.spacing.scroll = egui::style::ScrollStyle::solid();
    style.spacing.scroll.bar_width = 6.0;
    style.interaction.selectable_labels = false;

    ctx.set_global_style(style);
}

/// Draw a subtle monochrome dot grid on the background canvas.
pub fn draw_dot_grid(painter: &Painter, rect: Rect) {
    let spacing = 22.0;
    let start_x = rect.left() + (spacing * 0.5);
    let start_y = rect.top() + (spacing * 0.5);

    let mut y = start_y;
    while y < rect.bottom() {
        let mut x = start_x;
        while x < rect.right() {
            painter.circle_filled(Pos2::new(x, y), 1.0, DOT_GRID);
            x += spacing;
        }
        y += spacing;
    }
}

/// Linearly interpolate between two monochrome colors.
fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let lerp = |u: u8, v: u8| (u as f32 + (v as f32 - u as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(lerp(a.r(), b.r()), lerp(a.g(), b.g()), lerp(a.b(), b.b()), lerp(a.a(), b.a()))
}

/// Paint three subtle gray mini-window dots.
pub fn paint_window_dots(ui: &mut egui::Ui) {
    let desired = Vec2::new(34.0, 10.0);
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
    let painter = ui.painter();
    let cy = rect.center().y;
    let r = 3.5;
    let colors = [WINDOW_DOT_1, WINDOW_DOT_2, WINDOW_DOT_3];
    for (idx, color) in colors.into_iter().enumerate() {
        let cx = rect.left() + r + idx as f32 * 12.0;
        painter.circle_filled(Pos2::new(cx, cy), r, color);
    }
}

/// Render a mini-window style card with gradient surface, 12px radius, border, and 3 gray dots.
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
            // Mini-window header row
            ui.horizontal(|ui| {
                paint_window_dots(ui);
                ui.add_space(6.0);
                ui.label(RichText::new(title).size(12.5).color(MUTED).strong());
                if let Some(meta) = right_meta {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(meta).size(11.5).color(DIM));
                    });
                }
            });
            ui.add_space(6.0);
            let sep_rect = ui.available_rect_before_wrap();
            let y = sep_rect.top();
            ui.painter().line_segment(
                [Pos2::new(sep_rect.left(), y), Pos2::new(sep_rect.right(), y)],
                Stroke::new(1.0, Color32::from_rgb(0x22, 0x22, 0x22)),
            );
            ui.add_space(10.0);
            add_contents(ui)
        });

    let card_rect = inner.response.rect;
    let painter = ui.painter().clone();
    // Paint background into the reserved slot behind the content
    let mut bg_shapes = Vec::new();
    let r = (CARD_RADIUS as f32).min(card_rect.width() * 0.5).min(card_rect.height() * 0.5);
    bg_shapes.push(build_gradient_mesh_shape(card_rect, r, SURFACE_TOP, SURFACE_BOTTOM));
    bg_shapes.push(Shape::rect_stroke(
        card_rect,
        CornerRadius::same(CARD_RADIUS),
        Stroke::new(1.0, BORDER),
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
        (Pos2::new(rect.right() - r, rect.bottom() - r), 0.0, FRAC_PI_2),
        (Pos2::new(rect.left() + r, rect.bottom() - r), FRAC_PI_2, PI),
        (Pos2::new(rect.left() + r, rect.top() + r), PI, 3.0 * FRAC_PI_2),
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

/// Compact KPI stat card in mini-window style.
pub fn stat_card(ui: &mut egui::Ui, label: &str, value: &str, subtitle: &str, icon: &str) {
    window_card(ui, label, Some(icon), |ui| {
        ui.label(RichText::new(value).size(30.0).strong().color(TEXT));
        ui.add_space(2.0);
        ui.label(RichText::new(subtitle).size(11.5).color(MUTED));
    });
}

/// Primary button: solid white fill (#f5f5f5) with black text (#0a0a0a).
pub fn primary_button(ui: &mut egui::Ui, label: &str) -> Response {
    let text = RichText::new(label).size(13.0).strong().color(BG);
    let btn = egui::Button::new(text)
        .fill(TEXT)
        .stroke(Stroke::new(1.0, TEXT))
        .corner_radius(CornerRadius::same(CONTROL_RADIUS))
        .min_size(Vec2::new(0.0, 32.0));
    ui.add(btn)
}

/// Secondary button: dark bordered monochrome button.
pub fn secondary_button(ui: &mut egui::Ui, label: &str) -> Response {
    let text = RichText::new(label).size(12.5).color(TEXT);
    let btn = egui::Button::new(text)
        .fill(SURFACE_BOTTOM)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(CONTROL_RADIUS))
        .min_size(Vec2::new(0.0, 30.0));
    ui.add(btn)
}

/// Monochrome status pill differentiated strictly by icon + label.
pub fn status_badge(ui: &mut egui::Ui, icon: &str, label: &str) {
    egui::Frame::new()
        .fill(Color32::from_rgb(0x1f, 0x1f, 0x1f))
        .stroke(Stroke::new(1.0, BORDER_STRONG))
        .corner_radius(CornerRadius::same(99))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(RichText::new(icon).size(11.0).color(TEXT));
                ui.label(RichText::new(label).size(11.0).color(TEXT));
            });
        });
}

/// Subtle horizontal progress bar in strict monochrome grayscale.
pub fn progress_bar(ui: &mut egui::Ui, fraction: f32, height: f32) {
    let frac = fraction.clamp(0.0, 1.0);
    let width = ui.available_width().max(40.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();
    let radius = CornerRadius::same((height * 0.5).round() as u8);
    painter.rect_filled(rect, radius, Color32::from_rgb(0x22, 0x22, 0x22));
    painter.rect_stroke(rect, radius, Stroke::new(1.0, BORDER), StrokeKind::Inside);
    if frac > 0.0 {
        let filled = Rect::from_min_size(rect.min, Vec2::new(rect.width() * frac, rect.height()));
        painter.rect_filled(filled, radius, TEXT);
    }
}
