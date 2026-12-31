use crate::ui::theme;
use crate::ui::widgets::{membal, pegas};
use eframe::egui::{
    self, FontFamily, FontId, Key, Margin, Modifiers,
    text::{CCursor, CCursorRange, LayoutJob, TextFormat},
};

pub fn pasang_font_tebal(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut daftar = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    if let Ok(data) = std::fs::read("C:\\Windows\\Fonts\\segoeuib.ttf") {
        fonts
            .font_data
            .insert("tebal".into(), egui::FontData::from_owned(data).into());
        daftar.insert(0, "tebal".into());
    }
    fonts
        .families
        .insert(FontFamily::Name("tebal".into()), daftar);
    ctx.set_fonts(fonts);
}

pub fn berformat(isi: &str) -> LayoutJob {
    berformat_ukuran(isi, 13.0)
}

fn berformat_ukuran(isi: &str, ukuran: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let (mut tebal, mut miring) = (false, false);
    let mut buf = String::new();
    let mut chars = isi.chars().peekable();
    loop {
        let c = chars.next();
        if c == Some('*') || c.is_none() {
            let keluarga = if tebal {
                FontFamily::Name("tebal".into())
            } else {
                FontFamily::Proportional
            };
            job.append(
                &buf,
                0.0,
                TextFormat {
                    font_id: FontId::new(ukuran, keluarga),
                    color: theme::text(),
                    italics: miring,
                    ..Default::default()
                },
            );
            buf.clear();
            if c.is_none() {
                break;
            }
            if chars.next_if_eq(&'*').is_some() {
                tebal = !tebal;
            } else {
                miring = !miring;
            }
        } else if let Some(c) = c {
            buf.push(c);
        }
    }
    job
}

pub fn kotak_ketik(ui: &mut egui::Ui, draf: &mut String) -> bool {
    let out = ui
        .scope(|ui| {
            let w = &mut ui.visuals_mut().widgets;
            for g in [&mut w.inactive, &mut w.hovered, &mut w.active] {
                g.corner_radius = egui::CornerRadius::same(18);
            }
            egui::TextEdit::multiline(draf)
                .id_salt("kotak_pengumuman")
                .hint_text("Tulis pesan, Enter untuk kirim")
                .font(FontId::proportional(14.5))
                .return_key(egui::KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter))
                .desired_rows(2)
                .char_limit(500)
                .margin(Margin::symmetric(14, 12))
                .desired_width(f32::INFINITY)
                .show(ui)
        })
        .inner;
    if !out.response.has_focus() {
        return false;
    }
    let (b, i, enter) = ui.input(|s| {
        (
            s.modifiers.command && s.key_pressed(Key::B),
            s.modifiers.command && s.key_pressed(Key::I),
            !s.modifiers.shift && s.key_pressed(Key::Enter),
        )
    });
    if let (true, Some(range)) = (b || i, out.cursor_range) {
        let tanda = if b { "**" } else { "*" };
        let [a, z] = range.sorted_cursors();
        let (a, z) = (usize::from(a.index), usize::from(z.index));
        let byte = |s: &str, n: usize| s.char_indices().nth(n).map_or(s.len(), |(p, _)| p);
        let (pa, pz) = (byte(draf, a), byte(draf, z));
        draf.insert_str(pz, tanda);
        draf.insert_str(pa, tanda);
        let posisi = if a == z {
            a + tanda.len()
        } else {
            z + 2 * tanda.len()
        };
        let mut state = out.state;
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(posisi))));
        state.store(ui.ctx(), out.response.id);
    }
    enter
}

pub fn gelembung_readonly(ui: &mut egui::Ui, isi: &str, umur: Option<f32>) {
    let e = kemajuan_masuk(ui, umur);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
        ui.add_space(4.0 + ((1.0 - e) * 90.0).max(0.0));
        egui::Frame::new()
            .fill(theme::surface_hover())
            .corner_radius(egui::CornerRadius {
                nw: 20,
                ne: 20,
                sw: 20,
                se: 6,
            })
            .inner_margin(Margin::symmetric(
                16,
                (6.0 + 6.0 * e).clamp(0.0, 18.0) as i8,
            ))
            .show(ui, |ui| {
                ui.set_max_width((ui.available_width() - 24.0).max(80.0));
                ui.add(
                    egui::Label::new(berformat_ukuran(isi, 15.0))
                        .wrap()
                        .halign(egui::Align::LEFT),
                );
            });
    });
}

pub fn gelembung(
    ui: &mut egui::Ui,
    isi: &str,
    umur: Option<f32>,
    nomor: usize,
    boleh_hapus: bool,
) -> bool {
    let e = kemajuan_masuk(ui, umur);
    let balon = ui
        .with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
            ui.add_space(4.0 + ((1.0 - e) * 90.0).max(0.0));
            egui::Frame::new()
                .fill(theme::surface_hover())
                .corner_radius(egui::CornerRadius {
                    nw: 20,
                    ne: 20,
                    sw: 20,
                    se: 6,
                })
                .inner_margin(Margin::symmetric(
                    16,
                    (6.0 + 6.0 * e).clamp(0.0, 18.0) as i8,
                ))
                .show(ui, |ui| {
                    ui.set_max_width((ui.available_width() - 44.0).max(80.0));
                    ui.add(
                        egui::Label::new(berformat_ukuran(isi, 15.0))
                            .wrap()
                            .halign(egui::Align::LEFT),
                    );
                })
                .response
                .rect
        })
        .inner;
    boleh_hapus && tombol_hapus(ui, balon, nomor)
}

fn kemajuan_masuk(ui: &egui::Ui, umur: Option<f32>) -> f32 {
    let t = umur.map_or(1.0, |u| (u / 0.7).clamp(0.0, 1.0));
    if t < 1.0 {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(16));
    }
    pegas(t)
}

fn tombol_hapus(ui: &mut egui::Ui, balon: egui::Rect, nomor: usize) -> bool {
    let id = ui.id().with(("hapus", nomor));
    let pusat = egui::pos2(balon.left() - 20.0, balon.center().y);
    let area = egui::Rect::from_center_size(pusat, egui::Vec2::splat(30.0));
    let terlihat = ui.rect_contains_pointer(balon.union(area));
    let t = ui.ctx().animate_bool_with_time(id, terlihat, 0.18);
    if t <= 0.0 {
        return false;
    }

    let sense = if terlihat {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let resp = ui
        .interact(area, id, sense)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let sentuh = ui
        .ctx()
        .animate_bool_with_time(id.with("sentuh"), resp.hovered(), 0.12);
    let skala = membal(t) * (1.0 + 0.12 * membal(sentuh));

    let p = ui.painter();
    let latar = if resp.hovered() {
        theme::surface_hover()
    } else {
        theme::surface_top()
    };
    p.circle_filled(pusat, 13.0 * skala, latar);
    p.circle_stroke(
        pusat,
        13.0 * skala,
        egui::Stroke::new(1.0, theme::border_strong()),
    );
    let garis = egui::Stroke::new(
        1.8,
        if resp.hovered() {
            theme::text()
        } else {
            theme::muted()
        },
    );
    let r = 4.0 * skala;
    p.line_segment(
        [pusat + egui::vec2(-r, -r), pusat + egui::vec2(r, r)],
        garis,
    );
    p.line_segment(
        [pusat + egui::vec2(-r, r), pusat + egui::vec2(r, -r)],
        garis,
    );
    resp.on_hover_text("Hapus pengumuman").clicked()
}

pub fn tab_pengumuman(
    ui: &mut egui::Ui,
    tepi: f32,
    tengah_y: f32,
    pantul: f32,
) -> egui::Response {
    let id = egui::Id::new("tab_chat");
    let rect = egui::Rect::from_min_max(
        egui::pos2(tepi - 48.0, tengah_y - 38.0),
        egui::pos2(tepi, tengah_y + 38.0),
    );
    let resp = ui
        .interact(rect, id, egui::Sense::click_and_drag())
        .on_hover_and_drag_cursor(egui::CursorIcon::ResizeHorizontal);
    let aktif = resp.hovered() || resp.dragged();
    let t = ui.ctx().animate_bool_with_time(id, aktif, 0.18);

    let lebar = 36.0 + 10.0 * membal(t) + pantul;
    let badan = egui::Rect::from_min_max(egui::pos2(tepi - lebar, rect.top()), rect.right_bottom());
    let sudut = egui::CornerRadius {
        nw: 24,
        sw: 24,
        ne: 0,
        se: 0,
    };
    let p = ui.painter();
    let bayang = egui::epaint::Shadow {
        offset: [-2, 3],
        blur: (10.0 + 8.0 * t) as u8,
        spread: 0,
        color: egui::Color32::from_black_alpha(30),
    };
    p.add(bayang.as_shape(badan, sudut));
    p.rect_filled(badan, sudut, theme::surface_top());
    p.rect_stroke(
        badan,
        sudut,
        egui::Stroke::new(1.0, theme::border()),
        egui::StrokeKind::Inside,
    );

    let c = egui::pos2(badan.left() + 19.0, badan.center().y - 1.0);
    let warna = theme::muted();
    p.rect_filled(
        egui::Rect::from_center_size(c, egui::vec2(21.0, 16.0)),
        7,
        warna,
    );
    p.add(egui::Shape::convex_polygon(
        vec![
            c + egui::vec2(-6.0, 6.0),
            c + egui::vec2(-1.0, 6.0),
            c + egui::vec2(-8.0, 13.0),
        ],
        warna,
        egui::Stroke::NONE,
    ));
    // Titik bergelombang saat disentuh
    let waktu = ui.input(|i| i.time) as f32;
    for (n, x) in [-5.5, 0.0, 5.5].into_iter().enumerate() {
        let naik = (waktu * 9.0 - n as f32 * 0.9).sin().max(0.0) * 3.0 * t;
        p.circle_filled(c + egui::vec2(x, -naik), 1.7, theme::surface_top());
    }
    if aktif {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(33));
    }
    resp.on_hover_text("Klik atau tarik ke kiri untuk membuka pengumuman")
}
