use super::tables::{
    render_portal_logbook_table, render_ringkasan, truncate_chars,
};
use super::{App, MAX_WEEK, NavSection, PortalTableAction, tanggal_indo, today};
use crate::ui::{theme, widgets, widgets::pop};
use eframe::egui::{self, Color32, Margin, RichText, Stroke, Vec2};
use monitoringkpdotcom::portal;

impl App {
    pub(super) fn render_pens_submit_card(&mut self, ui: &mut egui::Ui) {
        let busy = self.pens_submit_rx.is_some() || self.pens_connect_rx.is_some();
        let picker_busy = self.file_picker_rx.is_some();
        let form_ready = self
            .pens_form_ctx
            .as_ref()
            .is_some_and(|c| !c.kp_daftar.is_empty() && !c.mahasiswa.is_empty());
        let courses = self
            .pens_form_ctx
            .as_ref()
            .map(|c| c.courses.clone())
            .unwrap_or_default();
        let current_week = self.pens_week;

        theme::window_card(
            ui,
            &format!("Isi logbook — Minggu {current_week}"),
            Some("online.mis.pens.ac.id"),
            |ui| {
                if !form_ready {
                    ui.label(
                        RichText::new("Data form portal (kp_daftar / daftar mata kuliah) belum termuat. Klik \"Muat ulang\" terlebih dahulu.")
                            .size(12.0)
                            .color(theme::muted()),
                    );
                    return;
                }

                ui.label(
                    RichText::new(format!(
                        "{} mata kuliah termuat dari akun PENS Anda. Hindari kata SELECT, INSERT, UPDATE, atau DELETE pada isi kegiatan.",
                        courses.len()
                    ))
                    .size(12.0)
                    .color(theme::muted()),
                );
                ui.add_space(6.0);

                ui.add_enabled_ui(!busy, |ui| {
                    if let Some((entry, matkul_id, warnings)) = self.pens_form.show_with_portal_courses(
                        ui,
                        current_week,
                        &courses,
                        "Kirim ke MIS PENS",
                        "pens_portal_form",
                    ) {
                        if !warnings.is_empty() {
                            self.pens_message = Some(warnings.join(" "));
                        }
                        self.pens_pending_submit = Some(portal::PortalLogbookSubmission {
                            minggu: current_week,
                            tanggal: entry.tanggal,
                            jam_mulai: entry.jam_mulai,
                            jam_selesai: entry.jam_selesai,
                            kegiatan: entry.kegiatan,
                            sesuai_kuliah: entry.sesuai_matkul,
                            matakuliah_id: matkul_id,
                            setuju: entry.pernyataan_kebenaran,
                        });
                    }
                });

                if let Some(pending) = self.pens_pending_submit.clone() {
                    ui.add_space(6.0);
                    egui::Frame::new()
                        .fill(theme::surface_top())
                        .stroke(Stroke::new(1.0, theme::border()))
                        .corner_radius(egui::CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(12, 10))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("Konfirmasi kirim ke MIS PENS:")
                                    .size(12.5)
                                    .strong()
                                    .color(theme::text()),
                            );
                            let matkul_text = if pending.sesuai_kuliah {
                                courses
                                    .iter()
                                    .find(|c| c.id == pending.matakuliah_id)
                                    .map(|c| c.label.as_str())
                                    .unwrap_or(&pending.matakuliah_id)
                            } else {
                                "Tidak"
                            };
                            ui.label(
                                RichText::new(format!(
                                    "Minggu {} • {} • {}–{} • Sesuai matkul: {}",
                                    pending.minggu,
                                    pending.tanggal,
                                    pending.jam_mulai,
                                    pending.jam_selesai,
                                    matkul_text
                                ))
                                .size(12.0)
                                .color(theme::muted()),
                            );
                            ui.label(
                                RichText::new(truncate_chars(&pending.kegiatan, 120))
                                    .size(12.0)
                                    .color(theme::text()),
                            );
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                if theme::primary_button(ui, "Ya, kirim sekarang").clicked() {
                                    self.pens_pending_submit = None;
                                    self.start_pens_submit(pending);
                                }
                                if theme::secondary_button(ui, "Batal").clicked() {
                                    self.pens_pending_submit = None;
                                }
                            });
                        });
                }

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Unggah File Dokumentasi")
                        .size(13.0)
                        .strong()
                        .color(theme::text()),
                );
                ui.label(
                    RichText::new("Catatan: Sebelum unggah file pastikan anda mengisi logbook hari ini.")
                        .size(11.5)
                        .color(theme::muted()),
                );
                ui.add_space(6.0);

                let tanggal_upload = self.pens_form.tanggal_iso();
                ui.label(
                    RichText::new(format!(
                        "Berkas diunggah untuk tanggal {tanggal_upload} (ikuti tanggal di form)."
                    ))
                    .size(11.5)
                    .color(theme::muted()),
                );
                let mut trigger_pick = None;
                let mut trigger_upload = None;

                ui.add_enabled_ui(!busy, |ui| {
                    ui.label(
                        RichText::new("File Progres Laporan (PDF, maks. 1 MB)")
                            .size(12.0)
                            .color(theme::text()),
                    );
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.pens_upload_pdf_path)
                                .hint_text("Path file .pdf")
                                .desired_width(360.0),
                        );
                        if ui
                            .add_enabled_ui(!picker_busy, |ui| theme::secondary_button(ui, "Pilih PDF…"))
                            .inner
                            .clicked()
                        {
                            trigger_pick = Some(portal::PortalUploadKind::ProgresPdf);
                        }
                        let can_upload = !self.pens_upload_pdf_path.trim().is_empty();
                        if ui
                            .add_enabled_ui(can_upload, |ui| theme::secondary_button(ui, "Unggah PDF"))
                            .inner
                            .clicked()
                        {
                            trigger_upload = Some((
                                portal::PortalUploadKind::ProgresPdf,
                                self.pens_upload_pdf_path.clone(),
                            ));
                        }
                    });

                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Foto Kegiatan (JPG/JPEG, maks. 500 KB)")
                            .size(12.0)
                            .color(theme::text()),
                    );
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.pens_upload_foto_path)
                                .hint_text("Path file .jpg / .jpeg")
                                .desired_width(360.0),
                        );
                        if ui
                            .add_enabled_ui(!picker_busy, |ui| theme::secondary_button(ui, "Pilih Foto…"))
                            .inner
                            .clicked()
                        {
                            trigger_pick = Some(portal::PortalUploadKind::FotoJpg);
                        }
                        let can_upload = !self.pens_upload_foto_path.trim().is_empty();
                        if ui
                            .add_enabled_ui(can_upload, |ui| theme::secondary_button(ui, "Unggah Foto"))
                            .inner
                            .clicked()
                        {
                            trigger_upload = Some((
                                portal::PortalUploadKind::FotoJpg,
                                self.pens_upload_foto_path.clone(),
                            ));
                        }
                    });
                });

                if let Some(kind) = trigger_pick {
                    self.spawn_file_picker(kind);
                }
                if let Some((kind, path)) = trigger_upload {
                    self.start_pens_upload(kind, current_week, tanggal_upload, path);
                }
            },
        );
        ui.add_space(12.0);
    }

    pub(super) fn render_status(&mut self, ui: &mut egui::Ui) {
        let busy = self.sibuk();
        let mut muat = false;
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(!busy, |ui| {
                muat = theme::secondary_button(ui, "Muat ulang").clicked();
            });
            if let Some(message) = &self.pens_message {
                ui.label(RichText::new(message).size(12.0).color(theme::muted()));
            }
        });
        if muat {
            self.reload_week(self.pens_week);
        }
        ui.add_space(12.0);
    }

    pub(super) fn render_tabs(&mut self, ui: &mut egui::Ui) {
        let keys = [egui::Key::Num1, egui::Key::Num2, egui::Key::Num3];
        let frame = egui::Frame::new()
            .fill(theme::sidebar_bg())
            .inner_margin(Margin::symmetric(16, 10));
        let mut keluar = false;
        egui::Panel::top("kp_tabs").frame(frame).show(ui, |ui| {
            ui.horizontal(|ui| {
                for (section, key) in NavSection::ALL.into_iter().zip(keys) {
                    if ui.input(|i| i.modifiers.command && i.key_pressed(key)) {
                        self.active_section = section;
                    }
                    let selected = self.active_section == section;
                    let color = if selected { theme::bg() } else { theme::text() };
                    let btn =
                        egui::Button::new(RichText::new(section.label()).size(13.5).color(color))
                            .fill(if selected {
                                theme::text()
                            } else {
                                Color32::TRANSPARENT
                            })
                            .corner_radius(egui::CornerRadius::same(99))
                            .min_size(Vec2::new(78.0, 34.0));
                    if ui.add(btn).clicked() {
                        self.active_section = section;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    keluar = theme::secondary_button(ui, "Keluar")
                        .on_hover_text(self.session.display_name.as_str())
                        .clicked();
                    ui.add_space(8.0);
                    theme::theme_switch(ui);
                    ui.add_space(12.0);
                    let busy = self.sibuk();
                    if busy {
                        ui.disable();
                    }
                    let sebelum = self.minggu_pilih;
                    widgets::week_bubble(ui, &mut self.minggu_pilih, MAX_WEEK);
                    if self.minggu_pilih != sebelum {
                        self.minggu_diubah = ui.input(|i| i.time);
                    }
                    if busy {
                        ui.spinner();
                    }
                });
            });
        });
        if keluar {
            self.logout();
            return;
        }
        // Debounce week changes so portal isn't hammered while dragging/typing.
        if self.minggu_pilih != self.pens_week && !self.sibuk() {
            let masih_diubah = ui.input(|i| i.pointer.any_down() || i.time - self.minggu_diubah < 0.5)
                || ui.memory(|m| m.focused().is_some());
            if masih_diubah {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100));
            } else {
                self.reload_week(self.minggu_pilih);
            }
        }
    }

    pub(super) fn render_notice(&mut self, ui: &mut egui::Ui) {
        if let Some(msg) = self.notice.clone() {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(msg).size(12.0).color(theme::muted()));
                if ui.small_button("Tutup").clicked() {
                    self.notice = None;
                }
            });
            ui.add_space(8.0);
        }
    }

    pub(super) fn render_beranda(&mut self, ui: &mut egui::Ui) {
        self.monitor.ensure_loaded();
        let nama = self.session.display_name.clone();
        ui.label(RichText::new(format!("Halo, {nama}")).size(22.0).strong());
        ui.label(
            RichText::new(format!("Hari ini {}", today()))
                .size(12.0)
                .color(theme::muted()),
        );
        ui.add_space(8.0);
        self.render_status(ui);
        render_ringkasan(ui, self.pens_entries.as_deref(), self.pens_week);
        ui.add_space(12.0);
        self.render_pens_submit_card(ui);
        pop(ui, 1, self.umur, |ui| {
            theme::window_card(ui, "Pengumuman", None, |ui| self.monitor.daftar(ui, 3));
        });
    }

    pub(super) fn render_logbook(&mut self, ui: &mut egui::Ui) {
        self.render_status(ui);
        let query = self.logbook_search.trim().to_lowercase();
        let entries = self.pens_entries.as_ref().map(|entries| {
            entries
                .iter()
                .filter(|entry| {
                    query.is_empty()
                        || [&entry.tanggal, &entry.kegiatan, &entry.mata_kuliah]
                            .iter()
                            .any(|v| v.as_deref().unwrap_or("").to_lowercase().contains(&query))
                })
                .cloned()
                .collect::<Vec<_>>()
        });
        let mut action = None;
        theme::window_card(ui, "Daftar Logbook Harian", None, |ui| {
            ui.horizontal(|ui| {
                ui.label("Cari:");
                ui.add(
                    egui::TextEdit::singleline(&mut self.logbook_search)
                        .hint_text("Kegiatan, mata kuliah, atau tanggal")
                        .desired_width(320.0),
                );
            });
            ui.add_space(6.0);
            match &entries {
                Some(entries) => {
                    action = render_portal_logbook_table(
                        ui,
                        entries,
                        self.progres_loading_url.as_deref(),
                        self.pens_submit_rx.is_some(),
                    );
                }
                None => {
                    ui.label(
                        RichText::new("Data minggu ini belum dimuat.").color(theme::muted()),
                    );
                }
            }
        });
         if let Some(form_ctx) = &self.pens_form_ctx {
            render_catatan(ui, &form_ctx.catatan);
        }
        match action {
            Some(PortalTableAction::OpenFoto { url, title }) => {
                self.start_portal_foto_fetch(url, title)
            }
            Some(PortalTableAction::OpenProgres { url, title }) => {
                self.start_portal_progres_fetch(url, title)
            }
            Some(PortalTableAction::OpenCetak {
                url,
                portal_id,
                title,
            }) => self.start_portal_cetak_fetch(url, portal_id, title),
            Some(PortalTableAction::DeleteEntry {
                portal_id,
                delete_params,
                title,
            }) => self.pens_delete_confirm = Some((portal_id, delete_params, title)),
            None => {}
        }
        
    }

    /// Data MIS PENS diutamakan, kecuali periode (JSON lokal lebih dulu).
    pub(super) fn render_profil(&mut self, ui: &mut egui::Ui) {
        let Some((_, id)) = &self.pens_connection else {
            return;
        };
        let nama = id.nama.as_deref().unwrap_or("");
        let nrp = id.nrp.as_deref().unwrap_or("");
        let lokal = self.profil_lokal.as_ref().filter(|p| p.nrp == nrp);
        let bio = self.pens_biodata.as_ref();

        let pembimbing = bio
            .map(|b| b.pembimbing.as_str())
            .filter(|v| !v.is_empty())
            .or_else(|| lokal.map(|p| p.pembimbing_pens.as_str()))
            .unwrap_or("");
        let pembimbing_perusahaan = lokal.map_or("", |p| p.pembimbing_perusahaan.as_str());
        let tempat_kp = bio
            .map(|b| b.tempat_kp.as_str())
            .filter(|v| !v.is_empty())
            .or_else(|| lokal.map(|p| p.tempat_kp.as_str()))
            .unwrap_or("");
        let periode = lokal
            .map(|p| format!("{} s.d. {}", tanggal_indo(&p.tanggal_mulai), tanggal_indo(&p.tanggal_selesai)))
            .or_else(|| bio.map(|b| b.periode_kp.clone()))
            .unwrap_or_default();
        let tahun_semester = lokal
            .map(|p| format!("{} ({})", p.tahun_ajaran, p.semester))
            .unwrap_or_default();

        let loading_bio = self.pens_biodata_rx.is_some();

        pop(ui, 0, self.umur, |ui| {
            theme::window_card(ui, "Identitas KP", None, |ui| {
                egui::Grid::new("identitas_grid")
                    .num_columns(2)
                    .spacing([14.0, 6.0])
                    .show(ui, |ui| {
                        info_row(ui, "Nama", nama);
                        info_row(ui, "NRP", nrp);
                        info_row(ui, "Pembimbing PENS", pembimbing);
                        info_row(ui, "Pembimbing perusahaan", pembimbing_perusahaan);
                        info_row(ui, "Tempat KP", tempat_kp);
                        info_row(ui, "Periode", &periode);
                        info_row(ui, "Tahun / Semester", &tahun_semester);
                    });
                if loading_bio {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("Memuat data dari MIS PENS…")
                            .size(11.5)
                            .color(theme::muted()),
                    );
                }
            });
        });
    }
}

fn render_catatan(ui: &mut egui::Ui, daftar: &[portal::PortalCatatan]) {
    for catatan in daftar {
        ui.add_space(12.0);
        theme::window_card(ui, &catatan.judul, None, |ui| {
            for baris in &catatan.baris {
                egui::Frame::new()
                    .stroke(Stroke::new(1.0, theme::border()))
                    .inner_margin(Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.label(
                            RichText::new(baris.join("  •  "))
                                .size(12.5)
                                .color(theme::text()),
                        );
                    });
            }
        });
    }
}

fn info_row(ui: &mut egui::Ui, label: &str, value: &str) {
    let value = if value.trim().is_empty() { "—" } else { value };
    ui.label(RichText::new(label).size(11.5).color(theme::dim()));
    ui.label(RichText::new(value).size(12.0).color(theme::text()));
    ui.end_row();
}
