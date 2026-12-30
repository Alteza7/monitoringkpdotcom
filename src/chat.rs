use crate::theme;
use eframe::egui::{self, FontFamily, FontId, Key, Margin, Modifiers, text::{CCursor, CCursorRange, LayoutJob, TextFormat}};

/// Font tebal dari Windows; jika tidak ada, pakai font biasa.
pub fn pasang_font_tebal(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut daftar = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    if let Ok(data) = std::fs::read("C:\\Windows\\Fonts\\segoeuib.ttf") {
        fonts.font_data.insert("tebal".into(), egui::FontData::from_owned(data).into());
        daftar.insert(0, "tebal".into());
    }
    fonts.families.insert(FontFamily::Name("tebal".into()), daftar);
    ctx.set_fonts(fonts);
}

/// **tebal** dan *miring*.
pub fn berformat(isi: &str) -> LayoutJob {
    let mut job = LayoutJob::default();
    let (mut tebal, mut miring) = (false, false);
    let mut buf = String::new();
    let mut chars = isi.chars().peekable();
    loop {
        let c = chars.next();
        if c == Some('*') || c.is_none() {
            let keluarga = if tebal { FontFamily::Name("tebal".into()) } else { FontFamily::Proportional };
            job.append(&buf, 0.0, TextFormat {
                font_id: FontId::new(13.0, keluarga),
                color: theme::text(),
                italics: miring,
                ..Default::default()
            });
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

/// Kotak ketik. Mengembalikan true jika Enter ditekan.
pub fn kotak_ketik(ui: &mut egui::Ui, draf: &mut String) -> bool {
    let out = egui::TextEdit::multiline(draf)
        .hint_text("Tulis pesan, Enter untuk kirim")
        .return_key(egui::KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter))
        .desired_rows(2)
        .char_limit(500)
        .margin(Margin::symmetric(10, 8))
        .desired_width(f32::INFINITY)
        .show(ui);
    if !out.response.has_focus() {
        return false;
    }
    let (b, i, enter) = ui.input(|s| (
        s.modifiers.command && s.key_pressed(Key::B),
        s.modifiers.command && s.key_pressed(Key::I),
        !s.modifiers.shift && s.key_pressed(Key::Enter),
    ));
    if let (true, Some(range)) = (b || i, out.cursor_range) {
        let tanda = if b { "**" } else { "*" };
        let [a, z] = range.sorted_cursors();
        // egui baru memakai CharIndex, egui lama usize; keduanya bisa dijadikan usize
        let (a, z) = (usize::from(a.index), usize::from(z.index));
        let byte = |s: &str, n: usize| s.char_indices().nth(n).map_or(s.len(), |(p, _)| p);
        let (pa, pz) = (byte(draf, a), byte(draf, z));
        draf.insert_str(pz, tanda);
        draf.insert_str(pa, tanda);
        // Kursor di dalam tanda, atau setelahnya jika ada teks terpilih
        let posisi = if a == z { a + tanda.len() } else { z + 2 * tanda.len() };
        let mut state = out.state;
        state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(posisi))));
        state.store(ui.ctx(), out.response.id);
    }
    enter
}

/// Gelembung chat; `umur` (detik) membuat pesan baru memantul masuk.
pub fn gelembung(ui: &mut egui::Ui, isi: &str, umur: Option<f32>) {
    let t = umur.map_or(1.0, |u| (u / 0.7).clamp(0.0, 1.0));
    let e = if t >= 1.0 { 1.0 } else { 1.0 - (-8.0 * t).exp() * (14.0 * t).cos() };
    if t < 1.0 {
        ui.ctx().request_repaint();
    }
    ui.horizontal(|ui| {
        ui.add_space((24.0 + (1.0 - e) * 90.0).max(0.0));
        egui::Frame::new()
            .fill(theme::surface_hover())
            .corner_radius(egui::CornerRadius { nw: 16, ne: 16, sw: 16, se: 4 })
            .inner_margin(Margin::symmetric(12, (4.0 + 4.0 * e).clamp(0.0, 14.0) as i8))
            .show(ui, |ui| {
                ui.set_max_width((ui.available_width() - 6.0).max(80.0));
                ui.add(egui::Label::new(berformat(isi)).wrap());
            });
    });
}