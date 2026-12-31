use super::{App, PensActionResult, PensBiodata, PensFetchSource, muat_profil_lokal};
use crate::ui::auth::LoginForm;
use eframe::egui;
use monitoringkpdotcom::core::models::{Role, Session};
use monitoringkpdotcom::portal;
use monitoringkpdotcom::storage::repository::MockRepository;
use std::sync::mpsc::{self, TryRecvError};
use std::thread;

impl App {
    pub(super) fn poll_pens_connection(&mut self, ctx: &egui::Context) {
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

    pub(super) fn start_pens_fetch(&mut self, source: PensFetchSource, week: u32) {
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
                            let client = portal::authenticate_pens(&username, &password)
                                .await
                                .map_err(|error| match error {
                                    portal::PortalError::LoginRedirect => {
                                        "Username atau password PENS salah.".to_string()
                                    }
                                    other => other.to_string(),
                                })?;
                            let identity = portal::fetch_student_identity(&client)
                                .await
                                .map_err(|error| error.to_string())?;
                            (client, identity)
                        }
                        PensFetchSource::Session(client, identity) => (client, identity),
                    };
                    let page_result = portal::fetch_logbook_page(&client, &identity, week)
                        .await
                        .map(|page| {
                            let (mut entries, _, _) =
                                portal::deduplicate_portal_entries(page.entries);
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

    pub(super) fn maybe_fetch_pens_biodata(&mut self) {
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
                    let sheet =
                        portal::fetch_portal_cetak_sheet(&client, &url, portal_id.as_deref())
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

    pub(super) fn poll_pens_biodata(&mut self, ctx: &egui::Context) {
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

    pub(super) fn start_pens_submit(&mut self, submission: portal::PortalLogbookSubmission) {
        let (Some((client, identity)), Some(form_ctx)) =
            (self.pens_connection.clone(), self.pens_form_ctx.clone())
        else {
            self.pens_message = Some(
                "Data form portal belum siap. Muat ulang minggu ini.".to_string(),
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
                        portal::submit_logbook_entry(&client, &identity, &form_ctx, &submission)
                            .await
                            .map_err(|error| error.to_string())?;
                    let (mut entries, _, _) = portal::deduplicate_portal_entries(raw_entries);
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

    pub(super) fn start_pens_upload(
        &mut self,
        kind: portal::PortalUploadKind,
        week: u32,
        tanggal: String,
        path_str: String,
    ) {
        let (Some((client, identity)), Some(form_ctx)) =
            (self.pens_connection.clone(), self.pens_form_ctx.clone())
        else {
            self.pens_message = Some(
                "Data form portal belum siap. Muat ulang minggu ini.".to_string(),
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
        if let Err(error) = portal::validate_portal_upload(kind, &file_name, file_bytes.len()) {
            self.pens_message = Some(error.to_string());
            return;
        }

        let label = match kind {
            portal::PortalUploadKind::ProgresPdf => "PDF progres",
            portal::PortalUploadKind::FotoJpg => "foto kegiatan",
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
                    let alerts = portal::upload_logbook_file(
                        &client, &form_ctx, week, &tanggal, kind, &file_name, file_bytes,
                    )
                    .await
                    .map_err(|error| error.to_string())?;
                    let refreshed =
                        portal::fetch_logbook_page(&client, &identity, week).await.ok();
                    let (entries, ctx) = match refreshed {
                        Some(page) => {
                            let (mut entries, _, _) =
                                portal::deduplicate_portal_entries(page.entries);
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

    pub(super) fn start_pens_delete(
        &mut self,
        week: u32,
        portal_id: String,
        delete_params: Option<portal::PortalDeleteParams>,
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
                        portal::delete_logbook_entry(
                            &client,
                            &identity,
                            week,
                            &portal_id_for_fetch,
                            delete_params.as_ref(),
                        )
                        .await
                        .map_err(|error| error.to_string())?;
                    let (mut entries, _, _) = portal::deduplicate_portal_entries(raw_entries);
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

    pub(super) fn poll_pens_submit(&mut self, ctx: &egui::Context) {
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
                    portal::PortalUploadKind::ProgresPdf => "PDF progres",
                    portal::PortalUploadKind::FotoJpg => "Foto kegiatan",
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
                            portal::PortalUploadKind::ProgresPdf => {
                                self.pens_upload_pdf_path.clear();
                            }
                            portal::PortalUploadKind::FotoJpg => {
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

    pub(super) fn spawn_file_picker(&mut self, kind: portal::PortalUploadKind) {
        let (sender, receiver) = mpsc::channel();
        self.file_picker_rx = Some(receiver);
        let (title, filter) = match kind {
            portal::PortalUploadKind::ProgresPdf => (
                "Pilih File Progres PDF (Maks. 1 MB)",
                "PDF (*.pdf)|*.pdf",
            ),
            portal::PortalUploadKind::FotoJpg => (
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

    pub(super) fn poll_file_picker(&mut self, ctx: &egui::Context) {
        let Some(receiver) = self.file_picker_rx.as_ref() else {
            return;
        };
        match receiver.try_recv() {
            Ok((kind, Some(path))) => {
                self.file_picker_rx = None;
                match kind {
                    portal::PortalUploadKind::ProgresPdf => {
                        self.pens_upload_pdf_path = path;
                    }
                    portal::PortalUploadKind::FotoJpg => {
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
}
