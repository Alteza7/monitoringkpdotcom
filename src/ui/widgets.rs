use crate::ui::theme;
use eframe::egui::{self, Margin, Sense, Stroke, Vec2, epaint::Shadow};

pub fn chevron(ui: &mut egui::Ui, kanan: bool, aktif: bool) -> bool {
    let sense = if aktif {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(28.0), sense);
    let t = ui
        .ctx()
        .animate_bool_with_time(resp.id, aktif && resp.hovered(), 0.15);
    let c = rect.center();
    let warna = if aktif {
        theme::text()
    } else {
        theme::border_strong()
    };
    if t > 0.0 {
        ui.painter()
            .circle_filled(c, 14.0 * membal(t), theme::surface_hover());
    }
    let d = if kanan { 1.0 } else { -1.0 };
    let c = c + Vec2::new(2.0 * d * membal(t), 0.0);
    for y in [-5.0, 5.0] {
        ui.painter().line_segment(
            [c + Vec2::new(-2.5 * d, y), c + Vec2::new(2.5 * d, 0.0)],
            Stroke::new(2.0, warna),
        );
    }
    resp.clicked()
}

pub fn week_bubble(ui: &mut egui::Ui, minggu: &mut u32, total: u32) {
    let id = ui.id().with("week_bubble");
    let hover: bool = ui.data(|d| d.get_temp(id)).unwrap_or(false);
    let t = ui.ctx().animate_bool_with_time(id, hover, 0.2);
    let shadow = Shadow {
        offset: [0, (2.0 + 3.0 * t) as i8],
        blur: (8.0 + 8.0 * t) as u8,
        spread: 0,
        color: egui::Color32::from_black_alpha(45),
    };
    if chevron(ui, true, *minggu < total) {
        *minggu += 1;
    }
    let resp = egui::Frame::new()
        .fill(theme::surface_top())
        .stroke(Stroke::new(1.0, theme::border_strong()))
        .corner_radius(99)
        .shadow(shadow)
        .inner_margin(Margin::symmetric(10, 3))
        .show(ui, |ui| {
            let v = ui.visuals_mut();
            v.extreme_bg_color = egui::Color32::TRANSPARENT;
            v.text_edit_bg_color = Some(egui::Color32::TRANSPARENT);
            v.selection.bg_fill = egui::Color32::TRANSPARENT;
            v.selection.stroke = Stroke::new(0.0, theme::text());
            let gaya = &mut v.widgets;
            for g in [&mut gaya.inactive, &mut gaya.hovered, &mut gaya.active] {
                g.weak_bg_fill = egui::Color32::TRANSPARENT;
                g.bg_stroke = Stroke::NONE;
            }
            ui.add(
                egui::DragValue::new(minggu)
                    .range(1..=total)
                    .speed(0.05)
                    .prefix("Minggu "),
            )
            .on_hover_text("Klik, ketik nomor, lalu Enter");
        })
        .response;
    if chevron(ui, false, *minggu > 1) {
        *minggu -= 1;
    }
    let now = ui.rect_contains_pointer(resp.rect);
    ui.data_mut(|d| d.insert_temp(id, now));
}

fn dua_digit(ui: &mut egui::Ui, v: &mut u32, maks: u32) {
    ui.add(
        egui::DragValue::new(v)
            .range(0..=maks)
            .speed(0.1)
            .custom_formatter(|n, _| format!("{:02}", n as u32)),
    );
}

pub fn jam(ui: &mut egui::Ui, nilai: &mut (u32, u32)) {
    ui.spacing_mut().item_spacing.x = 3.0;
    dua_digit(ui, &mut nilai.0, 23);
    ui.label(":");
    dua_digit(ui, &mut nilai.1, 59);
}

const BULAN: [&str; 12] = [
    "Januari",
    "Februari",
    "Maret",
    "April",
    "Mei",
    "Juni",
    "Juli",
    "Agustus",
    "September",
    "Oktober",
    "November",
    "Desember",
];

#[derive(Clone, Copy)]
pub struct Tanggal {
    pub tahun: i32,
    pub bulan: u32,
    pub hari: u32,
}

impl Tanggal {
    pub fn parse(s: &str) -> Self {
        let mut p = s.split('-').filter_map(|x| x.parse::<i32>().ok());
        Self {
            tahun: p.next().unwrap_or(2026),
            bulan: p.next().unwrap_or(12) as u32,
            hari: p.next().unwrap_or(30) as u32,
        }
    }

    pub fn iso(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.tahun, self.bulan, self.hari)
    }

    fn jumlah_hari(&self) -> u32 {
        let y = self.tahun;
        match self.bulan {
            4 | 6 | 9 | 11 => 30,
            2 if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) => 29,
            2 => 28,
            _ => 31,
        }
    }

    fn kolom_awal(&self) -> u32 {
        let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
        let y = if self.bulan < 3 {
            self.tahun - 1
        } else {
            self.tahun
        };
        let minggu0 = (y + y / 4 - y / 100 + y / 400 + t[self.bulan as usize - 1] + 1) % 7;
        ((minggu0 + 6) % 7) as u32
    }

    fn geser_bulan(&mut self, d: i32) {
        let total = self.tahun * 12 + self.bulan as i32 - 1 + d;
        self.tahun = total.div_euclid(12);
        self.bulan = total.rem_euclid(12) as u32 + 1;
        self.hari = self.hari.min(self.jumlah_hari());
    }
}

pub fn kalender(ui: &mut egui::Ui, tgl: &mut Tanggal, buka: &mut bool) {
    let label = format!(
        "{} {} {}",
        tgl.hari,
        BULAN[tgl.bulan as usize - 1],
        tgl.tahun
    );
    if theme::secondary_button(ui, &label).clicked() {
        *buka = !*buka;
    }
    if !*buka {
        return;
    }
    ui.horizontal(|ui| {
        if chevron(ui, false, true) {
            tgl.geser_bulan(-1);
        }
        ui.label(format!("{} {}", BULAN[tgl.bulan as usize - 1], tgl.tahun));
        if chevron(ui, true, true) {
            tgl.geser_bulan(1);
        }
    });
    egui::Grid::new("kalender")
        .spacing([4.0, 4.0])
        .show(ui, |ui| {
            for h in ["Sn", "Sl", "Rb", "Km", "Jm", "Sb", "Mg"] {
                ui.label(h);
            }
            ui.end_row();
            let awal = tgl.kolom_awal();
            for _ in 0..awal {
                ui.label("");
            }
            for h in 1..=tgl.jumlah_hari() {
                if ui
                    .selectable_label(tgl.hari == h, format!("{h:2}"))
                    .clicked()
                {
                    tgl.hari = h;
                    *buka = false;
                }
                if (awal + h) % 7 == 0 {
                    ui.end_row();
                }
            }
        });
}

/// Lama maksimum seluruh pop bergantian, dalam detik.
pub const LAMA_POP: f32 = 1.1;

/// Kurva pegas 0..1: melewati 1 sebentar lalu diam.
pub fn pegas(t: f32) -> f32 {
    if t >= 1.0 {
        1.0
    } else {
        1.0 - (-8.0 * t).exp() * (14.0 * t).cos()
    }
}

/// Menambah pantulan pada animasi hover 0..1.
pub fn membal(t: f32) -> f32 {
    t + (t * std::f32::consts::PI).sin() * 0.5
}

/// Satu langkah pegas menuju target. Mengembalikan true selama masih bergerak.
pub fn pegas_langkah(
    nilai: &mut f32,
    laju: &mut f32,
    target: f32,
    dt: f32,
    (kaku, redam): (f32, f32),
    halus: f32,
) -> bool {
    *laju += ((target - *nilai) * kaku - *laju * redam) * dt;
    *nilai += *laju * dt;
    if (target - *nilai).abs() > halus || laju.abs() > halus * 10.0 {
        true
    } else {
        *nilai = target;
        *laju = 0.0;
        false
    }
}

pub fn pop(ui: &mut egui::Ui, urutan: usize, umur: Option<f32>, isi: impl FnOnce(&mut egui::Ui)) {
    const DURASI: f32 = 0.65;
    const JEDA_PER_ELEMEN: f32 = 0.05;
    let t = umur.map_or(1.0, |u| {
        ((u - urutan.min(8) as f32 * JEDA_PER_ELEMEN) / DURASI).clamp(0.0, 1.0)
    });
    let e = pegas(t);
    let skala = 0.86 + 0.14 * e;

    let id = ui.id().with(("pop", urutan));
    let pusat = ui
        .data(|d| d.get_temp::<egui::Rect>(id))
        .map_or(ui.cursor().min, |r| r.center());
    let geser = pusat.to_vec2() * (1.0 - skala) + egui::vec2(0.0, (1.0 - e) * 28.0);

    let hasil = if t >= 1.0 {
        ui.scope(isi)
    } else {
        ui.with_visual_transform(egui::emath::TSTransform::new(geser, skala), |ui| {
            ui.multiply_opacity((t * 4.0).min(1.0));
            isi(ui);
        })
    };
    ui.data_mut(|d| d.insert_temp(id, hasil.response.rect));
    if t < 1.0 {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(16));
    }
}
