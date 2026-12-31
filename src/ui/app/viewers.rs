use super::tables::render_bordered_kv_table;
use super::{
    App, CetakViewerState, DecodedPortalFoto, FotoViewerState, PensBiodata, PortalFileLoadResult,
};
use crate::ui::theme;
use eframe::egui::{self, Color32, Margin, RichText, Stroke, Vec2};
use monitoringkpdotcom::portal;
use std::sync::mpsc::{self, TryRecvError};
use std::thread;

impl App {
    pub(super) fn start_portal_foto_fetch(&mut self, url: String, title: String) {
        let Some((client, _)) = self.pens_connection.as_ref() else {
            self.notice = Some("Sesi PENS tidak aktif. Silakan keluar lalu masuk lagi.".to_string());
            return;
        };
        let client = client.clone();
        let (sender, receiver) = mpsc::channel();
        self.portal_file_rx = Some(receiver);
        self.progres_loading_url = None;
        self.foto_viewer = Some(FotoViewerState {
            title,
            url: url.clone(),
            loading: true,
            error: None,
            meta: None,
            texture: None,
            zoom: 0.0,
        });

        thread::spawn(move || {
            let result = (|| {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|error| format!("Runtime jaringan gagal dibuat: {error}"))?;
                let foto = runtime
                    .block_on(portal::fetch_portal_foto(&client, &url))
                    .map_err(|error| error.to_string())?;
                let byte_len = foto.bytes.len();
                let decoded = image::load_from_memory(&foto.bytes)
                    .map_err(|error| format!("Gagal membaca gambar ({}): {error}", foto.mime_type))?
                    .to_rgba8();
                let (width, height) = decoded.dimensions();
                Ok(DecodedPortalFoto {
                    mime_type: foto.mime_type,
                    byte_len,
                    width,
                    height,
                    rgba: decoded.into_raw(),
                })
            })();
            let _ = sender.send(PortalFileLoadResult::Foto { url, result });
        });
    }

    pub(super) fn start_portal_progres_fetch(&mut self, url: String, title: String) {
        let Some((client, _)) = self.pens_connection.as_ref() else {
            self.notice =
                Some("Sesi PENS tidak aktif. Silakan keluar lalu masuk lagi.".to_string());
            return;
        };
        let client = client.clone();
        let (sender, receiver) = mpsc::channel();
        self.portal_file_rx = Some(receiver);
        self.progres_loading_url = Some(url.clone());
        self.notice = Some(format!("Memeriksa file progres: {title}…"));

        thread::spawn(move || {
            let result = (|| {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|error| format!("Runtime jaringan gagal dibuat: {error}"))?;
                runtime
                    .block_on(portal::fetch_portal_progres(&client, &url))
                    .map_err(|error| error.to_string())
            })();
            let _ = sender.send(PortalFileLoadResult::Progres { title, url, result });
        });
    }

    pub(super) fn start_portal_cetak_fetch(
        &mut self,
        url: String,
        portal_id: Option<String>,
        title: String,
    ) {
        let Some((client, _)) = self.pens_connection.as_ref() else {
            self.notice =
                Some("Sesi PENS tidak aktif. Silakan keluar lalu masuk lagi.".to_string());
            return;
        };
        let client = client.clone();
        let (sender, receiver) = mpsc::channel();
        self.portal_file_rx = Some(receiver);
        self.progres_loading_url = Some(url.clone());
        self.cetak_viewer = Some(CetakViewerState {
            title: title.clone(),
            url: url.clone(),
            portal_id: portal_id.clone(),
            loading: true,
            error: None,
            sheet: None,
            saved_path: None,
            logo_texture: None,
        });

        thread::spawn(move || {
            let result = (|| {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|error| format!("Runtime jaringan gagal dibuat: {error}"))?;
                runtime
                    .block_on(portal::fetch_portal_cetak_sheet(
                        &client,
                        &url,
                        portal_id.as_deref(),
                    ))
                    .map_err(|error| error.to_string())
            })();
            let _ = sender.send(PortalFileLoadResult::Cetak { title, url, result });
        });
    }

    pub(super) fn poll_portal_file(&mut self, ctx: &egui::Context) {
        let Some(receiver) = self.portal_file_rx.as_ref() else {
            return;
        };
        match receiver.try_recv() {
            Ok(PortalFileLoadResult::Foto { url, result }) => {
                self.portal_file_rx = None;
                let Some(viewer) = self.foto_viewer.as_mut().filter(|v| v.url == url) else {
                    return;
                };
                viewer.loading = false;
                match result {
                    Ok(decoded) => {
                        let color_image = egui::ColorImage::from_rgba_unmultiplied(
                            [decoded.width as usize, decoded.height as usize],
                            &decoded.rgba,
                        );
                        viewer.texture = Some(ctx.load_texture(
                            "portal_foto_preview",
                            color_image,
                            egui::TextureOptions::LINEAR,
                        ));
                        viewer.meta = Some((
                            decoded.mime_type,
                            decoded.byte_len,
                            decoded.width,
                            decoded.height,
                        ));
                        viewer.error = None;
                    }
                    Err(error) => {
                        viewer.error = Some(error);
                    }
                }
            }
            Ok(PortalFileLoadResult::Progres { title, url, result }) => {
                self.portal_file_rx = None;
                if self.progres_loading_url.as_deref() == Some(url.as_str()) {
                    self.progres_loading_url = None;
                }
                match result {
                    Ok(portal::PortalProgresFile::Empty) => {
                        self.notice = Some(format!(
                            "Belum ada file progres yang diunggah untuk {title}."
                        ));
                    }
                    Ok(portal::PortalProgresFile::File {
                        file_name, bytes, ..
                    }) => {
                        let dir = std::path::Path::new("data/portal_files");
                        if let Err(error) = std::fs::create_dir_all(dir) {
                            self.notice =
                                Some(format!("Gagal membuat folder data/portal_files: {error}"));
                            return;
                        }
                        let path = dir.join(&file_name);
                        match std::fs::write(&path, &bytes) {
                            Ok(()) => {
                                let kb = (bytes.len() as f64 / 1024.0).max(0.1);
                                self.notice = Some(format!(
                                    "File progres disimpan di {} ({kb:.1} KB).",
                                    path.display()
                                ));
                            }
                            Err(error) => {
                                self.notice = Some(format!(
                                    "Gagal menyimpan file progres ke {}: {error}",
                                    path.display()
                                ));
                            }
                        }
                    }
                    Err(error) => {
                        self.notice = Some(format!("Gagal mengambil file progres: {error}"));
                    }
                }
            }
            Ok(PortalFileLoadResult::Cetak { title, url, result }) => {
                self.portal_file_rx = None;
                if self.progres_loading_url.as_deref() == Some(url.as_str()) {
                    self.progres_loading_url = None;
                }
                let Some(viewer) = self.cetak_viewer.as_mut().filter(|v| v.url == url) else {
                    return;
                };
                viewer.loading = false;
                match result {
                    Ok(sheet) => {
                        let dir = std::path::Path::new("data/portal_files");
                        let saved_path = if std::fs::create_dir_all(dir).is_ok() {
                            let path = dir.join(&sheet.file_name);
                            if std::fs::write(&path, sheet.html.as_bytes()).is_ok() {
                                self.pens_message = Some(format!(
                                    "Lembar cetak {title} siap ditampilkan & disimpan di {}.",
                                    path.display()
                                ));
                                Some(path)
                            } else {
                                None
                            }
                        } else {
                            None
                        };
                        let logo_texture = sheet.logo_png.as_deref().and_then(|bytes| {
                            let rgba = image::load_from_memory(bytes).ok()?.to_rgba8();
                            let (w, h) = rgba.dimensions();
                            let color_image = egui::ColorImage::from_rgba_unmultiplied(
                                [w as usize, h as usize],
                                rgba.as_raw(),
                            );
                            Some(ctx.load_texture(
                                "pens_cetak_logo",
                                color_image,
                                egui::TextureOptions::LINEAR,
                            ))
                        });
                        self.pens_biodata = Some(PensBiodata {
                            pembimbing: sheet.pembimbing.clone(),
                            tempat_kp: sheet.tempat_kp.clone(),
                            periode_kp: sheet.periode_kp.clone(),
                        });
                        viewer.saved_path = saved_path;
                        viewer.logo_texture = logo_texture;
                        viewer.sheet = Some(sheet);
                        viewer.error = None;
                    }
                    Err(error) => {
                        viewer.error = Some(error.clone());
                        self.pens_message = Some(format!("Gagal mengambil lembar cetak: {error}"));
                    }
                }
            }
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(80));
            }
            Err(TryRecvError::Disconnected) => {
                self.portal_file_rx = None;
                self.progres_loading_url = None;
                if let Some(viewer) = self.foto_viewer.as_mut() {
                    if viewer.loading {
                        viewer.loading = false;
                        viewer.error =
                            Some("Proses memuat foto berhenti sebelum selesai.".to_string());
                    }
                }
                if let Some(viewer) = self.cetak_viewer.as_mut() {
                    if viewer.loading {
                        viewer.loading = false;
                        viewer.error =
                            Some("Proses memuat lembar cetak berhenti sebelum selesai.".to_string());
                    }
                }
            }
        }
    }

    pub(super) fn render_cetak_viewer(&mut self, ctx: &egui::Context) {
        if self.cetak_viewer.is_none() {
            return;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.cetak_viewer = None;
            return;
        }

        let mut keep_open = true;
        let mut reload_request: Option<(String, Option<String>, String)> = None;

        if let Some(viewer) = self.cetak_viewer.as_mut() {
            let max_size = ctx.content_rect().size();
            let default_size = Vec2::new(
                (max_size.x * 0.78).clamp(560.0, 860.0),
                (max_size.y * 0.84).clamp(420.0, 780.0),
            );

            egui::Window::new("Pratinjau Cetak — FM.BIMA.KP-03.Rev.02")
                .open(&mut keep_open)
                .collapsible(false)
                .resizable(true)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .default_size(default_size)
                .max_size(Vec2::new(max_size.x - 32.0, max_size.y - 32.0))
                .show(ctx, |ui| {
                    if viewer.loading {
                        ui.vertical_centered(|ui| {
                            ui.add_space(48.0);
                            ui.spinner();
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new("Memuat lembar cetak dari MIS PENS…")
                                    .color(theme::muted()),
                            );
                            ui.add_space(48.0);
                        });
                        return;
                    }
                    if let Some(error) = &viewer.error {
                        ui.vertical_centered(|ui| {
                            ui.add_space(32.0);
                            ui.label(
                                RichText::new(format!("Gagal memuat lembar cetak: {error}"))
                                    .color(theme::text()),
                            );
                            ui.add_space(8.0);
                            if theme::secondary_button(ui, "Coba lagi").clicked() {
                                reload_request = Some((
                                    viewer.url.clone(),
                                    viewer.portal_id.clone(),
                                    viewer.title.clone(),
                                ));
                            }
                            ui.add_space(32.0);
                        });
                        return;
                    }

                    let Some(sheet) = viewer.sheet.as_ref() else {
                        return;
                    };

                    ui.horizontal_wrapped(|ui| {
                        if let Some(path) = viewer.saved_path.as_ref() {
                            ui.label(
                                RichText::new(format!("Tersimpan: {}", path.display()))
                                    .size(11.5)
                                    .color(theme::muted()),
                            );
                            if ui.button("Buka File HTML (Cetak)").clicked() {
                                let _ = std::process::Command::new("explorer.exe")
                                    .arg(path)
                                    .spawn();
                            }
                            if ui.button("Buka Folder").clicked() {
                                if let Some(parent) = path.parent() {
                                    let _ = std::process::Command::new("explorer.exe")
                                        .arg(parent)
                                        .spawn();
                                }
                            }
                        }
                        if ui.button("Muat ulang").clicked() {
                            reload_request = Some((
                                viewer.url.clone(),
                                viewer.portal_id.clone(),
                                viewer.title.clone(),
                            ));
                        }
                    });
                    ui.separator();

                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let ink = Color32::from_rgb(20, 20, 20);
                            let line = Color32::from_rgb(90, 90, 90);
                            egui::Frame::new()
                                .fill(Color32::WHITE)
                                .stroke(Stroke::new(1.0, line))
                                .inner_margin(Margin::same(18))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        if let Some(tex) = viewer.logo_texture.as_ref() {
                                            ui.add(
                                                egui::Image::from_texture(tex)
                                                    .fit_to_exact_size(Vec2::new(68.0, 64.0)),
                                            );
                                        }
                                        ui.add_space(10.0);
                                        ui.vertical(|ui| {
                                            ui.label(
                                                RichText::new("FORM KERJA PRAKTEK")
                                                    .size(12.5)
                                                    .color(ink),
                                            );
                                            ui.label(
                                                RichText::new("MONITORING HARIAN KERJA PRAKTEK")
                                                    .size(14.5)
                                                    .strong()
                                                    .color(ink),
                                            );
                                            ui.label(
                                                RichText::new(
                                                    "FM.BIMA.KP-03.Rev.02 • No. Identifikasi: FM.BIMA.KP.03.1 • Rev: 00 • Januari 2018",
                                                )
                                                .size(10.5)
                                                .color(line),
                                            );
                                        });
                                    });
                                    ui.add_space(8.0);
                                    ui.painter().hline(
                                        ui.available_rect_before_wrap().x_range(),
                                        ui.cursor().min.y,
                                        Stroke::new(1.0, line),
                                    );
                                    ui.add_space(8.0);

                                    let cetak_bio_rows = [
                                        ("Nama", sheet.nama.as_str()),
                                        ("NRP", sheet.nrp.as_str()),
                                        ("Pembimbing", sheet.pembimbing.as_str()),
                                        ("Tempat KP", sheet.tempat_kp.as_str()),
                                        ("Tanggal KP", sheet.periode_kp.as_str()),
                                    ];
                                    render_bordered_kv_table(
                                        ui,
                                        "A. BIODATA MAHASISWA",
                                        &cetak_bio_rows,
                                        170.0,
                                        ink,
                                        ink,
                                        Color32::WHITE,
                                        Color32::from_rgb(244, 244, 244),
                                        line,
                                    );
                                    ui.add_space(10.0);

                                    let cetak_log_rows = [
                                        ("Tanggal", sheet.tanggal.as_str()),
                                        ("Jam Mulai", sheet.jam_mulai.as_str()),
                                        ("Jam Selesai", sheet.jam_selesai.as_str()),
                                        ("Kegiatan/Materi", sheet.kegiatan.as_str()),
                                        ("Sesuai mata kuliah", sheet.sesuai_kuliah.as_str()),
                                        ("Jika Ya, mata kuliah", sheet.mata_kuliah.as_str()),
                                    ];
                                    render_bordered_kv_table(
                                        ui,
                                        "B. LOGBOOK KEGIATAN HARIAN",
                                        &cetak_log_rows,
                                        170.0,
                                        ink,
                                        ink,
                                        Color32::WHITE,
                                        Color32::from_rgb(244, 244, 244),
                                        line,
                                    );

                                    ui.add_space(14.0);
                                    ui.vertical_centered(|ui| {
                                        ui.label(
                                            RichText::new(
                                                "[✓] Saya menyatakan bahwa apa yang saya isikan dalam form ini adalah benar adanya.",
                                            )
                                            .size(11.5)
                                            .italics()
                                            .color(ink),
                                        );
                                        ui.add_space(10.0);
                                        if !sheet.tempat_tanggal_ttd.is_empty() {
                                            ui.label(
                                                RichText::new(&sheet.tempat_tanggal_ttd)
                                                    .size(12.0)
                                                    .italics()
                                                    .color(ink),
                                            );
                                        }
                                        ui.add_space(28.0);
                                        ui.label(
                                            RichText::new(&sheet.nama)
                                                .size(12.0)
                                                .italics()
                                                .color(ink),
                                        );
                                        ui.label(
                                            RichText::new(format!("NRP. {}", sheet.nrp))
                                                .size(12.0)
                                                .italics()
                                                .color(ink),
                                        );
                                    });
                                });
                        });
                });
        }

        if !keep_open {
            self.cetak_viewer = None;
        } else if let Some((url, portal_id, title)) = reload_request {
            self.start_portal_cetak_fetch(url, portal_id, title);
        }
    }

    pub(super) fn render_pens_delete_modal(&mut self, ctx: &egui::Context) {
        let Some((portal_id, delete_params, title)) = self.pens_delete_confirm.clone() else {
            return;
        };
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.pens_delete_confirm = None;
            return;
        }
        let mut keep_open = true;
        let busy = self.pens_submit_rx.is_some();
        let mut confirm_clicked = false;
        let mut cancel_clicked = false;

        egui::Window::new("Konfirmasi Hapus Logbook MIS PENS")
            .open(&mut keep_open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(420.0, 0.0))
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(format!("Hapus entri MIS PENS ID #{portal_id}?\n{title}"))
                        .size(13.0)
                        .strong()
                        .color(theme::text()),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "Tindakan ini mengirim permintaan Hapus=1 langsung ke server online.mis.pens.ac.id dan tidak dapat dibatalkan.",
                    )
                    .size(11.5)
                    .color(theme::muted()),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!busy, egui::Button::new("Ya, hapus dari MIS PENS"))
                        .clicked()
                    {
                        confirm_clicked = true;
                    }
                    if theme::secondary_button(ui, "Batal").clicked() {
                        cancel_clicked = true;
                    }
                });
            });

        if !keep_open || cancel_clicked {
            self.pens_delete_confirm = None;
        } else if confirm_clicked {
            let week = self.pens_week;
            self.pens_delete_confirm = None;
            self.start_pens_delete(week, portal_id, delete_params);
        }
    }

    pub(super) fn render_foto_viewer(&mut self, ctx: &egui::Context) {
        if self.foto_viewer.is_none() {
            return;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.foto_viewer = None;
            return;
        }

        let mut keep_open = true;
        let mut reload_request: Option<(String, String)> = None;

        if let Some(viewer) = self.foto_viewer.as_mut() {
            let max_size = ctx.content_rect().size();
            let default_size = Vec2::new(
                (max_size.x * 0.78).clamp(420.0, 960.0),
                (max_size.y * 0.78).clamp(320.0, 720.0),
            );

            egui::Window::new("Pratinjau Foto Logbook")
                .open(&mut keep_open)
                .collapsible(false)
                .resizable(true)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .default_size(default_size)
                .max_size(Vec2::new(max_size.x - 32.0, max_size.y - 32.0))
                .show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(&viewer.title)
                                .size(13.5)
                                .strong()
                                .color(theme::text()),
                        );
                        if let Some((mime, byte_len, w, h)) = &viewer.meta {
                            let kb = *byte_len as f64 / 1024.0;
                            ui.label(
                                RichText::new(format!("• {mime} • {w}×{h} • {kb:.1} KB"))
                                    .size(12.0)
                                    .color(theme::muted()),
                            );
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let fit_selected = viewer.zoom == 0.0;
                        if ui.selectable_label(fit_selected, "Fit").clicked() {
                            viewer.zoom = 0.0;
                        }
                        if ui.button("−").clicked() {
                            let base = if viewer.zoom == 0.0 { 1.0 } else { viewer.zoom };
                            viewer.zoom = (base / 1.25).clamp(0.25, 4.0);
                        }
                        let zoom_label = if viewer.zoom == 0.0 {
                            "Otomatis".to_string()
                        } else {
                            format!("{:.0}%", viewer.zoom * 100.0)
                        };
                        ui.label(RichText::new(zoom_label).size(12.0).color(theme::muted()));
                        if ui.button("+").clicked() {
                            let base = if viewer.zoom == 0.0 { 1.0 } else { viewer.zoom };
                            viewer.zoom = (base * 1.25).clamp(0.25, 4.0);
                        }
                        if ui
                            .add_enabled(!viewer.loading, egui::Button::new("Muat ulang"))
                            .clicked()
                        {
                            reload_request = Some((viewer.url.clone(), viewer.title.clone()));
                        }
                    });
                    ui.separator();

                    if viewer.loading {
                        ui.vertical_centered(|ui| {
                            ui.add_space(48.0);
                            ui.spinner();
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new("Memuat foto dari portal PENS…")
                                    .color(theme::muted()),
                            );
                            ui.add_space(48.0);
                        });
                    } else if let Some(error) = &viewer.error {
                        ui.vertical_centered(|ui| {
                            ui.add_space(32.0);
                            ui.label(
                                RichText::new(format!("Gagal menampilkan foto: {error}"))
                                    .color(theme::text()),
                            );
                            ui.add_space(8.0);
                            if theme::secondary_button(ui, "Coba lagi").clicked() {
                                reload_request = Some((viewer.url.clone(), viewer.title.clone()));
                            }
                            ui.add_space(32.0);
                        });
                    } else if let Some(texture) = &viewer.texture {
                        let native = texture.resolution_vec2();
                        let avail = ui.available_size();
                        if viewer.zoom == 0.0 {
                            let scale = (avail.x / native.x.max(1.0))
                                .min(avail.y / native.y.max(1.0))
                                .min(1.0)
                                .max(0.05);
                            let display_size = native * scale;
                            ui.centered_and_justified(|ui| {
                                ui.add(
                                    egui::Image::from_texture(texture)
                                        .fit_to_exact_size(display_size),
                                );
                            });
                        } else {
                            let display_size = native * viewer.zoom;
                            egui::ScrollArea::both()
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Image::from_texture(texture)
                                            .fit_to_exact_size(display_size),
                                    );
                                });
                        }
                    }
                });
        }

        if !keep_open {
            self.foto_viewer = None;
        } else if let Some((url, title)) = reload_request {
            self.start_portal_foto_fetch(url, title);
        }
    }
}
