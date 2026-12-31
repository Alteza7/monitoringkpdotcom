use crate::ui::widgets::pop;
use crate::ui::{chat, theme};
use eframe::egui::{self, Margin, RichText, Vec2};
use monitoringkpdotcom::announcements::{
    self, MutationOutcome, Pengumuman, SheetResponse,
};
use monitoringkpdotcom::api::client::{self as monitoring_api_client, FetchOutcome};
use monitoringkpdotcom::core::monitoring_types::{
    MonitoringAnnouncement, MonitoringAttachmentKind, MonitoringLogbookEntry,
    MonitoringOverviewResponse, MonitoringPagination, MonitoringStudentSummary,
};
use std::collections::BTreeSet;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;

const PENGUMUMAN_PATH: &str = "data/pengumuman.json";
const LEBAR_AWAL: f32 = 360.0;
const LEBAR_MIN: f32 = 300.0;
const LEBAR_MAKS: f32 = 560.0;
const DEFAULT_LOGBOOK_LIMIT: usize = 200;
const BATAS_URUNG: f64 = 5.0;

#[cfg(test)]
fn pulihkan_pesan(
    pesan: &mut Vec<Pengumuman>,
    sampah: &mut Vec<(usize, Pengumuman)>,
) -> Option<usize> {
    let (index, terhapus) = sampah.pop()?;
    let index = index.min(pesan.len());
    pesan.insert(index, terhapus);
    Some(index)
}

type OverviewResult = Result<FetchOutcome<MonitoringOverviewResponse>, String>;
type LogbooksResult = (
    u64,
    String,
    Result<monitoringkpdotcom::core::monitoring_types::MonitoringStudentLogbooksResponse, String>,
);
type AttachmentResult = (
    String,
    i64,
    MonitoringAttachmentKind,
    Result<monitoring_api_client::MonitoringAttachment, String>,
);

struct MonitoringFotoViewer {
    nrp: String,
    logbook_id: i64,
    title: String,
    loading: bool,
    error: Option<String>,
    texture: Option<egui::TextureHandle>,
}

pub struct Monitor {
    base_url: String,
    overview: Option<MonitoringOverviewResponse>,
    overview_etag: Option<String>,
    overview_rx: Option<Receiver<OverviewResult>>,
    overview_error: Option<String>,
    overview_loaded_once: bool,

    selected_nrp: Option<String>,
    logbooks: Vec<MonitoringLogbookEntry>,
    logbooks_pagination: Option<MonitoringPagination>,
    logbooks_rx: Option<Receiver<LogbooksResult>>,
    logbooks_error: Option<String>,
    logbooks_seq: u64,
    attachment_rx: Option<Receiver<AttachmentResult>>,
    attachment_loading: Option<(i64, MonitoringAttachmentKind)>,
    attachment_error: Option<String>,
    attachment_notice: Option<String>,
    foto_viewer: Option<MonitoringFotoViewer>,
    filter_week: Option<u32>,
    search_query: String,
    applied_filter: Option<(String, Option<u32>, String)>,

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
    pesan: Vec<Pengumuman>,
    pengumuman_error: Option<String>,
    pengumuman_sheet_error: Option<String>,
    pengumuman_tx: Sender<SheetResponse>,
    pengumuman_rx: Receiver<SheetResponse>,
    pengumuman_pending: usize,
    dihapus: Option<(usize, f64)>,
    sampah: Vec<(usize, Pengumuman)>,
    waktu_hapus: f64,
}

impl Monitor {
    pub fn load(
        pengumuman_tx: Sender<SheetResponse>,
        pengumuman_rx: Receiver<SheetResponse>,
        pengumuman_pending: usize,
    ) -> Self {
        let pesan = std::fs::read_to_string(PENGUMUMAN_PATH)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Self {
            base_url: monitoring_api_client::configured_base_url(),
            overview: None,
            overview_etag: None,
            overview_rx: None,
            overview_error: None,
            overview_loaded_once: false,

            selected_nrp: None,
            logbooks: Vec::new(),
            logbooks_pagination: None,
            logbooks_rx: None,
            logbooks_error: None,
            logbooks_seq: 0,
            attachment_rx: None,
            attachment_loading: None,
            attachment_error: None,
            attachment_notice: None,
            foto_viewer: None,
            filter_week: None,
            search_query: String::new(),
            applied_filter: None,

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
            pengumuman_error: None,
            pengumuman_sheet_error: None,
            pengumuman_tx,
            pengumuman_rx,
            pengumuman_pending,
            dihapus: None,
            sampah: Vec::new(),
            waktu_hapus: 0.0,
        }
    }

    pub fn take_pengumuman_channel(
        &mut self,
    ) -> (Sender<SheetResponse>, Receiver<SheetResponse>, usize) {
        let (replacement_tx, replacement_rx) = mpsc::channel();
        let tx = std::mem::replace(&mut self.pengumuman_tx, replacement_tx);
        let rx = std::mem::replace(&mut self.pengumuman_rx, replacement_rx);
        (tx, rx, self.pengumuman_pending)
    }

    fn kirim(&mut self) {
        if self.draf.trim().is_empty() {
            return;
        }
        let isi = self.draf.trim().to_string();
        self.pesan.insert(
            0,
            Pengumuman {
                isi: isi.clone(),
                row: None,
            },
        );
        self.draf.clear();
        self.simpan();
        self.pengumuman_pending += 1;
        self.start_pengumuman_post(isi);
    }

    fn start_pengumuman_post(&self, isi: String) {
        let sender = self.pengumuman_tx.clone();
        thread::spawn(move || {
            let outcome = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime.block_on(async {
                    match announcements::tambah_pengumuman(&isi).await {
                        Err(error) => MutationOutcome::Rejected(format!(
                            "Gagal menyimpan pengumuman ke Google Sheets: {error}"
                        )),
                        Ok(()) => match announcements::get_pengumuman().await {
                            Ok(items) => MutationOutcome::Applied(items),
                            Err(error) => MutationOutcome::AppliedWithoutRefresh(format!(
                                "Pengumuman tersimpan, tetapi daftar gagal dimuat ulang: {error}"
                            )),
                        },
                    }
                }),
                Err(error) => MutationOutcome::Rejected(format!(
                    "Runtime jaringan gagal dibuat: {error}"
                )),
            };
            let _ = sender.send(SheetResponse::Created { isi, outcome });
        });
    }

    fn start_pengumuman_delete(&self, index: usize, item: Pengumuman, row: usize) {
        let sender = self.pengumuman_tx.clone();
        thread::spawn(move || {
            let outcome = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime.block_on(async {
                    match announcements::hapus_pengumuman(row).await {
                        Err(error) => MutationOutcome::Rejected(format!(
                            "Gagal menghapus pesan dari Google Sheets: {error}"
                        )),
                        Ok(()) => match announcements::get_pengumuman().await {
                            Ok(items) => MutationOutcome::Applied(items),
                            Err(error) => MutationOutcome::AppliedWithoutRefresh(format!(
                                "Pesan terhapus dari Google Sheets, tetapi daftar gagal dimuat ulang: {error}"
                            )),
                        },
                    }
                }),
                Err(error) => MutationOutcome::Rejected(format!(
                    "Runtime jaringan gagal dibuat: {error}"
                )),
            };
            let _ = sender.send(SheetResponse::Deleted {
                index,
                row,
                item,
                outcome,
            });
        });
    }

    fn start_pengumuman_restore(&self, index: usize, item: Pengumuman, row: usize) {
        let sender = self.pengumuman_tx.clone();
        thread::spawn(move || {
            let outcome = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime.block_on(async {
                    match announcements::pulihkan_pengumuman(row, &item.isi).await {
                        Err(error) => MutationOutcome::Rejected(format!(
                            "Gagal memulihkan pesan ke Google Sheets: {error}"
                        )),
                        Ok(()) => match announcements::get_pengumuman().await {
                            Ok(items) => MutationOutcome::Applied(items),
                            Err(error) => MutationOutcome::AppliedWithoutRefresh(format!(
                                "Pesan dipulihkan ke Google Sheets, tetapi daftar gagal dimuat ulang: {error}"
                            )),
                        },
                    }
                }),
                Err(error) => MutationOutcome::Rejected(format!(
                    "Runtime jaringan gagal dibuat: {error}"
                )),
            };
            let _ = sender.send(SheetResponse::Restored {
                index,
                row,
                item,
                outcome,
            });
        });
    }

    fn adjust_active_rows_after_delete(&mut self, row: usize) {
        for item in &mut self.pesan {
            if let Some(current_row) = item.row.filter(|current_row| *current_row > row) {
                item.row = Some(current_row - 1);
            }
        }
    }

    fn adjust_older_trash_after_delete(&mut self, row: usize) {
        let latest = self.sampah.len().checked_sub(1);
        for (index, (_, item)) in self.sampah.iter_mut().enumerate() {
            if Some(index) == latest {
                continue;
            }
            if let Some(current_row) = item.row.filter(|current_row| *current_row > row) {
                item.row = Some(current_row - 1);
            }
        }
    }

    fn adjust_rows_after_restore(&mut self, row: usize) {
        for item in &mut self.pesan {
            if let Some(current_row) = item.row.filter(|current_row| *current_row >= row) {
                item.row = Some(current_row + 1);
            }
        }
        for (_, item) in &mut self.sampah {
            if let Some(current_row) = item.row.filter(|current_row| *current_row >= row) {
                item.row = Some(current_row + 1);
            }
        }
    }

    fn adjust_trash_rows_after_restore(&mut self, row: usize) {
        for (_, item) in &mut self.sampah {
            if let Some(current_row) = item.row.filter(|current_row| *current_row >= row) {
                item.row = Some(current_row + 1);
            }
        }
    }

    fn message_index_for_row(&self, row: usize) -> usize {
        self.pesan
            .iter()
            .position(|item| item.row.is_some_and(|current_row| current_row >= row))
            .unwrap_or(self.pesan.len())
    }

    fn remove_restored_trash(&mut self, row: usize) {
        let matches_latest = self
            .sampah
            .last()
            .is_some_and(|(_, item)| item.row == Some(row));
        if matches_latest {
            self.sampah.pop();
        }
    }

    fn handle_sheet_response(&mut self, response: SheetResponse, now: f64) {
        self.pengumuman_pending = self.pengumuman_pending.saturating_sub(1);
        match response {
            SheetResponse::Snapshot(Ok(items)) => {
                self.pesan = items;
                self.pengumuman_sheet_error = None;
                self.simpan();
            }
            SheetResponse::Snapshot(Err(error)) => {
                self.pengumuman_sheet_error = Some(error);
            }
            SheetResponse::Created { isi, outcome } => match outcome {
                MutationOutcome::Applied(items) => {
                    self.pesan = items;
                    self.pengumuman_sheet_error = None;
                    if let Some(index) = self.pesan.iter().rposition(|item| item.isi == isi) {
                        self.terkirim = Some((index, now));
                    }
                    self.simpan();
                }
                MutationOutcome::AppliedWithoutRefresh(error) => {
                    self.pengumuman_sheet_error = Some(error);
                }
                MutationOutcome::Rejected(error) => {
                    if let Some(index) = self
                        .pesan
                        .iter()
                        .position(|item| item.row.is_none() && item.isi == isi)
                    {
                        self.pesan.remove(index);
                        self.simpan();
                    }
                    self.pengumuman_sheet_error = Some(error);
                }
            },
            SheetResponse::Deleted {
                index: _,
                row,
                item,
                outcome,
            } => match outcome {
                MutationOutcome::Applied(items) => {
                    self.pesan = items;
                    self.adjust_older_trash_after_delete(row);
                    self.pengumuman_sheet_error = None;
                    self.dihapus = None;
                    self.waktu_hapus = now;
                    self.simpan();
                }
                MutationOutcome::AppliedWithoutRefresh(error) => {
                    self.adjust_active_rows_after_delete(row);
                    self.adjust_older_trash_after_delete(row);
                    self.pengumuman_sheet_error = Some(error);
                    self.dihapus = None;
                    self.waktu_hapus = now;
                    self.simpan();
                }
                MutationOutcome::Rejected(error) => {
                    let matches_latest = self
                        .sampah
                        .last()
                        .is_some_and(|(_, trashed)| trashed.row == Some(row));
                    if matches_latest {
                        self.sampah.pop();
                    }
                    let index = self.message_index_for_row(row);
                    self.pesan.insert(index, item);
                    self.pengumuman_sheet_error = Some(error);
                    self.dihapus = None;
                    self.simpan();
                }
            },
            SheetResponse::Restored {
                index: _,
                row,
                item,
                outcome,
            } => match outcome {
                MutationOutcome::Applied(items) => {
                    self.pesan = items;
                    self.remove_restored_trash(row);
                    self.adjust_trash_rows_after_restore(row);
                    self.pengumuman_sheet_error = None;
                    if let Some(index) = self
                        .pesan
                        .iter()
                        .position(|item| item.row == Some(row))
                    {
                        self.terkirim = Some((index, now));
                    }
                    self.waktu_hapus = now;
                    self.simpan();
                }
                MutationOutcome::AppliedWithoutRefresh(error) => {
                    self.remove_restored_trash(row);
                    self.adjust_rows_after_restore(row);
                    let mut restored = item;
                    restored.row = Some(row);
                    let index = self.message_index_for_row(row);
                    self.pesan.insert(index, restored);
                    self.pengumuman_sheet_error = Some(error);
                    self.terkirim = Some((index, now));
                    self.waktu_hapus = now;
                    self.simpan();
                }
                MutationOutcome::Rejected(error) => {
                    self.pengumuman_sheet_error = Some(error);
                }
            },
        }
    }

    fn bar_urungkan(&mut self, ui: &mut egui::Ui) {
        if self.sampah.is_empty() {
            return;
        }
        let now = ui.input(|i| i.time);
        let umur = (now - self.waktu_hapus).min(BATAS_URUNG);
        if umur >= BATAS_URUNG && self.pengumuman_pending == 0 {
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
                            urung = ui
                                .add_enabled_ui(
                                    self.pengumuman_pending == 0 && self.dihapus.is_none(),
                                    |ui| {
                                    theme::secondary_button(ui, "Urungkan")
                                    },
                                )
                                .inner
                                .clicked()
                        });
                    });
                })
                .response
                .rect;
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
            if let Some((index, item)) = self.sampah.last().cloned() {
                if let Some(row) = item.row {
                    self.pengumuman_pending += 1;
                    self.start_pengumuman_restore(index, item, row);
                } else {
                    self.pengumuman_sheet_error =
                        Some("Pesan belum tersinkron ke Google Sheets.".to_string());
                }
            }
            ui.ctx().request_repaint();
        }
    }

    fn simpan(&mut self) {
        let saved = std::fs::create_dir_all("data").and_then(|_| {
            std::fs::write(
                PENGUMUMAN_PATH,
                serde_json::to_string_pretty(&self.pesan).unwrap_or_default(),
            )
        });
        self.pengumuman_error = saved.err().map(|e| format!("Pesan belum tersimpan: {e}"));
    }

    pub fn ensure_loaded(&mut self) {
        if !self.overview_loaded_once && self.overview_rx.is_none() {
            self.start_overview_fetch(false);
        }
    }

    pub fn refresh(&mut self) {
        self.start_overview_fetch(true);
    }

    fn start_overview_fetch(&mut self, force: bool) {
        if self.overview_rx.is_some() {
            return;
        }
        self.overview_loaded_once = true;
        self.overview_error = None;
        let base_url = self.base_url.clone();
        let etag = if force {
            None
        } else {
            self.overview_etag.clone()
        };
        let (tx, rx) = mpsc::channel();
        self.overview_rx = Some(rx);

        thread::spawn(move || {
            let result = (|| {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| format!("Runtime jaringan gagal dibuat: {e}"))?;
                rt.block_on(monitoring_api_client::fetch_overview(
                    &base_url,
                    etag.as_deref(),
                ))
            })();
            let _ = tx.send(result);
        });
    }

    fn start_logbooks_fetch(&mut self, nrp: String, week: Option<u32>, query: String) {
        self.logbooks_seq = self.logbooks_seq.wrapping_add(1);
        let seq = self.logbooks_seq;
        self.logbooks_error = None;
        self.applied_filter = Some((nrp.clone(), week, query.trim().to_string()));
        let base_url = self.base_url.clone();
        let nrp_for_req = nrp.clone();
        let (tx, rx) = mpsc::channel();
        self.logbooks_rx = Some(rx);

        thread::spawn(move || {
            let result = (|| {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| format!("Runtime jaringan gagal dibuat: {e}"))?;
                rt.block_on(monitoring_api_client::fetch_student_logbooks(
                    &base_url,
                    &nrp_for_req,
                    week,
                    &query,
                    DEFAULT_LOGBOOK_LIMIT,
                ))
            })();
            let _ = tx.send((seq, nrp, result));
        });
    }

    fn start_attachment_fetch(
        &mut self,
        nrp: String,
        logbook_id: i64,
        kind: MonitoringAttachmentKind,
        title: String,
    ) {
        if self.attachment_rx.is_some() {
            return;
        }
        self.attachment_error = None;
        self.attachment_notice = None;
        self.attachment_loading = Some((logbook_id, kind));
        if kind == MonitoringAttachmentKind::Foto {
            self.foto_viewer = Some(MonitoringFotoViewer {
                nrp: nrp.clone(),
                logbook_id,
                title: title.clone(),
                loading: true,
                error: None,
                texture: None,
            });
        }

        let base_url = self.base_url.clone();
        let nrp_for_req = nrp.clone();
        let (tx, rx) = mpsc::channel();
        self.attachment_rx = Some(rx);
        thread::spawn(move || {
            let result = (|| {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|err| format!("Runtime jaringan gagal dibuat: {err}"))?;
                runtime.block_on(monitoring_api_client::fetch_logbook_attachment(
                    &base_url,
                    &nrp_for_req,
                    logbook_id,
                    kind,
                ))
            })();
            let _ = tx.send((nrp, logbook_id, kind, result));
        });
    }

    fn poll_attachment(&mut self, ctx: &egui::Context) {
        let Some(rx) = self.attachment_rx.as_ref() else {
            return;
        };
        match rx.try_recv() {
            Ok((_, logbook_id, kind, result)) => {
                self.attachment_rx = None;
                self.attachment_loading = None;
                match (kind, result) {
                    (MonitoringAttachmentKind::BukuKp, Ok(file)) => {
                        let directory = std::path::Path::new("data/portal_files");
                        if let Err(error) = std::fs::create_dir_all(directory) {
                            self.attachment_error = Some(format!(
                                "Gagal membuat folder penyimpanan lampiran: {error}"
                            ));
                            return;
                        }
                        let path = directory.join(format!("Buku_KP_{logbook_id}.pdf"));
                        match std::fs::write(&path, file.bytes) {
                            Ok(()) => {
                                self.attachment_notice =
                                    Some(format!("File Buku KP disimpan di {}.", path.display()));
                            }
                            Err(error) => {
                                self.attachment_error = Some(format!(
                                    "Gagal menyimpan file Buku KP ke {}: {error}",
                                    path.display()
                                ));
                            }
                        }
                    }
                    (MonitoringAttachmentKind::Foto, Ok(file)) => {
                        let decoded = image::load_from_memory(&file.bytes)
                            .map(|image| image.to_rgba8())
                            .map_err(|error| format!("Gagal membaca gambar lampiran: {error}"));
                        match decoded {
                            Ok(image) => {
                                let (width, height) = image.dimensions();
                                let color_image = egui::ColorImage::from_rgba_unmultiplied(
                                    [width as usize, height as usize],
                                    image.as_raw(),
                                );
                                if let Some(viewer) = self.foto_viewer.as_mut() {
                                    viewer.texture = Some(ctx.load_texture(
                                        "monitoring_logbook_foto",
                                        color_image,
                                        egui::TextureOptions::LINEAR,
                                    ));
                                    viewer.loading = false;
                                    viewer.error = None;
                                }
                            }
                            Err(error) => {
                                if let Some(viewer) = self.foto_viewer.as_mut() {
                                    viewer.loading = false;
                                    viewer.error = Some(error);
                                }
                            }
                        }
                    }
                    (MonitoringAttachmentKind::BukuKp, Err(error)) => {
                        self.attachment_error = Some(error);
                    }
                    (MonitoringAttachmentKind::Foto, Err(error)) => {
                        if let Some(viewer) = self.foto_viewer.as_mut() {
                            viewer.loading = false;
                            viewer.error = Some(error);
                        }
                    }
                }
            }
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
            Err(TryRecvError::Disconnected) => {
                self.attachment_rx = None;
                self.attachment_loading = None;
                let error = "Proses pengambilan lampiran berhenti sebelum selesai.".to_string();
                if let Some(viewer) = self.foto_viewer.as_mut() {
                    viewer.loading = false;
                    viewer.error = Some(error.clone());
                }
                self.attachment_error = Some(error);
            }
        }
    }

    fn render_foto_viewer(&mut self, ctx: &egui::Context) {
        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.foto_viewer = None;
            return;
        }
        let Some(viewer) = self.foto_viewer.as_mut() else {
            return;
        };

        let mut keep_open = true;
        let mut retry = None;
        let size = ctx.content_rect().size();
        egui::Window::new(format!("Foto Logbook — {}", viewer.title))
            .open(&mut keep_open)
            .collapsible(false)
            .resizable(true)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_size(Vec2::new(
                (size.x * 0.78).clamp(480.0, 900.0),
                (size.y * 0.82).clamp(360.0, 720.0),
            ))
            .max_size(Vec2::new(size.x - 24.0, size.y - 24.0))
            .show(ctx, |ui| {
                if viewer.loading {
                    ui.vertical_centered(|ui| {
                        ui.add_space(40.0);
                        ui.spinner();
                        ui.label(RichText::new("Memuat foto…").color(theme::muted()));
                        ui.add_space(40.0);
                    });
                } else if let Some(error) = &viewer.error {
                    ui.vertical_centered(|ui| {
                        ui.add_space(24.0);
                        ui.label(RichText::new(format!("Gagal menampilkan foto: {error}")));
                        if theme::secondary_button(ui, "Coba lagi").clicked() {
                            retry =
                                Some((viewer.nrp.clone(), viewer.logbook_id, viewer.title.clone()));
                        }
                        ui.add_space(24.0);
                    });
                } else if let Some(texture) = &viewer.texture {
                    let native = texture.resolution_vec2();
                    let available = ui.available_size();
                    let scale = (available.x / native.x.max(1.0))
                        .min(available.y / native.y.max(1.0))
                        .min(1.0)
                        .max(0.05);
                    ui.centered_and_justified(|ui| {
                        ui.add(
                            egui::Image::from_texture(texture).fit_to_exact_size(native * scale),
                        );
                    });
                }
            });

        if !keep_open {
            self.foto_viewer = None;
        } else if let Some((nrp, id, title)) = retry {
            self.start_attachment_fetch(nrp, id, MonitoringAttachmentKind::Foto, title);
        }
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        loop {
            match self.pengumuman_rx.try_recv() {
                Ok(response) => self.handle_sheet_response(response, ctx.input(|i| i.time)),
                Err(TryRecvError::Empty) => {
                    if self.pengumuman_pending > 0 {
                        ctx.request_repaint_after(std::time::Duration::from_millis(100));
                    }
                    break;
                }
                Err(TryRecvError::Disconnected) => {
                    self.pengumuman_sheet_error =
                        Some("Kanal Google Sheets berhenti sebelum selesai.".to_string());
                    break;
                }
            }
        }
        self.poll_attachment(ctx);
        let mut overview_done = false;
        let mut fetch_selected_after_overview = false;

        if let Some(rx) = self.overview_rx.as_ref() {
            match rx.try_recv() {
                Ok(result) => {
                    overview_done = true;
                    match result {
                        Ok(FetchOutcome::NotModified) => {
                            self.overview_error = None;
                        }
                        Ok(FetchOutcome::Updated { mut data, etag }) => {
                            // Defense-in-depth: selalu urutkan berdasarkan NRP menaik.
                            data.students.sort_by(|a, b| a.nrp.cmp(&b.nrp));
                            self.overview_etag = etag;
                            self.overview_error = None;

                            let prev_selected = self.selected_nrp.clone();
                            let still_exists = prev_selected
                                .as_deref()
                                .is_some_and(|nrp| data.students.iter().any(|s| s.nrp == nrp));
                            if !still_exists {
                                self.selected_nrp = data.students.first().map(|s| s.nrp.clone());
                                self.logbooks.clear();
                                self.logbooks_pagination = None;
                                self.applied_filter = None;
                            }
                            self.overview = Some(data);
                            fetch_selected_after_overview = self.selected_nrp.is_some();
                        }
                        Err(err) => {
                            self.overview_error = Some(err);
                        }
                    }
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                }
                Err(TryRecvError::Disconnected) => {
                    overview_done = true;
                    self.overview_error = Some(
                        "Proses pengambilan data Monitoring API berhenti tiba-tiba.".to_string(),
                    );
                }
            }
        }
        if overview_done {
            self.overview_rx = None;
        }
        if fetch_selected_after_overview {
            if let Some(nrp) = self.selected_nrp.clone() {
                let week = self.filter_week;
                let query = self.search_query.clone();
                self.start_logbooks_fetch(nrp, week, query);
            }
        }

        let mut logbooks_done = false;
        if let Some(rx) = self.logbooks_rx.as_ref() {
            match rx.try_recv() {
                Ok((seq, nrp, result)) => {
                    logbooks_done = true;
                    if seq == self.logbooks_seq
                        && self.selected_nrp.as_deref() == Some(nrp.as_str())
                    {
                        match result {
                            Ok(payload) => {
                                self.logbooks = payload.items;
                                self.logbooks_pagination = Some(payload.pagination);
                                self.logbooks_error = None;
                            }
                            Err(err) => {
                                self.logbooks_error = Some(err);
                            }
                        }
                    }
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                }
                Err(TryRecvError::Disconnected) => {
                    logbooks_done = true;
                    self.logbooks_error = Some(
                        "Proses pengambilan logbook mahasiswa berhenti tiba-tiba.".to_string(),
                    );
                }
            }
        }
        if logbooks_done {
            self.logbooks_rx = None;
        }
    }

    fn announcements(&self) -> &[MonitoringAnnouncement] {
        self.overview
            .as_ref()
            .map(|o| o.announcements.as_slice())
            .unwrap_or(&[])
    }

    pub fn daftar(&self, ui: &mut egui::Ui, maks: usize) {
        if !self.pesan.is_empty() {
            for p in self.pesan.iter().take(maks) {
                ui.label(chat::berformat(&p.isi));
                ui.separator();
            }
            return;
        }
        let items = self.announcements();
        if items.is_empty() {
            ui.label(RichText::new("Belum ada pengumuman.").color(theme::muted()));
            return;
        }
        for p in items.iter().take(maks) {
            ui.label(chat::berformat(&p.isi));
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

    fn isi_laci(&mut self, ui: &mut egui::Ui) {
        let server_items = self.announcements().to_vec();
        let total = self.pesan.len() + server_items.len();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Pengumuman").size(22.0).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{total} pesan"))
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
            let boleh_ubah = self.pengumuman_pending == 0 && self.dihapus.is_none();
            if ui
                .add_enabled_ui(boleh_ubah, |ui| chat::kotak_ketik(ui, &mut self.draf))
                .inner
            {
                let ada = !self.draf.trim().is_empty();
                self.draf = self.draf.trim().to_string();
                self.kirim();
                if ada {
                    self.terkirim = Some((0, ui.input(|i| i.time)));
                }
            }
            if let Some(e) = &self.pengumuman_error {
                ui.label(e);
            }
            if let Some(e) = &self.pengumuman_sheet_error {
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
                        if self.pesan.is_empty() && server_items.is_empty() {
                            ui.label(RichText::new("Belum ada pengumuman.").color(theme::muted()));
                        }
                        for p in server_items.iter().rev() {
                            ui.scope(|ui| {
                                chat::gelembung_readonly(ui, &p.isi, None);
                            });
                        }
                        let now = ui.input(|i| i.time);
                        let mut diklik = None;
                        let boleh_hapus =
                            self.pengumuman_pending == 0 && self.dihapus.is_none();
                        for (i, p) in self.pesan.iter().enumerate().rev() {
                            let umur = self
                                .terkirim
                                .filter(|(index, _)| *index == i)
                                .map(|(_, sent_at)| (now - sent_at) as f32);
                            let k = self
                                .dihapus
                                .filter(|(n, _)| *n == i)
                                .map_or(0.0, |(_, s)| ((now - s) as f32 / 0.28).min(1.0));
                            let geser = egui::vec2(k * k * 260.0, 0.0);
                            let mut balon = |ui: &mut egui::Ui| {
                                ui.multiply_opacity(1.0 - k);
                                if ui
                                    .add_enabled_ui(boleh_hapus, |ui| {
                                        chat::gelembung(ui, &p.isi, umur, i)
                                    })
                                    .inner
                                {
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
                                if self.pengumuman_pending == 0 && i < self.pesan.len() {
                                    let item = self.pesan.remove(i);
                                    if let Some(row) = item.row {
                                        self.sampah.push((i, item.clone()));
                                        self.waktu_hapus = now;
                                        self.pengumuman_pending += 1;
                                        self.start_pengumuman_delete(i, item, row);
                                        self.simpan();
                                    } else {
                                        self.pesan.insert(i, item);
                                        self.pengumuman_sheet_error = Some(
                                            "Pesan belum tersinkron ke Google Sheets, jadi belum bisa dihapus."
                                                .to_string(),
                                        );
                                    }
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

    pub fn show(&mut self, ui: &mut egui::Ui, exit_label: &str) -> bool {
        self.ensure_loaded();
        self.poll(ui.ctx());

        let mut keluar = false;
        let mut clicked_refresh = false;
        let mut newly_selected_nrp: Option<String> = None;

        let students_snapshot: Vec<MonitoringStudentSummary> = self
            .overview
            .as_ref()
            .map(|o| o.students.clone())
            .unwrap_or_default();

        let bar = egui::Frame::new()
            .fill(theme::sidebar_bg())
            .inner_margin(Margin::symmetric(20, 10));
        egui::Panel::top("mon_top").frame(bar).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Monitor cepat").size(20.0).strong());
                ui.add_space(16.0);

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    keluar = theme::secondary_button(ui, exit_label).clicked();
                    ui.add_space(8.0);
                    theme::theme_switch(ui);
                    ui.add_space(8.0);
                    let refreshing = self.overview_rx.is_some() || self.logbooks_rx.is_some();
                    let label = if refreshing {
                        "Memuat…"
                    } else {
                        "Muat ulang"
                    };
                    if ui
                        .add_enabled(!refreshing, egui::Button::new(label))
                        .clicked()
                    {
                        clicked_refresh = true;
                    }
                    ui.add_space(12.0);

                    let remaining = ui.available_width().max(80.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(remaining, 28.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            egui::ScrollArea::horizontal()
                                .id_salt("mon_student_tabs")
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        if students_snapshot.is_empty() {
                                            let placeholder = if self.overview_rx.is_some() {
                                                "Memuat daftar mahasiswa…"
                                            } else {
                                                "Belum ada mahasiswa tersinkron"
                                            };
                                            ui.label(
                                                RichText::new(placeholder)
                                                    .size(12.5)
                                                    .color(theme::muted()),
                                            );
                                        } else {
                                            for student in &students_snapshot {
                                                let selected = self.selected_nrp.as_deref()
                                                    == Some(student.nrp.as_str());
                                                let resp = ui
                                                    .selectable_label(
                                                        selected,
                                                        student.nama.as_str(),
                                                    )
                                                    .on_hover_text(format!("NRP {}", student.nrp));
                                                if resp.clicked() && !selected {
                                                    newly_selected_nrp = Some(student.nrp.clone());
                                                }
                                            }
                                        }
                                    });
                                });
                        },
                    );
                });
            });
        });

        if clicked_refresh {
            self.refresh();
        }
        if let Some(nrp) = newly_selected_nrp {
            self.selected_nrp = Some(nrp.clone());
            self.logbooks.clear();
            self.logbooks_pagination = None;
            self.logbooks_error = None;
            self.muncul = Some(ui.input(|i| i.time));
            let week = self.filter_week;
            let query = self.search_query.clone();
            self.start_logbooks_fetch(nrp, week, query);
        }

        self.gerakkan_pegas(ui);
        let lebar = self.lebar.max(0.0);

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
                        .interact(strip, ui.scope_id().with("tarik"), egui::Sense::drag())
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
        let mut retry_overview = false;
        let mut retry_logbooks = false;
        let mut apply_filter_now = false;
        let mut attachment_action = None;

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

                                if let Some(err) = &self.overview_error {
                                    theme::window_card(ui, "Gagal memuat data terpusat", None, |ui| {
                                        ui.label(RichText::new(err).color(theme::text()));
                                        ui.add_space(6.0);
                                        if theme::secondary_button(ui, "Coba lagi").clicked() {
                                            retry_overview = true;
                                        }
                                    });
                                }

                                if let Some(overview) = &self.overview {
                                    if overview.meta.partial && !overview.meta.warnings.is_empty() {
                                        theme::window_card(ui, "Status sinkronisasi", None, |ui| {
                                            for warning in &overview.meta.warnings {
                                                ui.label(
                                                    RichText::new(warning)
                                                        .size(12.0)
                                                        .color(theme::muted()),
                                                );
                                            }
                                        });
                                    }
                                }

                                let active_student = self
                                    .overview
                                    .as_ref()
                                    .and_then(|o| {
                                        let nrp = self.selected_nrp.as_deref()?;
                                        o.students.iter().find(|s| s.nrp == nrp)
                                    });

                                let Some(student) = active_student else {
                                    if self.overview_rx.is_some() {
                                        theme::window_card(ui, "Memuat data", None, |ui| {
                                            ui.label(
                                                RichText::new(
                                                    "Menghubungi Monitoring API untuk memuat daftar mahasiswa KP…",
                                                )
                                                .color(theme::muted()),
                                            );
                                        });
                                    } else if self.overview_error.is_none() {
                                        theme::window_card(ui, "Belum ada data mahasiswa", None, |ui| {
                                            ui.label(
                                                RichText::new(
                                                    "Server Monitoring API aktif, tetapi belum ada data logbook mahasiswa yang tersinkron.",
                                                )
                                                .color(theme::muted()),
                                            );
                                            ui.add_space(6.0);
                                            if theme::secondary_button(ui, "Muat ulang").clicked() {
                                                retry_overview = true;
                                            }
                                        });
                                    }
                                    return;
                                };

                                let distinct_weeks = self
                                    .logbooks
                                    .iter()
                                    .map(|e| e.minggu)
                                    .collect::<BTreeSet<_>>()
                                    .len();
                                let sync_label = match student.sync_state.as_str() {
                                    "synced" => "Tersinkron",
                                    "partial" => "Parsial",
                                    "error" => "Gagal",
                                    _ => "Menunggu",
                                };

                                ui.columns(3, |c| {
                                    pop(&mut c[0], 0, umur, |ui| {
                                        theme::window_card(ui, "Logbook", None, |ui| {
                                            ui.label(
                                                RichText::new(student.logbook_count.to_string())
                                                    .size(30.0)
                                                    .strong(),
                                            );
                                        });
                                    });
                                    pop(&mut c[1], 1, umur, |ui| {
                                        theme::window_card(ui, "Minggu terisi", None, |ui| {
                                            let val = if self.logbooks_rx.is_some()
                                                && self.logbooks.is_empty()
                                            {
                                                "—".to_string()
                                            } else {
                                                distinct_weeks.to_string()
                                            };
                                            ui.label(RichText::new(val).size(30.0).strong());
                                        });
                                    });
                                    pop(&mut c[2], 2, umur, |ui| {
                                        theme::window_card(ui, "Status sync", None, |ui| {
                                            ui.label(RichText::new(sync_label).size(24.0).strong());
                                        });
                                    });
                                });

                                if let Some(overview) = &self.overview {
                                    pop(ui, 3, umur, |ui| {
                                        theme::window_card(ui, "Logbook baru diposting", None, |ui| {
                                            if overview.recent_logbooks.is_empty() {
                                                ui.label(
                                                    RichText::new("Belum ada entri logbook.")
                                                        .color(theme::muted()),
                                                );
                                            } else {
                                                for item in &overview.recent_logbooks {
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "{}, {}",
                                                            item.nama, item.tanggal
                                                        ))
                                                        .strong(),
                                                    );
                                                    ui.label(
                                                        RichText::new(&item.kegiatan_preview)
                                                            .color(theme::muted()),
                                                    );
                                                }
                                            }
                                        });
                                    });
                                }

                                pop(ui, 4, umur, |ui| {
                                    egui::CollapsingHeader::new("Semua logbook")
                                        .default_open(true)
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label("Minggu:");
                                                let current_label = self
                                                    .filter_week
                                                    .map(|w| w.to_string())
                                                    .unwrap_or_else(|| "Semua".to_string());
                                                egui::ComboBox::from_id_salt("mon_week_filter")
                                                    .selected_text(current_label)
                                                    .show_ui(ui, |ui| {
                                                        if ui
                                                            .selectable_value(
                                                                &mut self.filter_week,
                                                                None,
                                                                "Semua",
                                                            )
                                                            .changed()
                                                        {
                                                            apply_filter_now = true;
                                                        }
                                                        for w in 1..=24 {
                                                            if ui
                                                                .selectable_value(
                                                                    &mut self.filter_week,
                                                                    Some(w),
                                                                    w.to_string(),
                                                                )
                                                                .changed()
                                                            {
                                                                apply_filter_now = true;
                                                            }
                                                        }
                                                    });

                                                ui.add_space(8.0);
                                                ui.label("Cari:");
                                                let resp = ui.add(
                                                    egui::TextEdit::singleline(
                                                        &mut self.search_query,
                                                    )
                                                    .hint_text("Kegiatan, mata kuliah, atau tanggal")
                                                    .desired_width(260.0),
                                                );
                                                if resp.lost_focus()
                                                    && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                                {
                                                    apply_filter_now = true;
                                                }
                                                if ui.button("Filter").clicked() {
                                                    apply_filter_now = true;
                                                }
                                            });
                                            ui.add_space(8.0);

                                            if let Some(err) = &self.logbooks_error {
                                                ui.horizontal(|ui| {
                                                    ui.label(
                                                        RichText::new(err)
                                                            .size(12.5)
                                                            .color(theme::text()),
                                                    );
                                                    if theme::secondary_button(ui, "Coba lagi")
                                                        .clicked()
                                                    {
                                                        retry_logbooks = true;
                                                    }
                                                });
                                                ui.add_space(6.0);
                                            }

                                            if self.logbooks_rx.is_some()
                                                && self.logbooks.is_empty()
                                            {
                                                ui.label(
                                                    RichText::new("Memuat riwayat logbook…")
                                                        .size(12.5)
                                                        .color(theme::muted()),
                                                );
                                            } else {
                                                render_monitoring_logbook_table(
                                                    ui,
                                                    &student.nrp,
                                                    &self.logbooks,
                                                    self.attachment_loading,
                                                    &mut attachment_action,
                                                );
                                                if let Some(message) = &self.attachment_error {
                                                    ui.label(
                                                        RichText::new(message)
                                                            .size(11.5)
                                                            .color(theme::text()),
                                                    );
                                                }
                                                if let Some(message) = &self.attachment_notice {
                                                    ui.label(
                                                        RichText::new(message)
                                                            .size(11.5)
                                                            .color(theme::muted()),
                                                    );
                                                }
                                                if let Some(pg) = &self.logbooks_pagination {
                                                    if pg.has_more {
                                                        ui.add_space(6.0);
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "Menampilkan {} dari {} entri terbaru. Gunakan filter minggu atau pencarian untuk mempersempit.",
                                                                self.logbooks.len(),
                                                                pg.total
                                                            ))
                                                            .size(11.5)
                                                            .color(theme::dim()),
                                                        );
                                                    }
                                                }
                                                ui.add_space(4.0);
                                                ui.label(
                                                    RichText::new(
                                                        "Data bersifat read-only dari database terpusat Monitoring API.",
                                                    )
                                                    .size(11.5)
                                                    .color(theme::dim()),
                                                );
                                            }
                                        });
                                });

                                pop(ui, 5, umur, |ui| {
                                    egui::CollapsingHeader::new("Identitas mahasiswa").show(
                                        ui,
                                        |ui| {
                                            let tahun = student
                                                .tahun_akademik
                                                .as_deref()
                                                .unwrap_or("—");
                                            let semester =
                                                student.semester.as_deref().unwrap_or("—");
                                            let synced = student
                                                .last_synced_at
                                                .as_deref()
                                                .unwrap_or("Belum pernah");
                                            let rows = [
                                                ("Nama", student.nama.as_str()),
                                                ("NRP", student.nrp.as_str()),
                                                ("Tahun akademik", tahun),
                                                ("Semester", semester),
                                                ("Terakhir sinkron", synced),
                                                ("Status", sync_label),
                                            ];
                                            crate::ui::app::tables::render_bordered_kv_table(
                                                ui,
                                                "A. BIODATA MAHASISWA",
                                                &rows,
                                                160.0,
                                                theme::text(),
                                                theme::text(),
                                                theme::surface_top(),
                                                theme::surface_bottom(),
                                                theme::border_strong(),
                                            );
                                        },
                                    );
                                });
                            });
                        });
                    });
            })
            .response
            .rect;

        if retry_overview {
            self.refresh();
        }
        if retry_logbooks || apply_filter_now {
            if let Some(nrp) = self.selected_nrp.clone() {
                let desired = (
                    nrp.clone(),
                    self.filter_week,
                    self.search_query.trim().to_string(),
                );
                if retry_logbooks || self.applied_filter.as_ref() != Some(&desired) {
                    self.start_logbooks_fetch(nrp, desired.1, desired.2);
                }
            }
        }
        if let Some((nrp, id, kind, title)) = attachment_action {
            self.start_attachment_fetch(nrp, id, kind, title);
        }
        self.render_foto_viewer(ui.ctx());

        let pegang_tab = self.seret.is_some() && self.seret_dari_tab;
        if pegang_tab || (self.target <= 0.0 && self.seret.is_none()) {
            let kanan = ui.ctx().content_rect().right();
            let pantul = (-self.lebar).max(0.0) * 0.6;
            let tab = chat::tab_pengumuman(ui, kanan - lebar, pusat.center().y, pantul);
            self.atur_seret(ui, &tab, true);
            if tab.clicked() {
                self.target = self.lebar_buka;
            }
        }
        keluar
    }
}

fn render_monitoring_logbook_table(
    ui: &mut egui::Ui,
    nrp: &str,
    entries: &[MonitoringLogbookEntry],
    loading: Option<(i64, MonitoringAttachmentKind)>,
    attachment_action: &mut Option<(String, i64, MonitoringAttachmentKind, String)>,
) {
    if entries.is_empty() {
        ui.label(
            RichText::new("Belum ada entri logbook yang cocok.")
                .size(12.5)
                .color(theme::dim()),
        );
        return;
    }

    let min_table_width = 760.0_f32;
    let available = ui.available_width();
    let table_width = available.max(min_table_width);
    let need_scroll = available + 1.0 < min_table_width;

    let col_specs: [(f32, f32); 8] = [
        (44.0, 0.0),  // No
        (68.0, 0.0),  // Minggu
        (102.0, 0.0), // Tanggal
        (108.0, 0.0), // Jam
        (0.0, 3.0),   // Kegiatan (flex)
        (0.0, 1.2),   // Mata kuliah (flex)
        (74.0, 0.0),  // Buku KP
        (70.0, 0.0),  // Foto
    ];
    let headers = [
        ("No", egui::Align::Center),
        ("Minggu", egui::Align::Center),
        ("Tanggal", egui::Align::Center),
        ("Jam", egui::Align::Center),
        ("Kegiatan", egui::Align::LEFT),
        ("Mata kuliah", egui::Align::LEFT),
        ("Buku KP", egui::Align::Center),
        ("Foto", egui::Align::Center),
    ];

    let cell_pad_x = 10.0;
    let row_pad_y = 12.0;
    let header_h = 38.0;
    let min_row_h = 44.0;
    let border = egui::Stroke::new(1.0, theme::border());
    let divider = egui::Stroke::new(0.75, theme::border());
    let body_font = egui::FontId::proportional(12.5);
    let meta_font = egui::FontId::proportional(12.0);
    let hdr_font = egui::FontId::proportional(11.5);

    let mut draw_table = |ui: &mut egui::Ui| {
        let fixed_sum: f32 = col_specs.iter().map(|(f, _)| *f).sum();
        let flex_sum: f32 = col_specs.iter().map(|(_, w)| *w).sum();
        let leftover = (table_width - fixed_sum).max(0.0);
        let mut x = 0.0;
        let spans: Vec<(f32, f32)> = col_specs
            .iter()
            .map(|(fixed, weight)| {
                let w = if *fixed > 0.0 {
                    *fixed
                } else {
                    leftover * (*weight / flex_sum)
                };
                let span = (x, w);
                x += w;
                span
            })
            .collect();

        let kegiatan_wrap_w = (spans[4].1 - cell_pad_x * 2.0).max(60.0);
        let matkul_wrap_w = (spans[5].1 - cell_pad_x * 2.0).max(60.0);

        let measured: Vec<(
            std::sync::Arc<egui::Galley>,
            std::sync::Arc<egui::Galley>,
            f32,
        )> = ui.fonts_mut(|fonts| {
            entries
                .iter()
                .map(|entry| {
                    let matkul = if entry.mata_kuliah.trim().is_empty() {
                        "—"
                    } else {
                        entry.mata_kuliah.as_str()
                    };
                    let kg = fonts.layout(
                        entry.kegiatan.clone(),
                        body_font.clone(),
                        theme::text(),
                        kegiatan_wrap_w,
                    );
                    let mg = fonts.layout(
                        matkul.to_string(),
                        meta_font.clone(),
                        theme::muted(),
                        matkul_wrap_w,
                    );
                    let h = (kg.size().y.max(mg.size().y) + row_pad_y * 2.0).max(min_row_h);
                    (kg, mg, h)
                })
                .collect()
        });

        let total_h = header_h + measured.iter().map(|(_, _, h)| *h).sum::<f32>();
        let (table_rect, _) =
            ui.allocate_exact_size(Vec2::new(table_width, total_h), egui::Sense::hover());
        let painter = ui.painter_at(table_rect);
        let radius = egui::CornerRadius::same(6);
        painter.rect_filled(table_rect, radius, theme::surface_top());

        // Header
        let hdr_rect = egui::Rect::from_min_size(table_rect.min, Vec2::new(table_width, header_h));
        painter.rect_filled(
            hdr_rect,
            egui::CornerRadius {
                nw: 6,
                ne: 6,
                sw: 0,
                se: 0,
            },
            theme::surface_bottom(),
        );
        for (idx, (header, align)) in headers.into_iter().enumerate() {
            let (dx, w) = spans[idx];
            let (cx, anchor) = match align {
                egui::Align::Center => (
                    table_rect.left() + dx + w * 0.5,
                    egui::Align2::CENTER_CENTER,
                ),
                _ => (
                    table_rect.left() + dx + cell_pad_x,
                    egui::Align2::LEFT_CENTER,
                ),
            };
            painter.text(
                egui::pos2(cx, hdr_rect.center().y),
                anchor,
                header,
                hdr_font.clone(),
                theme::muted(),
            );
        }
        painter.hline(hdr_rect.x_range(), hdr_rect.bottom(), border);

        // Rows
        let mut y = hdr_rect.bottom();
        for (idx, (entry, (kg, mg, row_h))) in entries.iter().zip(measured.into_iter()).enumerate()
        {
            let row_rect = egui::Rect::from_min_size(
                egui::pos2(table_rect.left(), y),
                Vec2::new(table_width, row_h),
            );
            let row_bg = if idx % 2 == 1 {
                theme::surface_bottom()
            } else {
                theme::surface_top()
            };
            let row_radius = if idx + 1 == entries.len() {
                egui::CornerRadius {
                    nw: 0,
                    ne: 0,
                    sw: 6,
                    se: 6,
                }
            } else {
                egui::CornerRadius::ZERO
            };
            painter.rect_filled(row_rect, row_radius, row_bg);

            painter.text(
                egui::pos2(
                    table_rect.left() + spans[0].0 + spans[0].1 * 0.5,
                    row_rect.center().y,
                ),
                egui::Align2::CENTER_CENTER,
                format!("{}", idx + 1),
                meta_font.clone(),
                theme::dim(),
            );
            painter.text(
                egui::pos2(
                    table_rect.left() + spans[1].0 + spans[1].1 * 0.5,
                    row_rect.center().y,
                ),
                egui::Align2::CENTER_CENTER,
                entry.minggu.to_string(),
                meta_font.clone(),
                theme::muted(),
            );
            painter.text(
                egui::pos2(
                    table_rect.left() + spans[2].0 + spans[2].1 * 0.5,
                    row_rect.center().y,
                ),
                egui::Align2::CENTER_CENTER,
                &entry.tanggal,
                meta_font.clone(),
                theme::text(),
            );
            painter.text(
                egui::pos2(
                    table_rect.left() + spans[3].0 + spans[3].1 * 0.5,
                    row_rect.center().y,
                ),
                egui::Align2::CENTER_CENTER,
                format!("{}–{}", entry.jam_mulai, entry.jam_selesai),
                meta_font.clone(),
                theme::muted(),
            );
            painter.galley(
                egui::pos2(
                    table_rect.left() + spans[4].0 + cell_pad_x,
                    row_rect.center().y - kg.size().y * 0.5,
                ),
                kg,
                theme::text(),
            );
            painter.galley(
                egui::pos2(
                    table_rect.left() + spans[5].0 + cell_pad_x,
                    row_rect.center().y - mg.size().y * 0.5,
                ),
                mg,
                theme::muted(),
            );
            let file_title = format!("Logbook Minggu {} — {}", entry.minggu, entry.tanggal);
            for (col_idx, kind, has_file, label) in [
                (
                    6,
                    MonitoringAttachmentKind::BukuKp,
                    entry.has_file_progres,
                    "Ambil",
                ),
                (
                    7,
                    MonitoringAttachmentKind::Foto,
                    entry.has_file_foto,
                    "Lihat",
                ),
            ] {
                let center = egui::pos2(
                    table_rect.left() + spans[col_idx].0 + spans[col_idx].1 * 0.5,
                    row_rect.center().y,
                );
                if has_file {
                    let is_loading = loading == Some((entry.id, kind));
                    let busy = loading.is_some();
                    let cell_rect = egui::Rect::from_center_size(center, Vec2::new(58.0, 26.0));
                    let mut cell_ui =
                        ui.new_child(egui::UiBuilder::new().max_rect(cell_rect).layout(
                            egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                        ));
                    cell_ui.set_clip_rect(row_rect.intersect(ui.clip_rect()));
                    if cell_ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(if is_loading { "…" } else { label })
                                .min_size(Vec2::new(56.0, 24.0)),
                        )
                        .clicked()
                    {
                        *attachment_action =
                            Some((nrp.to_string(), entry.id, kind, file_title.clone()));
                    }
                } else {
                    painter.text(
                        center,
                        egui::Align2::CENTER_CENTER,
                        "—",
                        meta_font.clone(),
                        theme::dim(),
                    );
                }
            }

            if idx + 1 < entries.len() {
                painter.hline(row_rect.x_range(), row_rect.bottom(), divider);
            }
            y += row_h;
        }

        for (dx, _) in spans.iter().skip(1) {
            painter.vline(
                table_rect.left() + *dx,
                table_rect.y_range(),
                egui::Stroke::new(0.5, theme::border()),
            );
        }

        painter.rect_stroke(table_rect, radius, border, egui::StrokeKind::Inside);
    };

    if need_scroll {
        egui::ScrollArea::horizontal()
            .id_salt(("mon_logbook_scroll", nrp))
            .auto_shrink([false, true])
            .show(ui, |ui| draw_table(ui));
    } else {
        draw_table(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_restores_latest_deleted_message_in_order() {
        let mut messages = vec![Pengumuman {
            isi: "pesan baru".to_string(),
            row: None,
        }];
        let mut sampah = vec![
            (
                1,
                Pengumuman {
                    isi: "pesan lama".to_string(),
                    row: None,
                },
            ),
            (
                1,
                Pengumuman {
                    isi: "pesan terbaru".to_string(),
                    row: None,
                },
            ),
        ];

        assert_eq!(pulihkan_pesan(&mut messages, &mut sampah), Some(1));
        assert_eq!(messages[1].isi, "pesan terbaru");
        assert_eq!(pulihkan_pesan(&mut messages, &mut sampah), Some(1));
        assert_eq!(
            messages
                .iter()
                .map(|message| message.isi.as_str())
                .collect::<Vec<_>>(),
            vec!["pesan baru", "pesan lama", "pesan terbaru"]
        );
        assert!(sampah.is_empty());
    }
}
