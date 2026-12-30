use crate::app::{render_rekap_table, truncate_chars};
use crate::repository::{LogbookRepository, MockRepository};
use crate::theme;
use eframe::egui::{self, Margin, RichText};
use serde::{Deserialize, Serialize};

const PATH: &str = "data/pengumuman.json";

#[derive(Serialize, Deserialize)]
pub struct Pengumuman {
    pub isi: String,
}

/// Pengumuman disimpan di komputer ini (nanti diganti API agar bisa dibuka bersama).
pub struct Monitor {
    profil: usize,
    lebar: f32,
    laju: f32,
    target: f32,
    terkirim: Option<f64>,
    draf: String,
    pub pesan: Vec<Pengumuman>,
    error: Option<String>,
}

impl Monitor {
    pub fn load() -> Self {
        let pesan = std::fs::read_to_string(PATH)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Self { profil: 0, lebar: 300.0, laju: 0.0, target: 300.0, terkirim: None, draf: String::new(), pesan, error: None }
    }

    fn kirim(&mut self) {
        if self.draf.trim().is_empty() {
            return;
        }
        self.pesan.insert(0, Pengumuman { isi: self.draf.trim().to_string() });
        self.draf.clear();
        let saved = std::fs::create_dir_all("data").and_then(|_| {
            std::fs::write(PATH, serde_json::to_string_pretty(&self.pesan).unwrap_or_default())
        });
        self.error = saved.err().map(|e| format!("Pesan belum tersimpan: {e}"));
    }

    pub fn daftar(&self, ui: &mut egui::Ui, maks: usize) {
        if self.pesan.is_empty() {
            ui.label(RichText::new("Belum ada pengumuman.").color(theme::muted()));
        }
        for p in self.pesan.iter().take(maks) {
            ui.label(crate::chat::berformat(&p.isi));
            ui.separator();
        }
    }

    /// Mengembalikan true jika tombol Keluar ditekan.
    pub fn show(&mut self, ui: &mut egui::Ui, repos: [&MockRepository; 2]) -> bool {
        let mut keluar = false;
        let bar = egui::Frame::new().fill(theme::sidebar_bg()).inner_margin(Margin::symmetric(20, 10));
        egui::Panel::top("mon_top").frame(bar).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Monitor cepat").size(20.0).strong());
                ui.add_space(16.0);
                for (i, repo) in repos.iter().enumerate() {
                    ui.selectable_value(&mut self.profil, i, repo.identitas().nama.as_str());
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    keluar = theme::secondary_button(ui, "Keluar").clicked();
                    theme::theme_switch(ui);
                });
            });
        });

        // Lebar kolom mengikuti target dengan efek pegas
        let dt = ui.input(|i| i.stable_dt).min(1.0 / 30.0);
        self.laju += ((self.target - self.lebar) * 260.0 - self.laju * 17.0) * dt;
        self.lebar += self.laju * dt;
        if (self.target - self.lebar).abs() > 0.3 || self.laju.abs() > 1.0 {
            ui.ctx().request_repaint();
        }

        let side = egui::Frame::new().fill(theme::sidebar_bg()).inner_margin(Margin::symmetric(14, 14));
        egui::Panel::right("mon_pengumuman").exact_size(self.lebar).resizable(false).frame(side).show(ui, |ui| {
            let tepi = ui.max_rect().expand(14.0);
            ui.label(RichText::new("Pengumuman").size(16.0).strong());
            ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                if crate::chat::kotak_ketik(ui, &mut self.draf) {
                    let ada = !self.draf.trim().is_empty();
                    self.draf = self.draf.trim().to_string();
                    self.kirim();
                    if ada {
                        self.terkirim = Some(ui.input(|i| i.time));
                    }
                }
                if let Some(e) = &self.error {
                    ui.label(e);
                }
                ui.with_layout(egui::Layout::top_down(egui::Align::LEFT), |ui| {
                    egui::ScrollArea::vertical().id_salt("feed").auto_shrink([false, false])
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            let now = ui.input(|i| i.time);
                            for (i, p) in self.pesan.iter().enumerate().rev() {
                                let umur = self.terkirim.filter(|_| i == 0).map(|s| (now - s) as f32);
                                crate::chat::gelembung(ui, &p.isi, umur);
                            }
                        });
                });
            });

            // Pegangan untuk menggeser lebar kolom
            let strip = egui::Rect::from_min_max(tepi.left_top(), egui::pos2(tepi.left() + 10.0, tepi.bottom()));
            let tarik = ui.interact(strip, ui.id().with("tarik"), egui::Sense::drag())
                .on_hover_and_drag_cursor(egui::CursorIcon::ResizeHorizontal);
            if let (true, Some(p)) = (tarik.dragged(), tarik.interact_pointer_pos()) {
                self.target = (ui.ctx().content_rect().right() - p.x).clamp(240.0, 520.0);
            }
            let t = ui.ctx().animate_bool_with_time(tarik.id, tarik.hovered() || tarik.dragged(), 0.15);
            let pil = egui::Rect::from_center_size(strip.center(), egui::vec2(3.0 + 3.0 * t, 36.0 + 30.0 * t));
            ui.ctx().layer_painter(ui.layer_id()).rect_filled(pil, 3, theme::border_strong());
        });

        let body = egui::Frame::new().fill(theme::bg()).inner_margin(Margin::symmetric(20, 16));
        egui::CentralPanel::default().frame(body).show(ui, |ui| {
            egui::ScrollArea::vertical().id_salt("mon_body").auto_shrink([false, false]).show(ui, |ui| {
                let repo = repos[self.profil];
                let id = repo.identitas();
                ui.columns(3, |c| {
                    let angka = [
                        ("Logbook", repo.logbooks().len()),
                        ("Dokumen", repo.documents().len()),
                        ("Catatan", repo.notes().len()),
                    ];
                    for (col, (judul, n)) in c.iter_mut().zip(angka) {
                        theme::window_card(col, judul, None, |ui| {
                            ui.label(RichText::new(n.to_string()).size(30.0).strong());
                        });
                    }
                });

                // Notifikasi logbook terbaru dari kedua mahasiswa
                let mut baru: Vec<_> = repos.iter()
                    .flat_map(|r| r.logbooks().iter().map(move |e| (&r.identitas().nama, e)))
                    .collect();
                baru.sort_by(|a, b| (&b.1.tanggal, b.1.id).cmp(&(&a.1.tanggal, a.1.id)));
                theme::window_card(ui, "Logbook baru diposting", None, |ui| {
                    for (nama, e) in baru.into_iter().take(5) {
                        ui.label(RichText::new(format!("{nama}, {}", e.tanggal)).strong());
                        ui.label(RichText::new(truncate_chars(&e.kegiatan, 90)).color(theme::muted()));
                    }
                });

                egui::CollapsingHeader::new("Semua logbook").default_open(true)
                    .show(ui, |ui| render_rekap_table(ui, repo.logbooks()));
                egui::CollapsingHeader::new("Dokumen").show(ui, |ui| {
                    for d in repo.documents() {
                        ui.label(format!("{}: {} ({})", d.kind.label(), d.file_name, d.tanggal_upload));
                    }
                });
                egui::CollapsingHeader::new("Catatan pembimbing").show(ui, |ui| {
                    for n in repo.notes() {
                        ui.label(RichText::new(format!("{}, {}", n.source.label(), n.tanggal)).strong());
                        ui.label(&n.isi);
                    }
                });
                egui::CollapsingHeader::new("Identitas lengkap").show(ui, |ui| {
                    ui.label(format!("NRP: {}", id.nrp));
                    ui.label(format!("Tempat KP: {}", id.tempat_kp));
                    ui.label(format!("Pembimbing PENS: {}", id.pembimbing_pens));
                    ui.label(format!("Pembimbing perusahaan: {}", id.pembimbing_perusahaan));
                    ui.label(format!("Periode: {} s.d. {}", id.tanggal_mulai, id.tanggal_selesai));
                    ui.label(format!("Tahun ajaran: {} ({})", id.tahun_ajaran, id.semester));
                });
            });
        });
        keluar
    }
}
