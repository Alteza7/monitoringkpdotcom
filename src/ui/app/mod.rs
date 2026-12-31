mod pages;
mod pens_sync;
pub mod tables;
mod viewers;

use crate::ui::{auth, auth::LoginForm, form::LogbookForm, monitor::Monitor, theme, widgets::LAMA_POP};
use eframe::egui::{self, Margin};
use monitoringkpdotcom::announcements::SheetResponse;
use monitoringkpdotcom::core::models::{Role, Session};
use monitoringkpdotcom::portal;
use monitoringkpdotcom::storage::repository::MockRepository;
use reqwest::Client;
use std::sync::mpsc::{Receiver, Sender};

#[derive(serde::Deserialize)]
struct ProfilFile {
    mahasiswa: Vec<monitoringkpdotcom::core::models::IdentitasKp>,
}

pub(super) fn muat_profil_lokal(nrp: &str) -> Option<monitoringkpdotcom::core::models::IdentitasKp> {
    let raw = std::fs::read_to_string("data/profil.json")
        .map_err(|e| eprintln!("Gagal baca data/profil.json: {e}"))
        .ok()?;
    let file: ProfilFile = serde_json::from_str(&raw)
        .map_err(|e| eprintln!("data/profil.json tidak valid: {e}"))
        .ok()?;
    file.mahasiswa.into_iter().find(|p| p.nrp == nrp)
}

pub(super) fn tanggal_indo(iso: &str) -> String {
    const BULAN: [&str; 12] = [
        "Januari", "Februari", "Maret", "April", "Mei", "Juni",
        "Juli", "Agustus", "September", "Oktober", "November", "Desember",
    ];
    use chrono::Datelike;
    match chrono::NaiveDate::parse_from_str(iso, "%Y-%m-%d") {
        Ok(d) => format!("{} {} {}", d.day(), BULAN[d.month0() as usize], d.year()),
        Err(_) => iso.to_string(),
    }
}

pub(super) const MAX_WEEK: u32 = 24;

pub(super) fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

pub(super) type PensFetchResult = Result<
    (
        Client,
        portal::StudentIdentity,
        Result<(Vec<portal::PortalLogbookEntry>, portal::PortalFormContext), String>,
    ),
    String,
>;

pub(super) enum PensActionResult {
    Submitted {
        week: u32,
        result: Result<
            (
                Vec<portal::PortalLogbookEntry>,
                portal::PortalFormContext,
                Vec<String>,
            ),
            String,
        >,
    },
    Uploaded {
        kind: portal::PortalUploadKind,
        week: u32,
        result: Result<
            (
                Vec<String>,
                Option<Vec<portal::PortalLogbookEntry>>,
                Option<portal::PortalFormContext>,
            ),
            String,
        >,
    },
    Deleted {
        week: u32,
        portal_id: String,
        result: Result<
            (
                Vec<portal::PortalLogbookEntry>,
                portal::PortalFormContext,
                bool,
                Vec<String>,
            ),
            String,
        >,
    },
}

pub(super) enum PensFetchSource {
    Login { username: String, password: String },
    Session(Client, portal::StudentIdentity),
}

pub(super) struct DecodedPortalFoto {
    pub mime_type: String,
    pub byte_len: usize,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub(super) enum PortalFileLoadResult {
    Foto {
        url: String,
        result: Result<DecodedPortalFoto, String>,
    },
    Progres {
        title: String,
        url: String,
        result: Result<portal::PortalProgresFile, String>,
    },
    Cetak {
        title: String,
        url: String,
        result: Result<portal::PortalCetakSheet, String>,
    },
}

pub(super) struct PensBiodata {
    pub pembimbing: String,
    pub tempat_kp: String,
    pub periode_kp: String,
}

pub(super) enum PortalTableAction {
    OpenFoto {
        url: String,
        title: String,
    },
    OpenProgres {
        url: String,
        title: String,
    },
    OpenCetak {
        url: String,
        portal_id: Option<String>,
        title: String,
    },
    DeleteEntry {
        portal_id: String,
        delete_params: Option<portal::PortalDeleteParams>,
        title: String,
    },
}

pub(super) struct CetakViewerState {
    pub title: String,
    pub url: String,
    pub portal_id: Option<String>,
    pub loading: bool,
    pub error: Option<String>,
    pub sheet: Option<portal::PortalCetakSheet>,
    pub saved_path: Option<std::path::PathBuf>,
    pub logo_texture: Option<egui::TextureHandle>,
}

pub(super) struct FotoViewerState {
    pub title: String,
    pub url: String,
    pub loading: bool,
    pub error: Option<String>,
    pub meta: Option<(String, usize, u32, u32)>,
    pub texture: Option<egui::TextureHandle>,
    pub zoom: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NavSection {
    Beranda,
    Logbook,
    Profil,
}

impl NavSection {
    pub(super) const ALL: [NavSection; 3] =
        [NavSection::Beranda, NavSection::Logbook, NavSection::Profil];

    pub(super) fn label(self) -> &'static str {
        match self {
            NavSection::Beranda => "Beranda",
            NavSection::Logbook => "Logbook",
            NavSection::Profil => "Profil",
        }
    }
}

pub struct App {
    pub(super) repo: Option<MockRepository>,
    pub(super) monitor: Monitor,
    pub(super) session: Session,
    pub(super) logged_in: bool,
    pub(super) login: LoginForm,
    pub(super) last_activity: f64,
    pub(super) frame_awal: u8,
    pub(super) active_section: NavSection,
    pub(super) notice: Option<String>,
    pub(super) tampilan: Option<(NavSection, u32, bool)>,
    pub(super) muncul: f64,
    pub(super) umur: Option<f32>,
    pub(super) zoom: theme::Zoom,
    pub(super) logbook_search: String,
    pub(super) pens_connect_rx: Option<Receiver<PensFetchResult>>,
    pub(super) pens_connection: Option<(Client, portal::StudentIdentity)>,
    pub(super) pens_entries: Option<Vec<portal::PortalLogbookEntry>>,
    pub(super) pens_form_ctx: Option<portal::PortalFormContext>,
    pub(super) pens_form: LogbookForm,
    pub(super) pens_pending_submit: Option<portal::PortalLogbookSubmission>,
    pub(super) pens_delete_confirm: Option<(String, Option<portal::PortalDeleteParams>, String)>,
    pub(super) pens_upload_pdf_path: String,
    pub(super) pens_upload_foto_path: String,
    pub(super) pens_submit_rx: Option<Receiver<PensActionResult>>,
    pub(super) file_picker_rx: Option<Receiver<(portal::PortalUploadKind, Option<String>)>>,
    pub(super) pens_week: u32,
    pub(super) minggu_pilih: u32,
    pub(super) minggu_diubah: f64,
    pub(super) pens_message: Option<String>,
    pub(super) portal_file_rx: Option<Receiver<PortalFileLoadResult>>,
    pub(super) foto_viewer: Option<FotoViewerState>,
    pub(super) cetak_viewer: Option<CetakViewerState>,
    pub(super) progres_loading_url: Option<String>,
    pub(super) pens_biodata: Option<PensBiodata>,
    pub(super) pens_biodata_rx: Option<Receiver<Result<PensBiodata, String>>>,
    pub(super) pens_biodata_attempted: bool,
    /// Identitas KP dari data/mock_db_2.json, hanya bila NRP-nya cocok.
    pub(super) profil_lokal: Option<monitoringkpdotcom::core::models::IdentitasKp>,
}

impl App {
    pub fn new(
        pengumuman_tx: Sender<SheetResponse>,
        pengumuman_rx: Receiver<SheetResponse>,
    ) -> Self {
        Self::new_with_pengumuman_pending(pengumuman_tx, pengumuman_rx, 1)
    }

    fn new_with_pengumuman_pending(
        pengumuman_tx: Sender<SheetResponse>,
        pengumuman_rx: Receiver<SheetResponse>,
        pengumuman_pending: usize,
    ) -> Self {
        Self {
            repo: None,
            monitor: Monitor::load(pengumuman_tx, pengumuman_rx, pengumuman_pending),
            session: Session::guest(),
            logged_in: false,
            login: LoginForm::default(),
            last_activity: 0.0,
            frame_awal: 0,
            active_section: NavSection::Beranda,
            notice: None,
            tampilan: None,
            muncul: 0.0,
            umur: None,
            zoom: theme::Zoom::load(),
            logbook_search: String::new(),
            pens_connect_rx: None,
            pens_connection: None,
            pens_entries: None,
            pens_form_ctx: None,
            pens_form: LogbookForm::new(&today()),
            pens_pending_submit: None,
            pens_delete_confirm: None,
            pens_upload_pdf_path: String::new(),
            pens_upload_foto_path: String::new(),
            pens_submit_rx: None,
            file_picker_rx: None,
            pens_week: 1,
            minggu_pilih: 1,
            minggu_diubah: 0.0,
            pens_message: None,
            portal_file_rx: None,
            foto_viewer: None,
            cetak_viewer: None,
            progres_loading_url: None,
            pens_biodata: None,
            pens_biodata_rx: None,
            pens_biodata_attempted: false,
            profil_lokal: None,
        }
    }

    pub(super) fn logout(&mut self) {
        let zoom = std::mem::replace(&mut self.zoom, theme::Zoom::load());
        let frame_awal = self.frame_awal;
        let (pengumuman_tx, pengumuman_rx, pengumuman_pending) =
            self.monitor.take_pengumuman_channel();
        *self =
            Self::new_with_pengumuman_pending(pengumuman_tx, pengumuman_rx, pengumuman_pending);
        self.zoom = zoom;
        self.frame_awal = frame_awal;
    }

    pub(super) fn reload_week(&mut self, week: u32) {
        if let Some((client, identity)) = self.pens_connection.clone() {
            self.pens_week = week;
            self.start_pens_fetch(PensFetchSource::Session(client, identity), week);
        }
    }

    pub(super) fn sibuk(&self) -> bool {
        self.pens_connect_rx.is_some() || self.pens_submit_rx.is_some()
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll_pens_connection(ui.ctx());
        self.poll_pens_biodata(ui.ctx());
        self.poll_pens_submit(ui.ctx());
        self.poll_portal_file(ui.ctx());
        self.poll_file_picker(ui.ctx());
        self.zoom.atur(ui.ctx());
        if self.frame_awal < 10 {
            self.frame_awal += 1;
            theme::sync_title_bar(ui.ctx(), self.frame_awal);
            if self.frame_awal == 3 {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Maximized(true));
            }
        }
        let (now, active) = ui.input(|i| (i.time, !i.events.is_empty()));
        let limit = f64::from(self.session.timeout_minutes) * 60.0;
        if self.logged_in && self.session.role != Role::Tamu && now - self.last_activity > limit {
            self.logout();
            self.login.error = Some("Sesi habis, silakan masuk lagi.".to_string());
        }
        if active {
            self.last_activity = now;
        }

        if !self.logged_in {
            let busy = self.pens_connect_rx.is_some();
            match auth::login_screen(ui, &mut self.login, busy) {
                Some(auth::LoginAction::OpenMonitoring) => {
                    self.pens_connect_rx = None;
                    self.login = LoginForm::default();
                    self.session = Session::guest();
                    self.logged_in = true;
                    self.last_activity = now;
                    self.monitor.refresh();
                }
                Some(auth::LoginAction::Submit(c)) => {
                    if c.username.is_empty() || c.password.is_empty() {
                        self.login.error = Some("Isi username dan password PENS.".to_string());
                    } else {
                        self.start_pens_fetch(
                            PensFetchSource::Login {
                                username: c.username,
                                password: c.password,
                            },
                            self.pens_week,
                        );
                    }
                }
                None => {}
            }
            return;
        }

        self.monitor.poll(ui.ctx());
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs(30));

        if self.session.role == Role::Tamu {
            if self.monitor.show(ui, "Keluar") {
                self.logout();
            }
            theme::paint_fade(ui.ctx());
            return;
        }

        self.render_tabs(ui);
        if !self.logged_in {
            return;
        }

        // Ikut pop lagi saat data portal selesai dimuat
        let kunci = (
            self.active_section,
            self.pens_week,
            self.pens_entries.is_some(),
        );
        if self.tampilan != Some(kunci) {
            self.tampilan = Some(kunci);
            self.muncul = now;
        }
        self.umur = Some((now - self.muncul) as f32).filter(|u| *u < LAMA_POP);
        if self.umur.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(16));
        }

        let central_frame = egui::Frame::new()
            .fill(theme::bg())
            .inner_margin(Margin::symmetric(24, 20));
        egui::CentralPanel::default()
            .frame(central_frame)
            .show(ui, |ui| {
                theme::draw_dot_grid(ui.painter(), ui.max_rect().expand(24.0));
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let max_content = if self.active_section == NavSection::Logbook {
                            1160.0
                        } else {
                            900.0
                        };
                        let side =
                            ((ui.available_width() - max_content) * 0.5).clamp(0.0, 127.0) as i8;
                        egui::Frame::new()
                            .inner_margin(Margin::symmetric(side, 0))
                            .show(ui, |ui| {
                                self.render_notice(ui);
                                match self.active_section {
                                    NavSection::Beranda => self.render_beranda(ui),
                                    NavSection::Logbook => self.render_logbook(ui),
                                    NavSection::Profil => self.render_profil(ui),
                                }
                            });
                    });
            });

        self.render_foto_viewer(ui.ctx());
        self.render_cetak_viewer(ui.ctx());
        self.render_pens_delete_modal(ui.ctx());
        theme::paint_fade(ui.ctx());
    }
}
