use crate::auth::{self, LoginForm};
use crate::form::LogbookForm;
use crate::models::{Role, Session};
use crate::monitor::Monitor;
use crate::repository::MockRepository;
use crate::theme;
use crate::widgets::pop;
use eframe::egui::{self, Color32, Margin, RichText, Stroke, Vec2};
use reqwest::Client;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

type PensFetchResult = Result<
    (
        Client,
        crate::portal::StudentIdentity,
        Result<
            (
                Vec<crate::portal::PortalLogbookEntry>,
                crate::portal::PortalFormContext,
            ),
            String,
        >,
    ),
    String,
>;

enum PensActionResult {
    Submitted {
        week: u32,
        result: Result<
            (
                Vec<crate::portal::PortalLogbookEntry>,
                crate::portal::PortalFormContext,
                Vec<String>,
            ),
            String,
        >,
    },
    Uploaded {
        kind: crate::portal::PortalUploadKind,
        week: u32,
        result: Result<
            (
                Vec<String>,
                Option<Vec<crate::portal::PortalLogbookEntry>>,
                Option<crate::portal::PortalFormContext>,
            ),
            String,
        >,
    },
    Deleted {
        week: u32,
        portal_id: String,
        result: Result<
            (
                Vec<crate::portal::PortalLogbookEntry>,
                crate::portal::PortalFormContext,
                bool,
                Vec<String>,
            ),
            String,
        >,
    },
}

enum PensFetchSource {
    Login { username: String, password: String },
    Session(Client, crate::portal::StudentIdentity),
}

struct DecodedPortalFoto {
    mime_type: String,
    byte_len: usize,
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

enum PortalFileLoadResult {
    Foto {
        url: String,
        result: Result<DecodedPortalFoto, String>,
    },
    Progres {
        title: String,
        url: String,
        result: Result<crate::portal::PortalProgresFile, String>,
    },
    Cetak {
        title: String,
        url: String,
        result: Result<crate::portal::PortalCetakSheet, String>,
    },
}

struct PensBiodata {
    pembimbing: String,
    tempat_kp: String,
    periode_kp: String,
}

#[derive(serde::Deserialize)]
struct ProfilFile {
    identitas: crate::models::IdentitasKp,
}

fn muat_profil_lokal(nrp: &str) -> Option<crate::models::IdentitasKp> {
    let raw = std::fs::read_to_string(format!("data/mock_db_2.json")).ok()?;
    let file: ProfilFile = serde_json::from_str(&raw).ok()?;
    (file.identitas.nrp == nrp).then_some(file.identitas)
}

fn tanggal_indo(iso: &str) -> String {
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

enum PortalTableAction {
    OpenFoto { url: String, title: String },
    OpenProgres { url: String, title: String },
    OpenCetak {
        url: String,
        portal_id: Option<String>,
        title: String,
    },
    DeleteEntry {
        portal_id: String,
        delete_params: Option<crate::portal::PortalDeleteParams>,
        title: String,
    },
}

struct CetakViewerState {
    title: String,
    url: String,
    portal_id: Option<String>,
    loading: bool,
    error: Option<String>,
    sheet: Option<crate::portal::PortalCetakSheet>,
    saved_path: Option<std::path::PathBuf>,
    logo_texture: Option<egui::TextureHandle>,
}

struct FotoViewerState {
    title: String,
    url: String,
    loading: bool,
    error: Option<String>,
    meta: Option<(String, usize, u32, u32)>,
    texture: Option<egui::TextureHandle>,
    zoom: f32, // 0.0 = Fit, > 0.0 = skala manual
}


const MAX_WEEK: u32 = 24;

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NavSection {
    Beranda,
    Logbook,
    Profil,
}

impl NavSection {
    const ALL: [NavSection; 3] = [NavSection::Beranda, NavSection::Logbook, NavSection::Profil];

    fn label(self) -> &'static str {
        match self {
            NavSection::Beranda => "Beranda",
            NavSection::Logbook => "Logbook",
            NavSection::Profil => "Profil",
        }
    }
}

pub struct App {
    /// Cache SQLite milik mahasiswa yang sedang masuk.
    repo: Option<MockRepository>,
    monitor: Monitor,
    session: Session,
    /// `true` untuk sesi CAS maupun tampilan Monitoring Cepat (role Tamu).
    logged_in: bool,
    login: LoginForm,
    last_activity: f64,
    frame_awal: u8,
    active_section: NavSection,
    notice: Option<String>,
    tampilan: Option<(NavSection, u32)>,
    muncul: f64,
    umur: Option<f32>,
    zoom: theme::Zoom,
    logbook_search: String,
    pens_connect_rx: Option<Receiver<PensFetchResult>>,
    pens_connection: Option<(Client, crate::portal::StudentIdentity)>,
    pens_entries: Option<Vec<crate::portal::PortalLogbookEntry>>,
    pens_form_ctx: Option<crate::portal::PortalFormContext>,
    pens_form: LogbookForm,
    pens_pending_submit: Option<crate::portal::PortalLogbookSubmission>,
    pens_delete_confirm: Option<(String, Option<crate::portal::PortalDeleteParams>, String)>,
    pens_upload_pdf_path: String,
    pens_upload_foto_path: String,
    pens_submit_rx: Option<Receiver<PensActionResult>>,
    file_picker_rx: Option<Receiver<(crate::portal::PortalUploadKind, Option<String>)>>,
    pens_week: u32,
    /// Angka di gelembung minggu; dimuat setelah berhenti diubah.
    minggu_pilih: u32,
    minggu_diubah: f64,
    pens_message: Option<String>,
    portal_file_rx: Option<Receiver<PortalFileLoadResult>>,
    foto_viewer: Option<FotoViewerState>,
    cetak_viewer: Option<CetakViewerState>,
    progres_loading_url: Option<String>,
    pens_biodata: Option<PensBiodata>,
    pens_biodata_rx: Option<Receiver<Result<PensBiodata, String>>>,
    pens_biodata_attempted: bool,
    profil_lokal: Option<crate::models::IdentitasKp>,
}

impl App {
    pub fn new() -> Self {
        Self {
            repo: None,
            monitor: Monitor::load(),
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

    /// Membuang seluruh data sesi, termasuk client CAS beserta cookie-nya.
    fn logout(&mut self) {
        let zoom = std::mem::replace(&mut self.zoom, theme::Zoom::load());
        let frame_awal = self.frame_awal;
        *self = Self::new();
        self.zoom = zoom;
        self.frame_awal = frame_awal;
    }

    /// Satu-satunya jalan membuat sesi akun: hasil login CAS yang berhasil.
    fn poll_pens_connection(&mut self, ctx: &egui::Context) {
        let Some(receiver) = self.pens_connect_rx.as_ref() else {
            return;
        };
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
                return;
            }
            Err(TryRecvError::Disconnected) => {
                Err("Proses koneksi PENS berhenti sebelum selesai.".to_string())
            }
        };
        self.pens_connect_rx = None;
        let (client, identity, page) = match result {
            Ok(value) => value,
            Err(error) => {
                if self.logged_in {
                    self.pens_message = Some(format!("Gagal memuat dari PENS: {error}"));
                } else {
                    self.login.error = Some(format!("Gagal masuk: {error}"));
                }
                return;
            }
        };

        if !self.logged_in {
            let Some(nrp) = identity.nrp.clone().filter(|v| !v.trim().is_empty()) else {
                self.login.error =
                    Some("Akun ini tidak memiliki NRP mahasiswa di MIS PENS.".to_string());
                return;
            };
            let name = identity
                .nama
                .clone()
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| nrp.clone());
            match MockRepository::for_authenticated_student(&name, &nrp) {
                Ok(repo) => self.repo = Some(repo),
                Err(error) => self.notice = Some(format!("Cache lokal tidak aktif: {error}")),
            }
            self.session = Session {
                user_id: None,
                username: nrp,
                display_name: name,
                role: Role::Mahasiswa,
                started_at: chrono::Utc::now().format("%Y-%m-%d %H:%M:%S").to_string(),
                timeout_minutes: 30,
                active: true,
            };
            self.logged_in = true;
            self.login = LoginForm::default();
            self.last_activity = ctx.input(|i| i.time);
               }
        self.profil_lokal = identity.nrp.as_deref().and_then(muat_profil_lokal);
        self.pens_connection = Some((client, identity));
        match page {
            Ok((entries, form_ctx)) => {
                if let Some(Err(error)) = self
                    .repo
                    .as_mut()
                    .map(|repo| repo.sync_portal_entries(&entries))
                {
                    self.notice = Some(format!("Sinkron ke cache lokal gagal: {error}"));
                }
                self.pens_message = Some(format!(
                    "Minggu {}: {} entri dimuat dari MIS PENS.",
                    self.pens_week,
                    entries.len()
                ));
                self.pens_form_ctx = Some(form_ctx);
                self.pens_entries = Some(entries);
                self.maybe_fetch_pens_biodata();
            }
            Err(error) => {
                self.pens_message = Some(format!("Logbook gagal diambil: {error}"));
            }
        }
    }

    fn start_pens_fetch(&mut self, source: PensFetchSource, week: u32) {
        let (sender, receiver) = mpsc::channel();
        self.pens_connect_rx = Some(receiver);
        self.pens_entries = None;
        self.pens_form_ctx = None;
        self.pens_pending_submit = None;
        self.pens_message = Some(format!("Mengambil logbook minggu {week} dari portal PENS…"));
        thread::spawn(move || {
            let result = (|| {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|error| format!("Runtime jaringan gagal dibuat: {error}"))?;
                runtime.block_on(async move {
                    let (client, identity) = match source {
                        PensFetchSource::Login { username, password } => {
                            let client = crate::portal::authenticate_pens(&username, &password)
                                .await
                                .map_err(|error| match error {
                                    crate::portal::PortalError::LoginRedirect => {
                                        "Username atau password PENS salah.".to_string()
                                    }
                                    other => other.to_string(),
                                })?;
                            let identity = crate::portal::fetch_student_identity(&client)
                                .await
                                .map_err(|error| error.to_string())?;
                            (client, identity)
                        }
                        PensFetchSource::Session(client, identity) => (client, identity),
                    };
                    let page_result = crate::portal::fetch_logbook_page(&client, &identity, week)
                        .await
                        .map(|page| {
                            let (mut entries, _, _) =
                                crate::portal::deduplicate_portal_entries(page.entries);
                            for entry in &mut entries {
                                entry.nrp = identity.nrp.clone();
                                if entry.tahun_akademik.is_none() {
                                    entry.tahun_akademik = identity.tahun_akademik.clone();
                                }
                                if entry.semester.is_none() {
                                    entry.semester = identity.semester.clone();
                                }
                            }
                            (entries, page.form_context)
                        })
                        .map_err(|error| error.to_string());
                    Ok((client, identity, page_result))
                })
            })();
            let _ = sender.send(result);
        });
    }

    fn maybe_fetch_pens_biodata(&mut self) {
        if self.pens_biodata.is_some()
            || self.pens_biodata_rx.is_some()
            || self.pens_biodata_attempted
        {
            return;
        }
        let Some((client, _)) = self.pens_connection.as_ref() else {
            return;
        };
        let Some(entry) = self
            .pens_entries
            .as_ref()
            .and_then(|list| list.iter().find(|e| e.cetak_url.is_some()))
        else {
            return;
        };
        let Some(url) = entry.cetak_url.clone() else {
            return;
        };
        let portal_id = entry.portal_id.clone();
        let client = client.clone();
        let (sender, receiver) = mpsc::channel();
        self.pens_biodata_attempted = true;
        self.pens_biodata_rx = Some(receiver);

        thread::spawn(move || {
            let result = (|| {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|error| format!("Runtime jaringan gagal dibuat: {error}"))?;
                runtime.block_on(async move {
                    let sheet = crate::portal::fetch_portal_cetak_sheet(
                        &client,
                        &url,
                        portal_id.as_deref(),
                    )
                    .await
                    .map_err(|error| error.to_string())?;
                    Ok(PensBiodata {
                        pembimbing: sheet.pembimbing,
                        tempat_kp: sheet.tempat_kp,
                        periode_kp: sheet.periode_kp,
                    })
                })
            })();
            let _ = sender.send(result);
        });
    }

    fn poll_pens_biodata(&mut self, ctx: &egui::Context) {
        let Some(receiver) = self.pens_biodata_rx.as_ref() else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(biodata)) => {
                self.pens_biodata_rx = None;
                self.pens_biodata = Some(biodata);
            }
            Ok(Err(_)) | Err(TryRecvError::Disconnected) => {
                self.pens_biodata_rx = None;
            }
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(120));
            }
        }
    }

    fn start_portal_foto_fetch(&mut self, url: String, title: String) {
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
                    .block_on(crate::portal::fetch_portal_foto(&client, &url))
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

    fn start_portal_progres_fetch(&mut self, url: String, title: String) {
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
                    .block_on(crate::portal::fetch_portal_progres(&client, &url))
                    .map_err(|error| error.to_string())
            })();
            let _ = sender.send(PortalFileLoadResult::Progres { title, url, result });
        });
    }

    fn start_portal_cetak_fetch(&mut self, url: String, portal_id: Option<String>, title: String) {
        let Some((client, _)) = self.pens_connection.as_ref() else {
            self.notice = Some(
                "Sesi PENS tidak aktif. Silakan keluar lalu masuk lagi.".to_string(),
            );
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
                    .block_on(crate::portal::fetch_portal_cetak_sheet(
                        &client,
                        &url,
                        portal_id.as_deref(),
                    ))
                    .map_err(|error| error.to_string())
            })();
            let _ = sender.send(PortalFileLoadResult::Cetak { title, url, result });
        });
    }

    fn poll_portal_file(&mut self, ctx: &egui::Context) {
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
                    Ok(crate::portal::PortalProgresFile::Empty) => {
                        self.notice = Some(format!(
                            "Belum ada file progres yang diunggah untuk {title}."
                        ));
                    }
                    Ok(crate::portal::PortalProgresFile::File {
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

    fn render_cetak_viewer(&mut self, ctx: &egui::Context) {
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
                            // Styled white paper card mirroring MIS PENS FM.BIMA.KP-03.Rev.02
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
                                                RichText::new(
                                                    "MONITORING HARIAN KERJA PRAKTEK",
                                                )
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

    fn render_pens_delete_modal(&mut self, ctx: &egui::Context) {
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
                    RichText::new(format!(
                        "Hapus entri MIS PENS ID #{portal_id}?\n{title}"
                    ))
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

    fn render_foto_viewer(&mut self, ctx: &egui::Context) {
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

    fn start_pens_submit(&mut self, submission: crate::portal::PortalLogbookSubmission) {
        let (Some((client, identity)), Some(form_ctx)) =
            (self.pens_connection.clone(), self.pens_form_ctx.clone())
        else {
            self.pens_message = Some(
                "Data form portal belum siap. Muat ulang minggu ini."
                    .to_string(),
            );
            return;
        };
        let week = submission.minggu;
        let (sender, receiver) = mpsc::channel();
        self.pens_submit_rx = Some(receiver);
        self.pens_message = Some(format!("Mengirim logbook minggu {week} ke MIS PENS…"));

        thread::spawn(move || {
            let result = (|| {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|error| format!("Runtime jaringan gagal dibuat: {error}"))?;
                runtime.block_on(async move {
                    let (raw_entries, next_ctx, alerts) =
                        crate::portal::submit_logbook_entry(&client, &identity, &form_ctx, &submission)
                            .await
                            .map_err(|error| error.to_string())?;
                    let (mut entries, _, _) = crate::portal::deduplicate_portal_entries(raw_entries);
                    for entry in &mut entries {
                        entry.nrp = identity.nrp.clone();
                        if entry.tahun_akademik.is_none() {
                            entry.tahun_akademik = identity.tahun_akademik.clone();
                        }
                        if entry.semester.is_none() {
                            entry.semester = identity.semester.clone();
                        }
                    }
                    Ok((entries, next_ctx, alerts))
                })
            })();
            let _ = sender.send(PensActionResult::Submitted { week, result });
        });
    }

    fn start_pens_upload(
        &mut self,
        kind: crate::portal::PortalUploadKind,
        week: u32,
        tanggal: String,
        path_str: String,
    ) {
        let (Some((client, identity)), Some(form_ctx)) =
            (self.pens_connection.clone(), self.pens_form_ctx.clone())
        else {
            self.pens_message = Some(
                "Data form portal belum siap. Muat ulang minggu ini."
                    .to_string(),
            );
            return;
        };
        let path = std::path::PathBuf::from(path_str.trim());
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        let file_bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.pens_message = Some(format!("File gagal dibaca ({}): {error}", path.display()));
                return;
            }
        };
        if let Err(error) =
            crate::portal::validate_portal_upload(kind, &file_name, file_bytes.len())
        {
            self.pens_message = Some(error.to_string());
            return;
        }

        let label = match kind {
            crate::portal::PortalUploadKind::ProgresPdf => "PDF progres",
            crate::portal::PortalUploadKind::FotoJpg => "foto kegiatan",
        };
        let (sender, receiver) = mpsc::channel();
        self.pens_submit_rx = Some(receiver);
        self.pens_message = Some(format!("Mengunggah {label} ({file_name}) ke MIS PENS…"));

        thread::spawn(move || {
            let result = (|| {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|error| format!("Runtime jaringan gagal dibuat: {error}"))?;
                runtime.block_on(async move {
                    let alerts = crate::portal::upload_logbook_file(
                        &client, &form_ctx, week, &tanggal, kind, &file_name, file_bytes,
                    )
                    .await
                    .map_err(|error| error.to_string())?;
                    let refreshed =
                        crate::portal::fetch_logbook_page(&client, &identity, week).await.ok();
                    let (entries, ctx) = match refreshed {
                        Some(page) => {
                            let (mut entries, _, _) =
                                crate::portal::deduplicate_portal_entries(page.entries);
                            for entry in &mut entries {
                                entry.nrp = identity.nrp.clone();
                                if entry.tahun_akademik.is_none() {
                                    entry.tahun_akademik = identity.tahun_akademik.clone();
                                }
                                if entry.semester.is_none() {
                                    entry.semester = identity.semester.clone();
                                }
                            }
                            (Some(entries), Some(page.form_context))
                        }
                        None => (None, None),
                    };
                    Ok((alerts, entries, ctx))
                })
            })();
            let _ = sender.send(PensActionResult::Uploaded { kind, week, result });
        });
    }

    fn start_pens_delete(
        &mut self,
        week: u32,
        portal_id: String,
        delete_params: Option<crate::portal::PortalDeleteParams>,
    ) {
        let Some((client, identity)) = self.pens_connection.clone() else {
            self.pens_message =
                Some("Sesi PENS tidak aktif. Silakan keluar lalu masuk lagi.".to_string());
            return;
        };
        let (sender, receiver) = mpsc::channel();
        self.pens_submit_rx = Some(receiver);
        self.pens_message = Some(format!(
            "Menghapus logbook ID {portal_id} minggu {week} dari MIS PENS…"
        ));

        thread::spawn(move || {
            let portal_id_for_fetch = portal_id.clone();
            let result = (|| {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|error| format!("Runtime jaringan gagal dibuat: {error}"))?;
                runtime.block_on(async move {
                    let (raw_entries, next_ctx, removed_confirmed, alerts) =
                        crate::portal::delete_logbook_entry(
                            &client,
                            &identity,
                            week,
                            &portal_id_for_fetch,
                            delete_params.as_ref(),
                        )
                        .await
                        .map_err(|error| error.to_string())?;
                    let (mut entries, _, _) = crate::portal::deduplicate_portal_entries(raw_entries);
                    for entry in &mut entries {
                        entry.nrp = identity.nrp.clone();
                        if entry.tahun_akademik.is_none() {
                            entry.tahun_akademik = identity.tahun_akademik.clone();
                        }
                        if entry.semester.is_none() {
                            entry.semester = identity.semester.clone();
                        }
                    }
                    Ok((entries, next_ctx, removed_confirmed, alerts))
                })
            })();
            let _ = sender.send(PensActionResult::Deleted {
                week,
                portal_id,
                result,
            });
        });
    }

    fn poll_pens_submit(&mut self, ctx: &egui::Context) {
        let Some(receiver) = self.pens_submit_rx.as_ref() else {
            return;
        };
        match receiver.try_recv() {
            Ok(PensActionResult::Submitted { week, result }) => {
                self.pens_submit_rx = None;
                match result {
                    Ok((entries, next_ctx, alerts)) => {
                        self.pens_entries = Some(entries);
                        self.pens_form_ctx = Some(next_ctx);
                        self.pens_form.clear();
                        let server_note = if alerts.is_empty() {
                            "Data diperbarui dari server.".to_string()
                        } else {
                            format!("Pesan server: {}", alerts.join(" | "))
                        };
                        self.pens_message = Some(format!(
                            "Logbook minggu {week} selesai dikirim ke MIS PENS. {server_note}"
                        ));
                    }
                    Err(error) => {
                        self.pens_message =
                            Some(format!("Gagal mengirim logbook ke MIS PENS: {error}"));
                    }
                }
            }
            Ok(PensActionResult::Uploaded { kind, week, result }) => {
                self.pens_submit_rx = None;
                let label = match kind {
                    crate::portal::PortalUploadKind::ProgresPdf => "PDF progres",
                    crate::portal::PortalUploadKind::FotoJpg => "Foto kegiatan",
                };
                match result {
                    Ok((alerts, refreshed_entries, refreshed_ctx)) => {
                        if let Some(entries) = refreshed_entries {
                            self.pens_entries = Some(entries);
                        }
                        if let Some(form_ctx) = refreshed_ctx {
                            self.pens_form_ctx = Some(form_ctx);
                        }
                        match kind {
                            crate::portal::PortalUploadKind::ProgresPdf => {
                                self.pens_upload_pdf_path.clear();
                            }
                            crate::portal::PortalUploadKind::FotoJpg => {
                                self.pens_upload_foto_path.clear();
                            }
                        }
                        let server_note = if alerts.is_empty() {
                            "Tabel minggu ini telah diperbarui.".to_string()
                        } else {
                            format!("Pesan server: {}", alerts.join(" | "))
                        };
                        self.pens_message = Some(format!(
                            "{label} minggu {week} selesai diunggah ke MIS PENS. {server_note}"
                        ));
                    }
                    Err(error) => {
                        self.pens_message = Some(format!("Gagal mengunggah {label}: {error}"));
                    }
                }
            }
            Ok(PensActionResult::Deleted {
                week,
                portal_id,
                result,
            }) => {
                self.pens_submit_rx = None;
                match result {
                    Ok((entries, next_ctx, removed_confirmed, alerts)) => {
                        self.pens_entries = Some(entries);
                        if !next_ctx.kp_daftar.is_empty() || !next_ctx.mahasiswa.is_empty() {
                            self.pens_form_ctx = Some(next_ctx);
                        }
                        let alert_note = if alerts.is_empty() {
                            String::new()
                        } else {
                            format!(" Pesan server: {}", alerts.join(" | "))
                        };
                        if removed_confirmed {
                            self.pens_message = Some(format!(
                                "Logbook ID {portal_id} (minggu {week}) berhasil dihapus dari MIS PENS.{alert_note}"
                            ));
                        } else {
                            self.pens_message = Some(format!(
                                "Logbook ID {portal_id} masih muncul di tabel MIS PENS (mungkin sudah terkunci oleh server).{alert_note}"
                            ));
                        }
                    }
                    Err(error) => {
                        self.pens_message = Some(format!(
                            "Gagal menghapus logbook ID {portal_id}: {error}"
                        ));
                    }
                }
            }
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(80));
            }
            Err(TryRecvError::Disconnected) => {
                self.pens_submit_rx = None;
                self.pens_message =
                    Some("Proses pengiriman ke MIS PENS berhenti sebelum selesai.".to_string());
            }
        }
    }

    fn spawn_file_picker(&mut self, kind: crate::portal::PortalUploadKind) {
        let (sender, receiver) = mpsc::channel();
        self.file_picker_rx = Some(receiver);
        let (title, filter) = match kind {
            crate::portal::PortalUploadKind::ProgresPdf => (
                "Pilih File Progres PDF (Maks. 1 MB)",
                "PDF (*.pdf)|*.pdf",
            ),
            crate::portal::PortalUploadKind::FotoJpg => (
                "Pilih Foto Kegiatan JPG/JPEG (Maks. 500 KB)",
                "Gambar JPG/JPEG (*.jpg;*.jpeg)|*.jpg;*.jpeg",
            ),
        };
        thread::spawn(move || {
            let script = format!(
                "Add-Type -AssemblyName System.Windows.Forms; \
                $d = New-Object System.Windows.Forms.OpenFileDialog; \
                $d.Title = '{title}'; \
                $d.Filter = '{filter}'; \
                if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {{ [Console]::Out.Write($d.FileName) }}"
            );
            let picked = std::process::Command::new("powershell")
                .args(["-NoProfile", "-STA", "-Command", &script])
                .output()
                .ok()
                .and_then(|out| {
                    if !out.status.success() {
                        return None;
                    }
                    let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    (!path.is_empty()).then_some(path)
                });
            let _ = sender.send((kind, picked));
        });
    }

    fn poll_file_picker(&mut self, ctx: &egui::Context) {
        let Some(receiver) = self.file_picker_rx.as_ref() else {
            return;
        };
        match receiver.try_recv() {
            Ok((kind, Some(path))) => {
                self.file_picker_rx = None;
                match kind {
                    crate::portal::PortalUploadKind::ProgresPdf => {
                        self.pens_upload_pdf_path = path;
                    }
                    crate::portal::PortalUploadKind::FotoJpg => {
                        self.pens_upload_foto_path = path;
                    }
                }
            }
            Ok((_, None)) | Err(TryRecvError::Disconnected) => {
                self.file_picker_rx = None;
            }
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(120));
            }
        }
    }

    fn render_pens_submit_card(&mut self, ui: &mut egui::Ui) {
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
                        self.pens_pending_submit = Some(crate::portal::PortalLogbookSubmission {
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
                    RichText::new(format!("Berkas diunggah untuk tanggal {tanggal_upload} (ikuti tanggal di form)."))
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
                            trigger_pick = Some(crate::portal::PortalUploadKind::ProgresPdf);
                        }
                        let can_upload = !self.pens_upload_pdf_path.trim().is_empty();
                        if ui
                            .add_enabled_ui(can_upload, |ui| theme::secondary_button(ui, "Unggah PDF"))
                            .inner
                            .clicked()
                        {
                            trigger_upload = Some((
                                crate::portal::PortalUploadKind::ProgresPdf,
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
                            trigger_pick = Some(crate::portal::PortalUploadKind::FotoJpg);
                        }
                        let can_upload = !self.pens_upload_foto_path.trim().is_empty();
                        if ui
                            .add_enabled_ui(can_upload, |ui| theme::secondary_button(ui, "Unggah Foto"))
                            .inner
                            .clicked()
                        {
                            trigger_upload = Some((
                                crate::portal::PortalUploadKind::FotoJpg,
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


    fn reload_week(&mut self, week: u32) {
        if let Some((client, identity)) = self.pens_connection.clone() {
            self.pens_week = week;
            self.start_pens_fetch(PensFetchSource::Session(client, identity), week);
        }
    }

    fn sibuk(&self) -> bool {
        self.pens_connect_rx.is_some() || self.pens_submit_rx.is_some()
    }

    fn render_status(&mut self, ui: &mut egui::Ui) {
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

    fn render_tabs(&mut self, ui: &mut egui::Ui) {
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
                        ui.disable(); // hanya berlaku untuk widget sesudah ini
                    }
                    let sebelum = self.minggu_pilih;
                    crate::widgets::week_bubble(ui, &mut self.minggu_pilih, MAX_WEEK);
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
        // Tunggu geseran/ketikan selesai supaya portal tidak diminta berkali-kali.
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

    fn render_notice(&mut self, ui: &mut egui::Ui) {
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

    /// Urutan Beranda: status minggu ini, lalu form harian, lalu pengumuman.
    fn render_beranda(&mut self, ui: &mut egui::Ui) {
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

    fn render_logbook(&mut self, ui: &mut egui::Ui) {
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

    /// Hanya data yang benar-benar berasal dari akun CAS / lembar cetak MIS PENS.
       /// Data MIS PENS diutamakan, kecuali periode (JSON lokal lebih dulu).
    fn render_profil(&mut self, ui: &mut egui::Ui) {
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
            });
        });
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
            // Diperbesar setelah frame gelap pertama tergambar, supaya tidak berkilat putih.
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
                    // Batalkan login yang masih berjalan agar tidak menempel ke tampilan tamu.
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

        let kunci = (self.active_section, self.pens_week);
        if self.tampilan != Some(kunci) {
            self.tampilan = Some(kunci);
            self.muncul = now;
        }
        self.umur = Some((now - self.muncul) as f32).filter(|u| *u < 1.2);
        if self.umur.is_some() {
            ui.ctx().request_repaint();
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

fn info_row(ui: &mut egui::Ui, label: &str, value: &str) {
    let value = if value.trim().is_empty() { "—" } else { value };
    ui.label(RichText::new(label).size(11.5).color(theme::dim()));
    ui.label(RichText::new(value).size(12.0).color(theme::text()));
    ui.end_row();
}

pub(crate) fn render_bordered_kv_table(
    ui: &mut egui::Ui,
    title: &str,
    rows: &[(&str, &str)],
    label_width: f32,
    text_color: Color32,
    header_color: Color32,
    bg_color: Color32,
    header_bg: Color32,
    border_color: Color32,
) {
    let total_width = ui.available_width().max(label_width + 180.0);
    let border = Stroke::new(1.0, border_color);
    let pad_x = 12.0;
    let pad_y = 8.0;
    let label_col_w = label_width.min((total_width * 0.38).max(110.0));
    let colon_w = 14.0;
    let value_col_w = (total_width - label_col_w).max(120.0);
    let text_wrap_w = (value_col_w - pad_x * 2.0 - colon_w).max(40.0);
    let label_wrap_w = (label_col_w - pad_x * 2.0).max(40.0);
    let body_font = egui::FontId::proportional(12.5);
    let hdr_font = egui::FontId::proportional(13.0);

    let (hdr_h, row_layouts): (f32, Vec<(std::sync::Arc<egui::Galley>, std::sync::Arc<egui::Galley>, f32)>) =
        ui.fonts_mut(|fonts| {
            let hdr_galley = fonts.layout(
                title.to_string(),
                hdr_font.clone(),
                header_color,
                (total_width - pad_x * 2.0).max(60.0),
            );
            let hdr_h = hdr_galley.size().y + pad_y * 2.0;

            let rows_out = rows
                .iter()
                .map(|(k, raw_v)| {
                    let v = if raw_v.trim().is_empty() {
                        "—"
                    } else {
                        raw_v.trim()
                    };
                    let kg = fonts.layout((*k).to_string(), body_font.clone(), text_color, label_wrap_w);
                    let vg = fonts.layout(v.to_string(), body_font.clone(), text_color, text_wrap_w);
                    let h = kg.size().y.max(vg.size().y) + pad_y * 2.0;
                    (kg, vg, h)
                })
                .collect();
            (hdr_h, rows_out)
        });

    let total_height = hdr_h + row_layouts.iter().map(|(_, _, h)| *h).sum::<f32>();
    let (table_rect, _) = ui.allocate_exact_size(Vec2::new(total_width, total_height), egui::Sense::hover());
    let painter = ui.painter_at(table_rect);

    painter.rect_filled(table_rect, egui::CornerRadius::same(2), bg_color);

    // Header row
    let hdr_rect = egui::Rect::from_min_size(table_rect.min, Vec2::new(total_width, hdr_h));
    painter.rect_filled(hdr_rect, egui::CornerRadius::same(0), header_bg);
    {
        let mut hdr_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(hdr_rect.shrink2(Vec2::new(pad_x, pad_y)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        hdr_ui.set_clip_rect(hdr_rect.intersect(ui.clip_rect()));
        hdr_ui.label(RichText::new(title).size(13.0).strong().color(header_color));
    }
    painter.hline(hdr_rect.x_range(), hdr_rect.bottom(), border);

    // Data rows
    let div_x = table_rect.left() + label_col_w;
    let mut y = hdr_rect.bottom();
    for (idx, (kg, vg, row_h)) in row_layouts.into_iter().enumerate() {
        let row_rect = egui::Rect::from_min_size(
            egui::pos2(table_rect.left(), y),
            Vec2::new(total_width, row_h),
        );
        painter.galley(
            egui::pos2(row_rect.left() + pad_x, row_rect.top() + pad_y),
            kg,
            text_color,
        );
        painter.text(
            egui::pos2(div_x + pad_x, row_rect.top() + pad_y),
            egui::Align2::LEFT_TOP,
            ":",
            body_font.clone(),
            text_color,
        );
        painter.galley(
            egui::pos2(div_x + pad_x + colon_w, row_rect.top() + pad_y),
            vg,
            text_color,
        );
        painter.vline(div_x, row_rect.y_range(), border);
        if idx + 1 < rows.len() {
            painter.hline(row_rect.x_range(), row_rect.bottom(), border);
        }
        y += row_h;
    }

    painter.rect_stroke(
        table_rect,
        egui::CornerRadius::same(2),
        border,
        egui::StrokeKind::Inside,
    );
}

/// Menit antara dua jam "H:MM"; `None` bila tidak terbaca atau terbalik.
fn durasi_menit(mulai: &str, selesai: &str) -> Option<u32> {
    let menit = |s: &str| {
        let (h, m) = s.trim().split_once(':')?;
        Some(h.parse::<u32>().ok()? * 60 + m.get(..2)?.parse::<u32>().ok()?)
    };
    menit(selesai)?.checked_sub(menit(mulai)?)
}

fn render_ringkasan(
    ui: &mut egui::Ui,
    entries: Option<&[crate::portal::PortalLogbookEntry]>,
    week: u32,
) {
    let (hari_ini, jumlah, jam) = match entries {
        None => ("…".to_string(), "…".to_string(), "…".to_string()),
        Some(entries) => {
            let now = today();
            let sudah = entries.iter().any(|e| {
                crate::portal::normalize_portal_date(e.tanggal.clone()).as_deref()
                    == Some(now.as_str())
            });
            let menit: u32 = entries
                .iter()
                .filter_map(|e| durasi_menit(e.jam_mulai.as_deref()?, e.jam_selesai.as_deref()?))
                .sum();
            (
                if sudah { "Sudah diisi" } else { "Belum ada" }.to_string(),
                entries.len().to_string(),
                format!("{:.1}", f64::from(menit) / 60.0),
            )
        }
    };
    let judul_entri = format!("Entri minggu {week}");
    ui.columns(3, |cols| {
        for (col, (judul, nilai)) in cols.iter_mut().zip([
            ("Logbook hari ini", hari_ini),
            (judul_entri.as_str(), jumlah),
            ("Total jam", jam),
        ]) {
            theme::window_card(col, judul, None, |ui| {
                ui.label(RichText::new(nilai).size(22.0).strong().color(theme::text()));
            });
        }
    });
}

fn compute_column_spans(total_width: f32, specs: &[(f32, f32)]) -> Vec<(f32, f32)> {
    // specs: (fixed_px_if_positive_else_0, flex_weight)
    let fixed_sum: f32 = specs.iter().map(|(f, _)| *f).sum();
    let flex_sum: f32 = specs.iter().map(|(_, w)| *w).sum();
    let leftover = (total_width - fixed_sum).max(0.0);
    let mut x = 0.0;
    specs
        .iter()
        .map(|(fixed, weight)| {
            let w = if *fixed > 0.0 {
                *fixed
            } else if flex_sum > 0.0 {
                leftover * (*weight / flex_sum)
            } else {
                0.0
            };
            let span = (x, w);
            x += w;
            span
        })
        .collect()
}

fn render_portal_logbook_table(
    ui: &mut egui::Ui,
    entries: &[crate::portal::PortalLogbookEntry],
    progres_loading_url: Option<&str>,
    action_busy: bool,
) -> Option<PortalTableAction> {
    if entries.is_empty() {
        ui.label(
            RichText::new("Tidak ada entry logbook PENS yang cocok.")
                .size(13.0)
                .color(theme::dim()),
        );
        return None;
    }

    let mut action = None;
    let min_table_width = 860.0_f32;
    let available = ui.available_width();
    let table_width = available.max(min_table_width);
    let need_scroll = available + 1.0 < min_table_width;

    // Kolom fixed yang rapi + kolom Kegiatan & Mata kuliah fleksibel memenuhi sisa lebar.
    let col_specs: [(f32, f32); 9] = [
        (44.0, 0.0),  // No
        (102.0, 0.0), // Tanggal
        (108.0, 0.0), // Jam
        (0.0, 3.0),   // Kegiatan (flex)
        (0.0, 1.15),  // Mata kuliah (flex)
        (82.0, 0.0),  // Progres
        (82.0, 0.0),  // Foto
        (82.0, 0.0),  // Cetak
        (82.0, 0.0),  // Hapus
    ];
    let headers = [
        ("No", egui::Align::Center),
        ("Tanggal", egui::Align::Center),
        ("Jam", egui::Align::Center),
        ("Kegiatan", egui::Align::LEFT),
        ("Mata kuliah", egui::Align::LEFT),
        ("Progres", egui::Align::Center),
        ("Foto", egui::Align::Center),
        ("Cetak", egui::Align::Center),
        ("Hapus", egui::Align::Center),
    ];

    let cell_pad_x = 10.0;
    let row_pad_y = 12.0;
    let header_h = 38.0;
    let min_row_h = 48.0;
    let btn_size = Vec2::new(62.0, 26.0);
    let border = Stroke::new(1.0, theme::border());
    let divider = Stroke::new(0.75, theme::border());
    let body_font = egui::FontId::proportional(12.5);
    let meta_font = egui::FontId::proportional(12.0);
    let hdr_font = egui::FontId::proportional(11.5);

    let mut draw_table = |ui: &mut egui::Ui| {
        let spans = compute_column_spans(table_width, &col_specs);
        let kegiatan_wrap_w = (spans[3].1 - cell_pad_x * 2.0).max(60.0);
        let matkul_wrap_w = (spans[4].1 - cell_pad_x * 2.0).max(60.0);

        struct MeasuredRow {
            jam: String,
            title: String,
            kegiatan_g: std::sync::Arc<egui::Galley>,
            matkul_g: std::sync::Arc<egui::Galley>,
            height: f32,
        }

        let measured: Vec<MeasuredRow> = ui.fonts_mut(|fonts| {
            entries
                .iter()
                .map(|entry| {
                    let jam = match (entry.jam_mulai.as_deref(), entry.jam_selesai.as_deref()) {
                        (Some(start), Some(end)) => format!("{start}–{end}"),
                        (Some(start), None) => start.to_string(),
                        (None, Some(end)) => end.to_string(),
                        (None, None) => "—".to_string(),
                    };
                    let title = format!(
                        "{} • {}",
                        entry.tanggal.as_deref().unwrap_or("Logbook"),
                        truncate_chars(entry.kegiatan.as_deref().unwrap_or("Entri"), 44)
                    );
                    let kegiatan_text = entry.kegiatan.as_deref().unwrap_or("—").to_string();
                    let matkul_text = entry
                        .mata_kuliah
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or("—")
                        .to_string();
                    let kegiatan_g =
                        fonts.layout(kegiatan_text, body_font.clone(), theme::text(), kegiatan_wrap_w);
                    let matkul_g =
                        fonts.layout(matkul_text, meta_font.clone(), theme::muted(), matkul_wrap_w);
                    let content_h = kegiatan_g.size().y.max(matkul_g.size().y).max(btn_size.y);
                    let height = (content_h + row_pad_y * 2.0).max(min_row_h);
                    MeasuredRow {
                        jam,
                        title,
                        kegiatan_g,
                        matkul_g,
                        height,
                    }
                })
                .collect()
        });

        let total_h = header_h + measured.iter().map(|r| r.height).sum::<f32>();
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
            let x = match align {
                egui::Align::Center => table_rect.left() + dx + w * 0.5,
                egui::Align::Max => table_rect.left() + dx + w - cell_pad_x,
                _ => table_rect.left() + dx + cell_pad_x,
            };
            let anchor = match align {
                egui::Align::Center => egui::Align2::CENTER_CENTER,
                egui::Align::Max => egui::Align2::RIGHT_CENTER,
                _ => egui::Align2::LEFT_CENTER,
            };
            painter.text(
                egui::pos2(x, hdr_rect.center().y),
                anchor,
                header,
                hdr_font.clone(),
                theme::muted(),
            );
        }
        painter.hline(hdr_rect.x_range(), hdr_rect.bottom(), border);

        // Rows
        let mut y = hdr_rect.bottom();
        for (index, (entry, row)) in entries.iter().zip(measured.into_iter()).enumerate() {
            let row_rect = egui::Rect::from_min_size(
                egui::pos2(table_rect.left(), y),
                Vec2::new(table_width, row.height),
            );
            let row_bg = if index % 2 == 1 {
                theme::surface_bottom()
            } else {
                theme::surface_top()
            };
            let row_radius = if index + 1 == entries.len() {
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

            // Col 0: No
            painter.text(
                egui::pos2(table_rect.left() + spans[0].0 + spans[0].1 * 0.5, row_rect.center().y),
                egui::Align2::CENTER_CENTER,
                format!("{}", index + 1),
                meta_font.clone(),
                theme::dim(),
            );
            // Col 1: Tanggal
            painter.text(
                egui::pos2(table_rect.left() + spans[1].0 + spans[1].1 * 0.5, row_rect.center().y),
                egui::Align2::CENTER_CENTER,
                entry.tanggal.as_deref().unwrap_or("—"),
                meta_font.clone(),
                theme::text(),
            );
            // Col 2: Jam
            painter.text(
                egui::pos2(table_rect.left() + spans[2].0 + spans[2].1 * 0.5, row_rect.center().y),
                egui::Align2::CENTER_CENTER,
                row.jam,
                meta_font.clone(),
                theme::muted(),
            );
            // Col 3: Kegiatan (vertically centered multi-line)
            let k_y = row_rect.center().y - row.kegiatan_g.size().y * 0.5;
            painter.galley(
                egui::pos2(table_rect.left() + spans[3].0 + cell_pad_x, k_y),
                row.kegiatan_g,
                theme::text(),
            );
            // Col 4: Mata kuliah (vertically centered multi-line)
            let m_y = row_rect.center().y - row.matkul_g.size().y * 0.5;
            painter.galley(
                egui::pos2(table_rect.left() + spans[4].0 + cell_pad_x, m_y),
                row.matkul_g,
                theme::muted(),
            );

            // Helper to render centered action button or dash inside exact rect
            let action_cell = |col_idx: usize,
                                   ui: &mut egui::Ui,
                                   render: &mut dyn FnMut(&mut egui::Ui)| {
                let (dx, w) = spans[col_idx];
                let cell_rect = egui::Rect::from_center_size(
                    egui::pos2(table_rect.left() + dx + w * 0.5, row_rect.center().y),
                    Vec2::new(btn_size.x, btn_size.y),
                );
                let mut cell_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(cell_rect)
                        .layout(egui::Layout::centered_and_justified(
                            egui::Direction::LeftToRight,
                        )),
                );
                cell_ui.set_clip_rect(row_rect.intersect(ui.clip_rect()));
                render(&mut cell_ui);
            };

            // Col 5: Progres
            if let Some(url) = entry.file_progres.as_deref() {
                let is_loading = progres_loading_url == Some(url);
                let label = if is_loading { "…" } else { "Ambil" };
                let title = row.title.clone();
                let mut draw_btn = |ui: &mut egui::Ui| {
                    if ui
                        .add_enabled(
                            !is_loading,
                            egui::Button::new(RichText::new(label).size(11.5)).min_size(btn_size),
                        )
                        .on_hover_text("Ambil file progres lewat sesi CAS tanpa membuka browser")
                        .clicked()
                    {
                        action = Some(PortalTableAction::OpenProgres {
                            url: url.to_string(),
                            title: title.clone(),
                        });
                    }
                };
                action_cell(5, ui, &mut draw_btn);
            } else {
                painter.text(
                    egui::pos2(table_rect.left() + spans[5].0 + spans[5].1 * 0.5, row_rect.center().y),
                    egui::Align2::CENTER_CENTER,
                    "—",
                    meta_font.clone(),
                    theme::dim(),
                );
            }

            // Col 6: Foto
            if let Some(url) = entry.file_foto.as_deref() {
                let title = row.title.clone();
                let mut draw_btn = |ui: &mut egui::Ui| {
                    if ui
                        .add(egui::Button::new(RichText::new("Lihat").size(11.5)).min_size(btn_size))
                        .on_hover_text("Buka foto langsung di dalam aplikasi")
                        .clicked()
                    {
                        action = Some(PortalTableAction::OpenFoto {
                            url: url.to_string(),
                            title: title.clone(),
                        });
                    }
                };
                action_cell(6, ui, &mut draw_btn);
            } else {
                painter.text(
                    egui::pos2(table_rect.left() + spans[6].0 + spans[6].1 * 0.5, row_rect.center().y),
                    egui::Align2::CENTER_CENTER,
                    "—",
                    meta_font.clone(),
                    theme::dim(),
                );
            }

            // Col 7: Cetak
            if let Some(url) = entry.cetak_url.as_deref() {
                let is_loading = progres_loading_url == Some(url);
                let label = if is_loading { "…" } else { "Cetak" };
                let portal_id = entry.portal_id.clone();
                let title = row.title.clone();
                let mut draw_btn = |ui: &mut egui::Ui| {
                    if ui
                        .add_enabled(
                            !is_loading && !action_busy,
                            egui::Button::new(RichText::new(label).size(11.5)).min_size(btn_size),
                        )
                        .on_hover_text(
                            "Simpan lembar cetak FM.BIMA.KP-03 HTML mandiri (logo inline)",
                        )
                        .clicked()
                    {
                        action = Some(PortalTableAction::OpenCetak {
                            url: url.to_string(),
                            portal_id: portal_id.clone(),
                            title: title.clone(),
                        });
                    }
                };
                action_cell(7, ui, &mut draw_btn);
            } else {
                painter.text(
                    egui::pos2(table_rect.left() + spans[7].0 + spans[7].1 * 0.5, row_rect.center().y),
                    egui::Align2::CENTER_CENTER,
                    "—",
                    meta_font.clone(),
                    theme::dim(),
                );
            }

            // Col 8: Hapus
            if let (true, Some(portal_id)) = (entry.can_delete, entry.portal_id.as_deref()) {
                let del_params = entry.delete_params.clone();
                let title = row.title.clone();
                let mut draw_btn = |ui: &mut egui::Ui| {
                    if ui
                        .add_enabled(
                            !action_busy,
                            egui::Button::new(RichText::new("Hapus").size(11.5)).min_size(btn_size),
                        )
                        .on_hover_text("Hapus entri logbook ini dari MIS PENS")
                        .clicked()
                    {
                        action = Some(PortalTableAction::DeleteEntry {
                            portal_id: portal_id.to_string(),
                            delete_params: del_params.clone(),
                            title: title.clone(),
                        });
                    }
                };
                action_cell(8, ui, &mut draw_btn);
            } else {
                painter.text(
                    egui::pos2(table_rect.left() + spans[8].0 + spans[8].1 * 0.5, row_rect.center().y),
                    egui::Align2::CENTER_CENTER,
                    "—",
                    meta_font.clone(),
                    theme::dim(),
                );
            }

            if index + 1 < entries.len() {
                painter.hline(row_rect.x_range(), row_rect.bottom(), divider);
            }
            y += row.height;
        }

        // Subtle vertical column dividers across the entire table height for crisp alignment
        for (dx, _) in spans.iter().skip(1) {
            painter.vline(
                table_rect.left() + *dx,
                table_rect.y_range(),
                Stroke::new(0.5, theme::border()),
            );
        }

        painter.rect_stroke(table_rect, radius, border, egui::StrokeKind::Inside);
    };

    if need_scroll {
        egui::ScrollArea::horizontal()
            .id_salt("portal_logbook_scroll")
            .auto_shrink([false, true])
            .show(ui, |ui| draw_table(ui));
    } else {
        draw_table(ui);
    }

    action
}

pub(crate) fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}...")
    } else {
        collected
    }
}

