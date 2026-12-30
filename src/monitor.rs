use crate::app::{render_rekap_table, truncate_chars};
use crate::repository::{LogbookRepository, MockRepository};
use crate::theme;
use eframe::egui::{self, Margin, RichText};
use serde::{Deserialize, Serialize};

const PATH: &str = "data/pengumuman.json";

#[derive(Serialize, Deserialize)]
pub struct Pengumuman {
    pub nama: String,
    pub isi: String,
}

/// Pengumuman disimpan di komputer ini (nanti diganti API agar bisa dibuka bersama).
pub struct Monitor {
    profil: usize,
    nama: String,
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
        Self { profil: 0, nama: String::new(), draf: String::new(), pesan, error: None }
    }

    fn kirim(&mut self) {
        if self.draf.trim().is_empty() {
            return;
        }
        let nama = match self.nama.trim() {
            "" => "Anonim",
            n => n,
        };
        self.pesan.insert(0, Pengumuman { nama: nama.to_string(), isi: self.draf.trim().to_string() });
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
            ui.label(RichText::new(&p.nama).strong());
            ui.label(&p.isi);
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

        let side = egui::Frame::new().fill(theme::sidebar_bg()).inner_margin(Margin::symmetric(14, 14));
        egui::Panel::right("mon_pengumuman").exact_size(290.0).frame(side).show(ui, |ui| {
            ui.label(RichText::new("Pengumuman").size(16.0).strong());
            ui.add(egui::TextEdit::singleline(&mut self.nama).hint_text("Nama kamu").desired_width(f32::INFINITY));
            ui.add(egui::TextEdit::multiline(&mut self.draf).hint_text("Tulis pesan untuk semua")
                .desired_rows(3).char_limit(500).desired_width(f32::INFINITY));
            if theme::primary_button(ui, "Kirim").clicked() {
                self.kirim();
            }
            if let Some(e) = &self.error {
                ui.label(e);
            }
            ui.separator();
            egui::ScrollArea::vertical().id_salt("feed").show(ui, |ui| self.daftar(ui, 100));
        });

        let body = egui::Frame::new().fill(theme::bg()).inner_margin(Margin::symmetric(20, 16));
        egui::CentralPanel::default().frame(body).show(ui, |ui| {
            egui::ScrollArea::vertical().id_salt("mon_body").auto_shrink([false, false]).show(ui, |ui| {
                let repo = repos[self.profil];
                let id = repo.identitas();
                ui.label(RichText::new(format!("{}  |  {}  |  {}", id.nrp, id.tempat_kp, id.pembimbing_pens))
                    .color(theme::muted()));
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
