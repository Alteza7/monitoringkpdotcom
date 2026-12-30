use crate::app::{render_rekap_table, truncate_chars};
use crate::repository::{LogbookRepository, MockRepository};
use crate::theme;
use crate::widgets::pop;
use eframe::egui::{self, Margin, RichText};
use serde::{Deserialize, Serialize};

const PATH: &str = "data/pengumuman.json";
const BATAS_URUNG: f64 = 5.0;

const LEBAR_AWAL: f32 = 360.0;
const LEBAR_MIN: f32 = 300.0;
const LEBAR_MAKS: f32 = 560.0;

#[derive(Serialize, Deserialize)]
pub struct Pengumuman {
    pub isi: String,
}

pub struct Monitor {
    profil: usize,
    lebar: f32,
    laju: f32,
    /// 0 = tertutup
    target: f32,
    lebar_buka: f32,
    seret: Option<f32>,
    seret_dari_tab: bool,
    muncul: Option<f64>,
    terkirim: Option<(usize, f64)>,
    draf: String,
    pub pesan: Vec<Pengumuman>,
    error: Option<String>,
    dihapus: Option<(usize, f64)>,
    sampah: Vec<(usize, Pengumuman)>,
    waktu_hapus: f64,
}

impl Monitor {
    pub fn load() -> Self {
        let pesan = std::fs::read_to_string(PATH)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Self {
            profil: 0,
            lebar: LEBAR_AWAL,
            laju: 0.0,
            target: LEBAR_AWAL,
            lebar_buka: LEBAR_AWAL,
            seret: None,
            seret_dari_tab: false,
            muncul: None,
            terkirim: None,
            draf: String::new(),
            pesan,
            error: None,
            dihapus: None,
            sampah: Vec::new(),
            waktu_hapus: 0.0,
        }
    }

    fn kirim(&mut self) {
        if self.draf.trim().is_empty() {
            return;
        }
        self.pesan.insert(
            0,
            Pengumuman {
                isi: self.draf.trim().to_string(),
            },
        );
        self.draf.clear();
        if let Some((i, _)) = &mut self.dihapus {
            *i += 1;
        }
        for (i, _) in &mut self.sampah {
            *i += 1;
        }
        self.simpan();
    }

    fn simpan(&mut self) {
        let saved = std::fs::create_dir_all("data").and_then(|_| {
            std::fs::write(
                PATH,
                serde_json::to_string_pretty(&self.pesan).unwrap_or_default(),
            )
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

    fn atur_seret(&mut self, ui: &egui::Ui, resp: &egui::Response, dari_tab: bool) {
        let layar = ui.ctx().content_rect();
        let maks = LEBAR_MAKS.min(layar.width() * 0.46).max(LEBAR_MIN);
        let pointer = resp.interact_pointer_pos();

        if resp.drag_started() {
            if let Some(p) = pointer {
                self.seret = Some(self.lebar.max(0.0) - (layar.right() - p.x));
                self.seret_dari_tab = dari_tab;
            }
        }
        if self.seret_dari_tab != dari_tab {
            return;
        }
        let Some(selisih) = self.seret else { return };

        if let (true, Some(p)) = (resp.dragged(), pointer) {
            let mentah = layar.right() - p.x + selisih;
            self.target = if mentah > maks {
                maks + (mentah - maks) * 0.2
            } else {
                mentah.max(0.0)
            };
        }

        if resp.drag_stopped() {
            let laju_x = ui.input(|i| i.pointer.velocity().x);
            let buka = if laju_x > 700.0 {
                false
            } else if laju_x < -700.0 {
                true
            } else if dari_tab {
                self.target > 100.0
            } else {
                self.target > LEBAR_MIN * 0.7
            };
            if buka {
                let tujuan = if dari_tab && self.target < LEBAR_MIN {
                    self.lebar_buka
                } else {
                    self.target
                };
                self.target = tujuan.clamp(LEBAR_MIN, maks);
                self.lebar_buka = self.target;
            } else {
                self.target = 0.0;
            }
            self.seret = None;
        }
    }

    fn gerakkan_pegas(&mut self, ui: &egui::Ui) {
        if self.seret.is_none() && self.target > 0.0 {
            let maks = LEBAR_MAKS
                .min(ui.ctx().content_rect().width() * 0.46)
                .max(LEBAR_MIN);
            self.target = self.lebar_buka.min(maks);
        }
        let dt = ui.input(|i| i.stable_dt).min(1.0 / 30.0);
        self.laju += ((self.target - self.lebar) * 260.0 - self.laju * 17.0) * dt;
        self.lebar += self.laju * dt;
        if (self.target - self.lebar).abs() > 0.3 || self.laju.abs() > 1.0 {
            ui.ctx().request_repaint();
        } else {
            self.lebar = self.target;
            self.laju = 0.0;
        }
    }

    fn bar_urungkan(&mut self, ui: &mut egui::Ui) {
        if self.sampah.is_empty() {
            return;
        }
        let now = ui.input(|i| i.time);
        let umur = now - self.waktu_hapus;
        if umur >= BATAS_URUNG {
            self.sampah.clear();
            return;
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(33));

        let jumlah = self.sampah.len();
        let mut urung = false;
        pop(ui, 0, Some(umur as f32).filter(|u| *u < 0.7), |ui| {
            let kotak = egui::Frame::new()
                .fill(theme::surface_top())
                .stroke(egui::Stroke::new(1.0, theme::border_strong()))
                .corner_radius(16)
                .inner_margin(Margin::symmetric(14, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let teks = if jumlah > 1 {
                            format!("{jumlah} pengumuman dihapus")
                        } else {
                            "Pengumuman dihapus".to_string()
                        };
                        ui.label(RichText::new(teks).size(13.0).color(theme::muted()));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            urung = theme::secondary_button(ui, "Urungkan").clicked();
                        });
                    });
                })
                .response
                .rect;
            // Garis sisa waktu
            let sisa = (1.0 - umur / BATAS_URUNG) as f32;
            let kiri = kotak.left() + 16.0;
            ui.painter().hline(
                kiri..=kiri + (kotak.width() - 32.0) * sisa,
                kotak.bottom() - 2.0,
                egui::Stroke::new(2.0, theme::muted()),
            );
        });
        ui.add_space(8.0);

        if urung {
            if let Some((i, pesan)) = self.sampah.pop() {
                let i = i.min(self.pesan.len());
                self.pesan.insert(i, pesan);
                self.terkirim = Some((i, now));
                self.dihapus = None;
                self.waktu_hapus = now;
                self.simpan();
                ui.ctx().request_repaint();
            }
        }
    }

    fn isi_laci(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Pengumuman").size(22.0).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{} pesan", self.pesan.len()))
                        .size(12.0)
                        .color(theme::muted()),
                );
            });
        });
        ui.add_space(4.0);
        ui.separator();
        ui.add_space(8.0);

        self.bar_urungkan(ui);

        ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
            if crate::chat::kotak_ketik(ui, &mut self.draf) {
                let ada = !self.draf.trim().is_empty();
                self.draf = self.draf.trim().to_string();
                self.kirim();
                if ada {
                    self.terkirim = Some((0, ui.input(|i| i.time)));
                }
            }
            if let Some(e) = &self.error {
                ui.label(e);
            }
            ui.add_space(8.0);
            ui.with_layout(egui::Layout::top_down(egui::Align::LEFT), |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("feed")
                    .auto_shrink([false, false])
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 14.0;
                        ui.add_space(4.0);
                        if self.pesan.is_empty() {
                            ui.label(RichText::new("Belum ada pengumuman.").color(theme::muted()));
                        }
                        let now = ui.input(|i| i.time);
                        let mut diklik = None;
                        for (i, p) in self.pesan.iter().enumerate().rev() {
                            let umur = self
                                .terkirim
                                .filter(|(n, _)| *n == i)
                                .map(|(_, s)| (now - s) as f32);
                            // Pesan yang dihapus meluncur ke kanan sambil memudar
                            let k = self
                                .dihapus
                                .filter(|(n, _)| *n == i)
                                .map_or(0.0, |(_, s)| ((now - s) as f32 / 0.28).min(1.0));
                            let geser = egui::vec2(k * k * 260.0, 0.0);
                            let mut balon = |ui: &mut egui::Ui| {
                                ui.multiply_opacity(1.0 - k);
                                if crate::chat::gelembung(ui, &p.isi, umur, i) {
                                    diklik = Some(i);
                                }
                            };
                            if k > 0.0 {
                                ui.with_visual_transform(
                                    egui::emath::TSTransform::from_translation(geser),
                                    balon,
                                );
                            } else {
                                ui.scope(|ui| balon(ui));
                            }
                        }
                        if let (None, Some(i)) = (self.dihapus, diklik) {
                            self.dihapus = Some((i, now));
                        }
                        if let Some((i, mulai)) = self.dihapus {
                            ui.ctx().request_repaint();
                            if now - mulai >= 0.28 {
                                if i < self.pesan.len() {
                                    let pesan = self.pesan.remove(i);
                                    self.sampah.push((i, pesan));
                                    self.waktu_hapus = now;
                                    self.simpan();
                                }
                                self.dihapus = None;
                                self.terkirim = None;
                            }
                        }
                        ui.add_space(4.0);
                    });
            });
        });
    }

    pub fn show(&mut self, ui: &mut egui::Ui, repos: [&MockRepository; 2]) -> bool {
        let mut keluar = false;
        if self.muncul.is_none() {
            self.muncul = Some(ui.input(|i| i.time));
            self.lebar = 0.0;
            self.laju = 0.0;
            ui.ctx().request_repaint();
        }
        let bar = egui::Frame::new()
            .fill(theme::sidebar_bg())
            .inner_margin(Margin::symmetric(20, 10));
        egui::Panel::top("mon_top").frame(bar).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Monitor cepat").size(20.0).strong());
                ui.add_space(16.0);
                for (i, repo) in repos.iter().enumerate() {
                    if ui
                        .selectable_value(&mut self.profil, i, repo.identitas().nama.as_str())
                        .clicked()
                    {
                        self.muncul = Some(ui.input(|i| i.time));
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    keluar = theme::secondary_button(ui, "Keluar").clicked();
                    theme::theme_switch(ui);
                });
            });
        });

        self.gerakkan_pegas(ui);
        let lebar = self.lebar.max(0.0);

        // Pegangan harus tetap ada selama diseret, walau laci sudah hampir habis
        let pegang_tepi = self.seret.is_some() && !self.seret_dari_tab;
        if lebar >= 1.0 || pegang_tepi {
            let laci = egui::Frame::new().fill(theme::sidebar_bg());
            egui::Panel::right("mon_pengumuman")
                .exact_size(if pegang_tepi { lebar.max(16.0) } else { lebar })
                .resizable(false)
                .show_separator_line(false)
                .frame(laci)
                .show(ui, |ui| {
                    let area = ui.max_rect();
                    ui.painter().vline(
                        area.left() + 0.5,
                        area.y_range(),
                        egui::Stroke::new(1.0, theme::border()),
                    );

                    let isi = egui::Rect::from_min_max(
                        area.left_top() + egui::vec2(24.0, 20.0),
                        egui::pos2(
                            area.left() + lebar.max(LEBAR_MIN) - 20.0,
                            area.bottom() - 20.0,
                        ),
                    );
                    let mut anak =
                        ui.new_child(egui::UiBuilder::new().id_salt("isi_laci").max_rect(isi));
                    anak.set_clip_rect(area.intersect(ui.clip_rect()));
                    self.isi_laci(&mut anak);

                    let strip = egui::Rect::from_min_max(
                        area.left_top(),
                        egui::pos2(area.left() + 16.0, area.bottom()),
                    );
                    let tarik = ui
                        .interact(strip, ui.id().with("tarik"), egui::Sense::drag())
                        .on_hover_and_drag_cursor(egui::CursorIcon::ResizeHorizontal);
                    self.atur_seret(ui, &tarik, false);
                    let t = ui.ctx().animate_bool_with_time(
                        tarik.id,
                        tarik.hovered() || tarik.dragged(),
                        0.15,
                    );
                    let pil = egui::Rect::from_center_size(
                        egui::pos2(area.left() + 8.0, area.center().y),
                        egui::vec2(4.0 + 3.0 * t, 40.0 + 30.0 * t),
                    );
                    ui.painter().rect_filled(pil, 4, theme::border_strong());
                });
        }

        let terbuka = (lebar / LEBAR_AWAL).clamp(0.0, 1.0);
        let tepi = (52.0 - 28.0 * terbuka).round() as i8;
        let body = egui::Frame::new()
            .fill(theme::bg())
            .inner_margin(Margin::symmetric(tepi, 20));
        let pusat = egui::CentralPanel::default()
            .frame(body)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("mon_body")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let tersedia = ui.available_width();
                        let lebar_isi = tersedia.min(1000.0);
                        ui.horizontal_top(|ui| {
                            ui.add_space((tersedia - lebar_isi) * 0.5);
                            ui.vertical(|ui| {
                                ui.set_width(lebar_isi);
                                ui.spacing_mut().item_spacing.y = 14.0;
                                let umur = self
                                    .muncul
                                    .map(|s| (ui.input(|i| i.time) - s) as f32)
                                    .filter(|u| *u < 1.2);
                                if umur.is_some() {
                                    ui.ctx().request_repaint();
                                }
                                let repo = repos[self.profil];
                                let id = repo.identitas();
                                ui.columns(3, |c| {
                                    let angka = [
                                        ("Logbook", repo.logbooks().len()),
                                        ("Dokumen", repo.documents().len()),
                                        ("Catatan", repo.notes().len()),
                                    ];
                                    for (urutan, (col, (judul, n))) in
                                        c.iter_mut().zip(angka).enumerate()
                                    {
                                        pop(col, urutan, umur, |ui| {
                                            theme::window_card(ui, judul, None, |ui| {
                                                ui.label(
                                                    RichText::new(n.to_string())
                                                        .size(30.0)
                                                        .strong(),
                                                );
                                            });
                                        });
                                    }
                                });

                                let mut baru: Vec<_> = repos
                                    .iter()
                                    .flat_map(|r| {
                                        r.logbooks().iter().map(move |e| (&r.identitas().nama, e))
                                    })
                                    .collect();
                                baru.sort_by(|a, b| {
                                    (&b.1.tanggal, b.1.id).cmp(&(&a.1.tanggal, a.1.id))
                                });
                                pop(ui, 3, umur, |ui| {
                                    theme::window_card(ui, "Logbook baru diposting", None, |ui| {
                                        for (nama, e) in baru.into_iter().take(5) {
                                            ui.label(
                                                RichText::new(format!("{nama}, {}", e.tanggal))
                                                    .strong(),
                                            );
                                            ui.label(
                                                RichText::new(truncate_chars(&e.kegiatan, 90))
                                                    .color(theme::muted()),
                                            );
                                        }
                                    });
                                });

                                pop(ui, 4, umur, |ui| {
                                    egui::CollapsingHeader::new("Semua logbook")
                                        .default_open(true)
                                        .show(ui, |ui| render_rekap_table(ui, repo.logbooks()));
                                });
                                pop(ui, 5, umur, |ui| {
                                    egui::CollapsingHeader::new("Dokumen").show(ui, |ui| {
                                        for d in repo.documents() {
                                            ui.label(format!(
                                                "{}: {} ({})",
                                                d.kind.label(),
                                                d.file_name,
                                                d.tanggal_upload
                                            ));
                                        }
                                    });
                                });
                                pop(ui, 6, umur, |ui| {
                                    egui::CollapsingHeader::new("Catatan pembimbing").show(
                                        ui,
                                        |ui| {
                                            for n in repo.notes() {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{}, {}",
                                                        n.source.label(),
                                                        n.tanggal
                                                    ))
                                                    .strong(),
                                                );
                                                ui.label(&n.isi);
                                            }
                                        },
                                    );
                                });
                                pop(ui, 7, umur, |ui| {
                                    egui::CollapsingHeader::new("Identitas lengkap").show(
                                        ui,
                                        |ui| {
                                            ui.label(format!("NRP: {}", id.nrp));
                                            ui.label(format!("Tempat KP: {}", id.tempat_kp));
                                            ui.label(format!(
                                                "Pembimbing PENS: {}",
                                                id.pembimbing_pens
                                            ));
                                            ui.label(format!(
                                                "Pembimbing perusahaan: {}",
                                                id.pembimbing_perusahaan
                                            ));
                                            ui.label(format!(
                                                "Periode: {} s.d. {}",
                                                id.tanggal_mulai, id.tanggal_selesai
                                            ));
                                            ui.label(format!(
                                                "Tahun ajaran: {} ({})",
                                                id.tahun_ajaran, id.semester
                                            ));
                                        },
                                    );
                                });
                            });
                        });
                    });
            })
            .response
            .rect;

        let pegang_tab = self.seret.is_some() && self.seret_dari_tab;
        if pegang_tab || (self.target <= 0.0 && self.seret.is_none()) {
            let kanan = ui.ctx().content_rect().right();
            let pantul = (-self.lebar).max(0.0) * 0.6;
            let tab = crate::chat::tab_pengumuman(ui, kanan - lebar, pusat.center().y, pantul);
            self.atur_seret(ui, &tab, true);
            if tab.clicked() {
                self.target = self.lebar_buka;
            }
        }
        if keluar {
            self.muncul = None;
        }
        keluar
    }
}
