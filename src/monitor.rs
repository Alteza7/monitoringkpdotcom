use crate::monitoring_api_client::{self, FetchOutcome};
use crate::monitoring_types::{
    MonitoringAnnouncement, MonitoringLogbookEntry, MonitoringOverviewResponse,
    MonitoringPagination, MonitoringStudentSummary,
};
use crate::theme;
use crate::widgets::pop;
use eframe::egui::{self, Color32, Margin, RichText, Vec2};
use std::collections::BTreeSet;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

const LEBAR_AWAL: f32 = 360.0;
const LEBAR_MIN: f32 = 300.0;
const LEBAR_MAKS: f32 = 560.0;
const DEFAULT_LOGBOOK_LIMIT: usize = 200;

type OverviewResult = Result<FetchOutcome<MonitoringOverviewResponse>, String>;
type LogbooksResult = (
    u64,
    String,
    Result<crate::monitoring_types::MonitoringStudentLogbooksResponse, String>,
);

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
}

impl Monitor {
    pub fn load() -> Self {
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
        }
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

    pub fn poll(&mut self, ctx: &egui::Context) {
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
                                self.selected_nrp =
                                    data.students.first().map(|s| s.nrp.clone());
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
                    self.overview_error =
                        Some("Proses pengambilan data Monitoring API berhenti tiba-tiba.".to_string());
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
                    if seq == self.logbooks_seq && self.selected_nrp.as_deref() == Some(nrp.as_str())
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
                    self.logbooks_error =
                        Some("Proses pengambilan logbook mahasiswa berhenti tiba-tiba.".to_string());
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
        let items = self.announcements();
        if items.is_empty() {
            let msg = if self.overview_rx.is_some() {
                "Memuat pengumuman…"
            } else {
                "Belum ada pengumuman."
            };
            ui.label(RichText::new(msg).color(theme::muted()));
            return;
        }
        for p in items.iter().take(maks) {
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

    fn isi_laci(&self, ui: &mut egui::Ui) {
        let items = self.announcements();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Pengumuman").size(22.0).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{} pesan", items.len()))
                        .size(12.0)
                        .color(theme::muted()),
                );
            });
        });
        ui.add_space(4.0);
        ui.label(
            RichText::new("Mode baca saja (sumber terpusat)")
                .size(11.5)
                .color(theme::dim()),
        );
        ui.separator();
        ui.add_space(8.0);

        egui::ScrollArea::vertical()
            .id_salt("mon_feed_readonly")
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 14.0;
                ui.add_space(4.0);
                if items.is_empty() {
                    let msg = if self.overview_rx.is_some() {
                        "Memuat pengumuman…"
                    } else {
                        "Belum ada pengumuman."
                    };
                    ui.label(RichText::new(msg).color(theme::muted()));
                } else {
                    for p in items.iter().rev() {
                        ui.scope(|ui| {
                            crate::chat::gelembung_readonly(ui, &p.isi, None);
                        });
                    }
                }
                ui.add_space(4.0);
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
                                                    .selectable_label(selected, student.nama.as_str())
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
                                            if let Some(ts) = &student.last_synced_at {
                                                ui.label(
                                                    RichText::new(ts)
                                                        .size(11.0)
                                                        .color(theme::dim()),
                                                );
                                            }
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
                                                );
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
                                            ui.label(format!("Nama: {}", student.nama));
                                            ui.label(format!("NRP: {}", student.nrp));
                                            ui.label(format!(
                                                "Tahun akademik: {}",
                                                student
                                                    .tahun_akademik
                                                    .as_deref()
                                                    .unwrap_or("—")
                                            ));
                                            ui.label(format!(
                                                "Semester: {}",
                                                student.semester.as_deref().unwrap_or("—")
                                            ));
                                            ui.label(format!(
                                                "Terakhir sinkron: {}",
                                                student
                                                    .last_synced_at
                                                    .as_deref()
                                                    .unwrap_or("Belum pernah")
                                            ));
                                            ui.label(format!("Status: {sync_label}"));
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
                let desired = (nrp.clone(), self.filter_week, self.search_query.trim().to_string());
                if retry_logbooks || self.applied_filter.as_ref() != Some(&desired) {
                    self.start_logbooks_fetch(nrp, desired.1, desired.2);
                }
            }
        }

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
        keluar
    }
}

fn render_monitoring_logbook_table(
    ui: &mut egui::Ui,
    nrp: &str,
    entries: &[MonitoringLogbookEntry],
) {
    if entries.is_empty() {
        ui.label(
            RichText::new("Belum ada entri logbook yang cocok.")
                .size(12.5)
                .color(theme::dim()),
        );
        return;
    }

    let gap = 10.0;
    let available = ui.available_width();
    let ratios = [0.04, 0.08, 0.12, 0.13, 0.33, 0.12, 0.09, 0.09];
    let content_width = (available - gap * (ratios.len() - 1) as f32).max(0.0);
    let widths: Vec<f32> = ratios.iter().map(|r| content_width * r).collect();

    egui::Grid::new(("mon_logbook_grid", nrp))
        .num_columns(8)
        .spacing([gap, 10.0])
        .show(ui, |ui| {
            for (idx, header) in [
                "No",
                "Minggu",
                "Tanggal",
                "Jam",
                "Kegiatan",
                "Mata kuliah",
                "File Progres",
                "File Foto",
            ]
            .into_iter()
            .enumerate()
            {
                mon_cell(ui, widths[idx], header, 13.5, theme::muted(), true);
            }
            ui.end_row();

            for (idx, entry) in entries.iter().enumerate() {
                mon_cell(
                    ui,
                    widths[0],
                    &format!("{}", idx + 1),
                    13.0,
                    theme::dim(),
                    false,
                );
                mon_cell(
                    ui,
                    widths[1],
                    &entry.minggu.to_string(),
                    13.0,
                    theme::muted(),
                    false,
                );
                mon_cell(ui, widths[2], &entry.tanggal, 13.0, theme::text(), false);
                mon_cell(
                    ui,
                    widths[3],
                    &format!("{}–{}", entry.jam_mulai, entry.jam_selesai),
                    13.0,
                    theme::muted(),
                    false,
                );
                mon_cell(ui, widths[4], &entry.kegiatan, 13.0, theme::text(), false);
                let matkul = if entry.mata_kuliah.trim().is_empty() {
                    "—"
                } else {
                    entry.mata_kuliah.as_str()
                };
                mon_cell(ui, widths[5], matkul, 13.0, theme::muted(), false);
                mon_cell(
                    ui,
                    widths[6],
                    if entry.has_file_progres { "Ada" } else { "—" },
                    12.5,
                    theme::muted(),
                    false,
                );
                mon_cell(
                    ui,
                    widths[7],
                    if entry.has_file_foto { "Ada" } else { "—" },
                    12.5,
                    theme::muted(),
                    false,
                );
                ui.end_row();
            }
        });
}

fn mon_cell(ui: &mut egui::Ui, width: f32, text: &str, size: f32, color: Color32, strong: bool) {
    let mut label = RichText::new(text).size(size).color(color);
    if strong {
        label = label.strong();
    }
    ui.add_sized(
        [width, 0.0],
        egui::Label::new(label).wrap().halign(egui::Align::LEFT),
    );
}
