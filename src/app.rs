use crate::auth::{self, LoginForm};
use crate::form::LogbookForm;
use crate::models::{DocumentKind, LogbookEntry, Session};
use crate::monitor::Monitor;
use crate::repository::{LogbookRepository, MockRepository};
use crate::theme;
use crate::widgets::pop;
use eframe::egui::{self, Color32, Margin, RichText, Stroke, StrokeKind, Vec2};

const DEMO_TODAY: &str = "2026-12-30";
const NRP_AUFA: &str = "3224600043";
const NRP_RASSYA: &str = "3224600033";
const MOCK_DB_PATH: &str = "data/mock_db.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NavSection {
    Beranda,
    Logbook,
    Dokumen,
    Catatan,
    Profil,
    Monitoring,
    Admin,
}

impl NavSection {
    const ALL: [NavSection; 7] = [
        NavSection::Beranda,
        NavSection::Logbook,
        NavSection::Dokumen,
        NavSection::Catatan,
        NavSection::Profil,
        NavSection::Monitoring,
        NavSection::Admin,
    ];

    fn label(self) -> &'static str {
        match self {
            NavSection::Beranda => "Beranda",
            NavSection::Logbook => "Logbook",
            NavSection::Dokumen => "Dokumen",
            NavSection::Catatan => "Catatan",
            NavSection::Profil => "Profil",
            NavSection::Monitoring => "Monitoring",
            NavSection::Admin => "Admin",
        }
    }
}

pub struct App {
    repo: MockRepository,
    repo2: MockRepository,
    monitor: Monitor,
    session: Session,
    logged_in: bool,
    login: LoginForm,
    form: LogbookForm,
    last_activity: f64,
    frame_awal: u8,
    active_section: NavSection,
    active_week: u32,
    notice: Option<String>,
    tampilan: Option<(NavSection, u32)>,
    muncul: f64,
    umur: Option<f32>,
    zoom: theme::Zoom,
    logbook_search: String,
    edit_logbook: Option<LogbookEntry>,
    delete_confirm: Option<u64>,
}

impl App {
    pub fn new() -> Self {
        let repo = MockRepository::load_or_seed(MOCK_DB_PATH)
            .with_profile("Aufa Muzaki Dipo Alam", NRP_AUFA);
        let notice = Some(format!("Tahap 1 siap — {}", repo.last_storage_note()));
        Self {
            repo,
            repo2: MockRepository::load_or_seed("data/mock_db_2.json")
                .with_profile("Moch. Rassya Ahyari Fadhil", NRP_RASSYA),
            monitor: Monitor::load(),
            session: Session::guest(),
            logged_in: false,
            login: LoginForm::default(),
            form: LogbookForm::new(DEMO_TODAY),
            last_activity: 0.0,
            frame_awal: 0,
            active_section: NavSection::Beranda,
            active_week: 1,
            notice,
            tampilan: None,
            muncul: 0.0,
            umur: None,
            zoom: theme::Zoom::load(),
            logbook_search: String::new(),
            edit_logbook: None,
            delete_confirm: None,
        }
    }

    fn logout(&mut self) {
        if self.repo.identitas().nrp != NRP_AUFA {
            std::mem::swap(&mut self.repo, &mut self.repo2);
        }
        self.logged_in = false;
        self.session = Session::guest();
        self.active_section = NavSection::Beranda;
        self.notice = None;
        self.tampilan = None;
        self.form = LogbookForm::new(DEMO_TODAY);
        self.logbook_search.clear();
        self.edit_logbook = None;
        self.delete_confirm = None;
    }

    fn render_tabs(&mut self, ui: &mut egui::Ui, total_weeks: u32) {
        let keys = [
            egui::Key::Num1,
            egui::Key::Num2,
            egui::Key::Num3,
            egui::Key::Num4,
            egui::Key::Num5,
            egui::Key::Num6,
            egui::Key::Num7,
        ];
        let frame = egui::Frame::new()
            .fill(theme::sidebar_bg())
            .inner_margin(Margin::symmetric(16, 10));
        egui::Panel::top("kp_tabs").frame(frame).show(ui, |ui| {
            ui.horizontal(|ui| {
                for (section, key) in NavSection::ALL.into_iter().zip(keys) {
                    if section == NavSection::Admin && !self.session.can_access_admin() {
                        continue;
                    }
                    if section == NavSection::Monitoring && !self.session.can_access_admin() {
                        continue;
                    }
                    if self.session.role == crate::models::Role::Mahasiswa
                        && !matches!(section, NavSection::Beranda | NavSection::Logbook)
                    {
                        continue;
                    }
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
                    let who = self.session.display_name.clone();
                    if theme::secondary_button(ui, "Keluar")
                        .on_hover_text(who)
                        .clicked()
                    {
                        self.logout();
                    }
                    ui.add_space(8.0);
                    theme::theme_switch(ui);
                    ui.add_space(12.0);
                    crate::widgets::week_bubble(ui, &mut self.active_week, total_weeks);
                });
            });
        });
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

    fn render_beranda(&mut self, ui: &mut egui::Ui) {
        pop(ui, 0, self.umur, |ui| {
            theme::window_card(ui, "Pengumuman", None, |ui| self.monitor.daftar(ui, 3));
        });
        ui.add_space(12.0);
        let week = self.active_week;
        let read_only = self.session.is_read_only();
        pop(ui, 1, self.umur, |ui| {
            theme::window_card(ui, "Isi logbook", None, |ui| {
                if read_only {
                    ui.label("Mode tanpa akun hanya bisa melihat. Klik Keluar untuk login.");
                    return;
                }
                if let Some((entry, warnings)) = self.form.show(ui, week) {
                    match self.repo.add_logbook(entry) {
                        Ok(_) => {
                            self.form.clear();
                            self.notice =
                                Some(format!("Logbook tersimpan. {}", warnings.join(" ")));
                        }
                        Err(e) => self.notice = Some(format!("Gagal menyimpan: {e}")),
                    }
                }
            });
        });
        ui.add_space(12.0);
        let entries: Vec<LogbookEntry> = self
            .repo
            .logbooks_by_week(week)
            .into_iter()
            .cloned()
            .collect();
        pop(ui, 2, self.umur, |ui| {
            theme::window_card(ui, "Entri minggu ini", None, |ui| {
                render_rekap_table(ui, &entries);
            });
        });
    }

    fn render_profil(&mut self, ui: &mut egui::Ui) {
        let id = self.repo.identitas().clone();
        pop(ui, 0, self.umur, |ui| {
            theme::window_card(ui, "Identitas KP", None, |ui| {
                egui::Grid::new("identitas_grid")
                    .num_columns(2)
                    .spacing([14.0, 6.0])
                    .show(ui, |ui| {
                        info_row(ui, "Nama", &id.nama);
                        info_row(ui, "NRP", &id.nrp);
                        info_row(ui, "Pembimbing PENS", &id.pembimbing_pens);
                        info_row(ui, "Pembimbing perusahaan", &id.pembimbing_perusahaan);
                        info_row(ui, "Tempat KP", &id.tempat_kp);
                        info_row(
                            ui,
                            "Periode",
                            &format!("{} s.d. {}", id.tanggal_mulai, id.tanggal_selesai),
                        );
                        info_row(
                            ui,
                            "Tahun / Semester",
                            &format!("{} ({})", id.tahun_ajaran, id.semester),
                        );
                    });
            });
        });
        ui.add_space(12.0);
        pop(ui, 1, self.umur, |ui| {
            theme::window_card(ui, "Riwayat aktivitas", None, |ui| {
                for a in self.repo.activities().iter().take(8) {
                    ui.label(format!("{}: {}", a.aksi, a.detail));
                    ui.label(RichText::new(&a.waktu).size(10.5).color(theme::dim()));
                }
            });
        });
    }

    fn render_logbook_preview(&mut self, ui: &mut egui::Ui) {
        pop(ui, 0, self.umur, |ui| {
            theme::window_card(ui, "Daftar Logbook Harian", None, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Cari:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.logbook_search)
                            .hint_text("Kegiatan, mata kuliah, atau tanggal")
                            .desired_width(320.0),
                    );
                });

                let entries = if self.logbook_search.trim().is_empty() {
                    self.repo.logbooks().to_vec()
                } else {
                    match self.repo.search_logbooks(&self.logbook_search) {
                        Ok(entries) => entries,
                        Err(error) => {
                            self.notice = Some(format!("Pencarian gagal: {error}"));
                            Vec::new()
                        }
                    }
                };

                render_rekap_table(ui, &entries);

                if !entries.is_empty() {
                    ui.add_space(10.0);
                    ui.label(RichText::new("Kelola entri").size(12.0).strong());
                    for entry in entries {
                        ui.horizontal(|ui| {
                            ui.label(format!("{} • {}", entry.tanggal, entry.jam_mulai));
                            ui.label(truncate_chars(&entry.kegiatan, 48));
                            if theme::secondary_button(ui, "Edit").clicked() {
                                self.form.load(&entry);
                                self.edit_logbook = Some(entry.clone());
                                self.delete_confirm = None;
                            }
                            if theme::secondary_button(ui, "Hapus").clicked() {
                                self.delete_confirm = Some(entry.id);
                                self.edit_logbook = None;
                            }
                        });
                    }
                }

                if let Some(id) = self.delete_confirm {
                    ui.separator();
                    ui.label(
                        RichText::new(format!(
                            "Hapus logbook ID #{id}? Tindakan ini tidak dapat dibatalkan."
                        ))
                        .color(theme::muted()),
                    );
                    ui.horizontal(|ui| {
                        if theme::primary_button(ui, "Ya, hapus").clicked() {
                            match self.repo.delete_logbook(id) {
                                Ok(()) => {
                                    self.delete_confirm = None;
                                    self.notice = Some(format!("Logbook #{id} berhasil dihapus."));
                                }
                                Err(error) => {
                                    self.notice = Some(format!("Gagal menghapus: {error}"));
                                }
                            }
                        }
                        if theme::secondary_button(ui, "Batal").clicked() {
                            self.delete_confirm = None;
                        }
                    });
                }

                if let Some(original) = self.edit_logbook.clone() {
                    ui.separator();
                    ui.label(RichText::new("Edit logbook").size(13.0).strong());
                    if let Some((mut entry, warnings)) = self.form.show(ui, original.minggu) {
                        entry.id = original.id;
                        entry.sync_status = original.sync_status;
                        entry.created_at = original.created_at;
                        entry.updated_at = original.updated_at;
                        match self.repo.update_logbook(entry) {
                            Ok(()) => {
                                self.edit_logbook = None;
                                self.form.clear();
                                self.notice =
                                    Some(format!("Logbook diperbarui. {}", warnings.join(" ")));
                            }
                            Err(error) => {
                                self.notice = Some(format!("Gagal memperbarui: {error}"));
                            }
                        }
                    }
                }
            });
        });
    }

    fn render_dokumen_preview(&mut self, ui: &mut egui::Ui) {
        let umur = self.umur;
        let docs = self.repo.documents_by_week(self.active_week);
        pop(ui, 0, self.umur, |ui| {
            theme::window_card(
                ui,
                &format!("Dokumentasi — Minggu {}", self.active_week),
                Some("Tahap 3: Upload & Buka File"),
                |ui| {
                    ui.label(
                        RichText::new("Aturan aktif pada modul validasi: PDF progres maks 1 MB (minimal 1x seminggu), foto JPG/JPEG maks 500 KB.")
                            .size(12.0)
                            .color(theme::muted()),
                    );
                    ui.add_space(10.0);

                    if docs.is_empty() {
                        ui.label(
                            RichText::new("Belum ada dokumen pada minggu ini.").color(theme::dim()),
                        );
                        return;
                    }

                    for (i, doc) in docs.into_iter().enumerate() {
                        pop(ui, i + 1, umur, |ui| {
                            egui::Frame::new()
                                .fill(theme::surface_top())
                                .stroke(Stroke::new(1.0, theme::border()))
                                .corner_radius(egui::CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(12, 10))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        theme::status_badge(ui, doc.kind.icon(), doc.kind.label());
                                        ui.label(
                                            RichText::new(&doc.file_name)
                                                .size(12.5)
                                                .strong()
                                                .color(theme::text()),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                let kb = doc.size_bytes as f32 / 1024.0;
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{kb:.0} KB • {}",
                                                        doc.tanggal_upload
                                                    ))
                                                    .size(11.0)
                                                    .color(theme::muted()),
                                                );
                                            },
                                        );
                                    });
                                });
                        });
                        ui.add_space(6.0);
                    }

                    let has_pdf = self
                        .repo
                        .documents_by_week(self.active_week)
                        .iter()
                        .any(|d| d.kind == DocumentKind::ProgresPdf);
                    ui.add_space(4.0);
                    if has_pdf {
                        theme::status_badge(ui, "✓", "Minimal 1 PDF minggu ini terpenuhi");
                    } else {
                        theme::status_badge(ui, "!", "Belum ada PDF progres minggu ini");
                    }
                },
            );
        });
    }

    fn render_catatan_preview(&mut self, ui: &mut egui::Ui) {
        let umur = self.umur;
        let notes = self.repo.notes_by_week(self.active_week);
        pop(ui, 0, self.umur, |ui| {
            theme::window_card(
                ui,
                &format!("Catatan Pembimbing — Minggu {}", self.active_week),
                Some("Tahap 3: Tambah & Riwayat"),
                |ui| {
                    if notes.is_empty() {
                        ui.label(
                            RichText::new("Belum ada catatan pembimbing pada minggu ini.")
                                .color(theme::dim()),
                        );
                        return;
                    }
                    for (i, note) in notes.into_iter().enumerate() {
                        pop(ui, i + 1, umur, |ui| {
                            egui::Frame::new()
                                .fill(theme::surface_top())
                                .stroke(Stroke::new(1.0, theme::border()))
                                .corner_radius(egui::CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(12, 10))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        theme::status_badge(ui, "▪", note.source.label());
                                        ui.label(
                                            RichText::new(&note.author)
                                                .size(12.0)
                                                .strong()
                                                .color(theme::text()),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(&note.tanggal)
                                                        .size(11.0)
                                                        .color(theme::dim()),
                                                );
                                            },
                                        );
                                    });
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new(&note.isi).size(12.0).color(theme::muted()),
                                    );
                                });
                        });
                        ui.add_space(8.0);
                    }
                },
            );
        });
    }

    fn render_admin_gate(&mut self, ui: &mut egui::Ui) {
        if !self.session.can_access_admin() {
            theme::window_card(ui, "Akses Terbatas", Some("Tahap 4: Auth & Role"), |ui| {
                theme::status_badge(ui, "[x]", "Khusus Role Admin");
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Sesi ini tidak punya hak akses Admin.")
                        .size(12.5)
                        .color(theme::muted()),
                );
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Login akun (mock), sesi + timeout, dan manajemen role akan dibangun pada Tahap 4.")
                        .size(11.5)
                        .color(theme::dim()),
                );
            });
            return;
        }

        pop(ui, 0, self.umur, |ui| {
            theme::window_card(ui, "Manajemen Akun & Hak Akses", Some("Admin"), |ui| {
                for acc in self.repo.accounts() {
                    ui.horizontal(|ui| {
                        theme::status_badge(ui, acc.role.icon(), acc.role.label());
                        ui.label(RichText::new(&acc.display_name).color(theme::text()));
                        ui.label(RichText::new(format!("({})", acc.username)).color(theme::dim()));
                    });
                }
            });
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.zoom.atur(ui.ctx());
        if self.frame_awal < 10 {
            self.frame_awal += 1;
            theme::sync_title_bar(ui.ctx());
            if self.frame_awal == 3 {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Maximized(true));
            }
        }
        let (now, active) = ui.input(|i| (i.time, !i.events.is_empty()));
        let limit = f64::from(self.session.timeout_minutes) * 60.0;
        if self.logged_in && now - self.last_activity > limit {
            self.logout();
            self.login.error = Some("Sesi habis, silakan masuk lagi.".to_string());
        }
        if active {
            self.last_activity = now;
        }
        if !self.logged_in {
            if let Some(session) = auth::login_screen(ui, &mut self.login) {
                match session.username.as_str() {
                    "rasya" => {
                        if self.repo.identitas().nrp != NRP_RASSYA {
                            std::mem::swap(&mut self.repo, &mut self.repo2);
                        }
                    }
                    "aufa" | "admin" => {
                        if self.repo.identitas().nrp != NRP_AUFA {
                            std::mem::swap(&mut self.repo, &mut self.repo2);
                        }
                    }
                    _ => {}
                }
                self.session = session;
                self.logged_in = true;
                self.last_activity = now;
            }
            return;
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs(30));

        let total_weeks = self
            .repo
            .summary(self.active_week, DEMO_TODAY)
            .total_minggu_kp;
        if self.active_week > total_weeks {
            self.active_week = total_weeks;
        }

        if self.session.role == crate::models::Role::Tamu {
            if self.monitor.show(ui, [&self.repo, &self.repo2]) {
                self.logout();
            }
            theme::paint_fade(ui.ctx());
            return;
        }

        if matches!(
            self.session.role,
            crate::models::Role::Tamu | crate::models::Role::Pembimbing
        ) {
            if self.monitor.show(ui, [&self.repo, &self.repo2]) {
                self.logout();
            }
            theme::paint_fade(ui.ctx());
            return;
        }

        self.render_tabs(ui, total_weeks);
        if !self.logged_in {
            return;
        }

        let kunci = (self.active_section, self.active_week);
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
                let full_rect = ui.max_rect();
                theme::draw_dot_grid(ui.painter(), full_rect.expand(24.0));

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let side = ((ui.available_width() - 900.0) * 0.5).clamp(0.0, 127.0) as i8;
                        egui::Frame::new()
                            .inner_margin(Margin::symmetric(side, 0))
                            .show(ui, |ui| {
                                self.render_notice(ui);
                                match self.active_section {
                                    NavSection::Beranda => self.render_beranda(ui),
                                    NavSection::Logbook => self.render_logbook_preview(ui),
                                    NavSection::Dokumen => self.render_dokumen_preview(ui),
                                    NavSection::Catatan => self.render_catatan_preview(ui),
                                    NavSection::Profil => self.render_profil(ui),
                                    NavSection::Admin => self.render_admin_gate(ui),
                                    NavSection::Monitoring => {
                                        if self.monitor.show(ui, [&self.repo, &self.repo2]) {
                                            self.logout();
                                        }
                                    }
                                }
                            });
                    });
            });

        theme::paint_fade(ui.ctx());
    }
}

fn info_row(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.label(RichText::new(label).size(11.5).color(theme::dim()));
    ui.label(RichText::new(value).size(12.0).color(theme::text()));
    ui.end_row();
}

pub(crate) fn render_rekap_table(ui: &mut egui::Ui, entries: &[LogbookEntry]) {
    if entries.is_empty() {
        ui.label(
            RichText::new("Belum ada entri logbook pada periode ini.")
                .size(12.0)
                .color(theme::dim()),
        );
        return;
    }

    egui::ScrollArea::horizontal().show(ui, |ui| {
        egui::Grid::new("rekap_table_grid")
            .num_columns(8)
            .striped(false)
            .spacing([14.0, 10.0])
            .show(ui, |ui| {
                let headers = [
                    "No",
                    "Tanggal",
                    "Jam",
                    "Kegiatan",
                    "Matkul",
                    "File Progres",
                    "File Foto",
                    "Status",
                ];
                for header in headers {
                    ui.label(
                        RichText::new(header)
                            .size(11.5)
                            .strong()
                            .color(theme::muted()),
                    );
                }
                ui.end_row();

                for (idx, entry) in entries.iter().enumerate() {
                    let row_rect = ui.available_rect_before_wrap();
                    ui.painter().rect_stroke(
                        egui::Rect::from_min_size(
                            egui::Pos2::new(row_rect.left(), row_rect.top() - 4.0),
                            Vec2::new(row_rect.width(), 1.0),
                        ),
                        egui::CornerRadius::ZERO,
                        Stroke::new(0.5, theme::shade(0x23)),
                        StrokeKind::Inside,
                    );

                    ui.label(
                        RichText::new(format!("{}", idx + 1))
                            .size(12.0)
                            .color(theme::dim()),
                    );
                    ui.label(
                        RichText::new(&entry.tanggal)
                            .size(12.0)
                            .color(theme::text()),
                    );
                    ui.label(
                        RichText::new(format!("{}-{}", entry.jam_mulai, entry.jam_selesai))
                            .size(11.5)
                            .color(theme::muted()),
                    );
                    let snippet = truncate_chars(&entry.kegiatan, 56);
                    ui.label(RichText::new(snippet).size(12.0).color(theme::text()));
                    let matkul = if entry.sesuai_matkul {
                        entry.matkul_terkait.as_str()
                    } else {
                        "—"
                    };
                    ui.label(RichText::new(matkul).size(11.5).color(theme::muted()));
                    ui.label(
                        RichText::new(entry.file_progres.as_deref().unwrap_or("—"))
                            .size(11.5)
                            .color(theme::muted()),
                    );
                    ui.label(
                        RichText::new(entry.file_foto.as_deref().unwrap_or("—"))
                            .size(11.5)
                            .color(theme::muted()),
                    );
                    theme::status_badge(
                        ui,
                        entry.status_simpan.icon(),
                        entry.status_simpan.label(),
                    );
                    ui.end_row();
                }
            });
    });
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
