use crate::models::{DocumentKind, LogbookEntry, Session};
use crate::repository::{LogbookRepository, MockRepository};
use crate::theme;
use eframe::egui::{self, Color32, Margin, RichText, Stroke, StrokeKind, Vec2};

const DEMO_TODAY: &str = "2026-12-30";
const MOCK_DB_PATH: &str = "data/mock_db.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NavSection {
    Ringkas,
    Logbook,
    Dokumen,
    Catatan,
    Admin,
}

impl NavSection {
    const ALL: [NavSection; 5] = [
        NavSection::Ringkas,
        NavSection::Logbook,
        NavSection::Dokumen,
        NavSection::Catatan,
        NavSection::Admin,
    ];

    fn label(self) -> &'static str {
        match self {
            NavSection::Ringkas => "Ringkas",
            NavSection::Logbook => "Logbook",
            NavSection::Dokumen => "Dokumen",
            NavSection::Catatan => "Catatan",
            NavSection::Admin => "Admin",
        }
    }

    fn subtitle(self) -> &'static str {
        match self {
            NavSection::Ringkas => "Rekap mingguan, kelengkapan, dan aktivitas terbaru",
            NavSection::Logbook => "Daftar entri harian (form tambah/edit di Tahap 2)",
            NavSection::Dokumen => "Arsip PDF progres dan foto kegiatan (upload di Tahap 3)",
            NavSection::Catatan => "Catatan pembimbing PENS & perusahaan (form di Tahap 3)",
            NavSection::Admin => "Manajemen hak akses & sesi (khusus Admin, Tahap 4)",
        }
    }
}

pub struct App {
    repo: MockRepository,
    session: Session,
    active_section: NavSection,
    active_week: u32,
    notice: Option<String>,
}

impl App {
    pub fn new() -> Self {
        let repo = MockRepository::load_or_seed(MOCK_DB_PATH);
        let notice = Some(format!("Tahap 1 siap — {}", repo.last_storage_note()));
        Self {
            repo,
            session: Session::guest(),
            active_section: NavSection::Ringkas,
            active_week: 1,
            notice,
        }
    }

    fn render_sidebar(&mut self, ui: &mut egui::Ui) {
        let sidebar_frame = egui::Frame::new()
            .fill(theme::SIDEBAR_BG)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .inner_margin(Margin::symmetric(14, 18));

        egui::Panel::left("kp_sidebar")
            .exact_size(204.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(sidebar_frame)
            .show(ui, |ui| {
                // Brand header: KP
                ui.horizontal(|ui| {
                    egui::Frame::new()
                        .fill(theme::TEXT)
                        .corner_radius(egui::CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(9, 5))
                        .show(ui, |ui| {
                            ui.label(RichText::new("KP").size(14.0).strong().color(theme::BG));
                        });
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(RichText::new("Monitoring KP").size(13.5).strong().color(theme::TEXT));
                        ui.label(RichText::new("Desktop • Monokrom").size(10.5).color(theme::MUTED));
                    });
                });

                ui.add_space(20.0);
                ui.label(RichText::new("MENU").size(10.5).color(theme::DIM).strong());
                ui.add_space(4.0);

                for section in NavSection::ALL {
                    let selected = self.active_section == section;
                    let prefix = if selected { "> " } else { "  " };
                    let suffix = if section == NavSection::Admin && !self.session.can_access_admin() {
                        " [x]"
                    } else {
                        ""
                    };
                    let text_color = if selected { theme::TEXT } else { theme::MUTED };
                    let bg_fill = if selected {
                        theme::SURFACE_BOTTOM
                    } else {
                        Color32::TRANSPARENT
                    };
                    let border = if selected {
                        Stroke::new(1.0, theme::BORDER_STRONG)
                    } else {
                        Stroke::NONE
                    };

                    let btn = egui::Button::new(
                        RichText::new(format!("{prefix}{}{suffix}", section.label()))
                            .size(13.0)
                            .strong()
                            .color(text_color),
                    )
                    .fill(bg_fill)
                    .stroke(border)
                    .corner_radius(egui::CornerRadius::same(theme::CONTROL_RADIUS))
                    .min_size(Vec2::new(ui.available_width(), 34.0));

                    if ui.add(btn).clicked() {
                        self.active_section = section;
                    }
                }

                // Bottom session & identity card inside sidebar
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    egui::Frame::new()
                        .fill(theme::SURFACE_TOP)
                        .stroke(Stroke::new(1.0, theme::BORDER))
                        .corner_radius(egui::CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(10, 10))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 3.0;
                            ui.label(
                                RichText::new(format!(
                                    "{} {}",
                                    self.session.role.icon(),
                                    self.session.role.label()
                                ))
                                .size(11.0)
                                .strong()
                                .color(theme::TEXT),
                            );
                            ui.label(
                                RichText::new(&self.session.display_name)
                                    .size(11.5)
                                    .color(theme::MUTED),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "Sesi {} • {} mnt",
                                    if self.session.active { "Aktif" } else { "Habis" },
                                    self.session.timeout_minutes
                                ))
                                .size(10.5)
                                .color(theme::DIM),
                            );
                            if self.session.is_read_only() {
                                ui.add_space(2.0);
                                theme::status_badge(ui, "◇", "Read-Only Demo");
                            }
                        });

                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(format!(
                            "TA {} • {}",
                            self.repo.identitas().tahun_ajaran,
                            self.repo.identitas().semester
                        ))
                        .size(10.5)
                        .color(theme::DIM),
                    );
                });
            });
    }

    fn render_top_bar(&mut self, ui: &mut egui::Ui, total_weeks: u32) {
        let heading = match self.active_section {
            NavSection::Ringkas => format!("Minggu {}", self.active_week),
            other => other.label().to_string(),
        };

        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.horizontal(|ui| {
                    ui.label(RichText::new(heading).size(24.0).strong().color(theme::TEXT));
                    ui.add_space(8.0);
                    if ui
                        .add_enabled(
                            self.active_week > 1,
                            egui::Button::new(RichText::new("<").color(theme::TEXT))
                                .fill(theme::SURFACE_BOTTOM)
                                .stroke(Stroke::new(1.0, theme::BORDER))
                                .corner_radius(egui::CornerRadius::same(6)),
                        )
                        .clicked()
                    {
                        self.active_week -= 1;
                    }
                    ui.label(
                        RichText::new(format!("M{}/{}", self.active_week, total_weeks))
                            .size(11.5)
                            .color(theme::MUTED),
                    );
                    if ui
                        .add_enabled(
                            self.active_week < total_weeks,
                            egui::Button::new(RichText::new(">").color(theme::TEXT))
                                .fill(theme::SURFACE_BOTTOM)
                                .stroke(Stroke::new(1.0, theme::BORDER))
                                .corner_radius(egui::CornerRadius::same(6)),
                        )
                        .clicked()
                    {
                        self.active_week += 1;
                    }
                });
                ui.label(
                    RichText::new(self.active_section.subtitle())
                        .size(12.0)
                        .color(theme::MUTED),
                );
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::primary_button(ui, "+ Logbook").clicked() {
                    if self.session.is_read_only() {
                        self.notice = Some(
                            "Mode Tamu bersifat READ-ONLY. Login mahasiswa tersedia pada Tahap 4."
                                .to_string(),
                        );
                    } else {
                        self.notice = Some(
                            "Form tambah logbook beserta validasi penuh dikerjakan pada Tahap 2."
                                .to_string(),
                        );
                    }
                    self.active_section = NavSection::Logbook;
                }
                if theme::secondary_button(ui, "Info Data").clicked() {
                    self.notice = Some(format!(
                        "Repository aktif: MockRepository ({})",
                        self.repo.storage_path_label()
                    ));
                }
            });
        });

        if let Some(msg) = self.notice.clone() {
            ui.add_space(10.0);
            egui::Frame::new()
                .fill(theme::SURFACE_TOP)
                .stroke(Stroke::new(1.0, theme::BORDER_STRONG))
                .corner_radius(egui::CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 7))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("›").color(theme::TEXT).strong());
                        ui.label(RichText::new(msg).size(11.5).color(theme::MUTED));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(RichText::new("×").size(12.0).color(theme::MUTED))
                                        .frame(false),
                                )
                                .clicked()
                            {
                                self.notice = None;
                            }
                        });
                    });
                });
        }
    }

    fn render_ringkas(&mut self, ui: &mut egui::Ui) {
        let summary = self.repo.summary(self.active_week, DEMO_TODAY);
        let identitas = self.repo.identitas().clone();
        let week_entries: Vec<LogbookEntry> = self
            .repo
            .logbooks_by_week(self.active_week)
            .into_iter()
            .cloned()
            .collect();

        // Row 1: 3 stat cards (Entri, Foto, PDF) matching requested layout
        ui.columns(3, |cols| {
            theme::stat_card(
                &mut cols[0],
                "Entri",
                &format!("{}", summary.entri_minggu_ini),
                &format!(
                    "Hari ini {}  •  Total {} entri",
                    summary.entri_hari_ini, summary.total_entri
                ),
                "≡",
            );
            theme::stat_card(
                &mut cols[1],
                "Foto",
                &format!("{}", summary.foto_minggu_ini),
                &format!("Total {} file JPG/JPEG (maks 500 KB)", summary.total_foto),
                "[IMG]",
            );
            theme::stat_card(
                &mut cols[2],
                "PDF",
                &format!("{}", summary.pdf_minggu_ini),
                &format!("Total {} file PDF (min 1x/minggu)", summary.total_pdf),
                "[PDF]",
            );
        });

        ui.add_space(12.0);

        // Row 2: Tabel rekap mini window card
        theme::window_card(
            ui,
            &format!("Tabel Rekap — Minggu {}", self.active_week),
            Some(&format!("{} entri", week_entries.len())),
            |ui| {
                render_rekap_table(ui, &week_entries);
            },
        );

        ui.add_space(12.0);

        // Row 3: Kelengkapan & Identitas + Riwayat Aktivitas
        ui.columns(2, |cols| {
            theme::window_card(
                &mut cols[0],
                "Kelengkapan & Identitas KP",
                Some("Demo"),
                |ui| {
                    let logbook_pct = (summary.kelengkapan_logbook_pct * 100.0).round() as u32;
                    let dok_pct = (summary.kelengkapan_dokumentasi_pct * 100.0).round() as u32;

                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Logbook Mingguan").size(12.0).color(theme::MUTED));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(format!("{logbook_pct}%")).size(12.0).strong().color(theme::TEXT));
                        });
                    });
                    theme::progress_bar(ui, summary.kelengkapan_logbook_pct, 8.0);
                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Dokumentasi Mingguan (PDF + Foto)").size(12.0).color(theme::MUTED));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(format!("{dok_pct}%")).size(12.0).strong().color(theme::TEXT));
                        });
                    });
                    theme::progress_bar(ui, summary.kelengkapan_dokumentasi_pct, 8.0);
                    ui.add_space(12.0);

                    egui::Grid::new("identitas_grid")
                        .num_columns(2)
                        .spacing([14.0, 6.0])
                        .show(ui, |ui| {
                            info_row(ui, "Nama", &identitas.nama);
                            info_row(ui, "NRP", &identitas.nrp);
                            info_row(ui, "Pembimbing PENS", &identitas.pembimbing_pens);
                            info_row(ui, "Tempat KP", &identitas.tempat_kp);
                            info_row(
                                ui,
                                "Periode",
                                &format!("{} s.d. {}", identitas.tanggal_mulai, identitas.tanggal_selesai),
                            );
                            info_row(
                                ui,
                                "Tahun / Semester",
                                &format!("{} ({})", identitas.tahun_ajaran, identitas.semester),
                            );
                        });
                },
            );

            theme::window_card(
                &mut cols[1],
                "Riwayat Aktivitas",
                Some("Terbaru"),
                |ui| {
                    for activity in self.repo.activities().iter().take(5) {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("•").color(theme::TEXT));
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(&activity.aksi).size(12.0).strong().color(theme::TEXT));
                                    ui.label(RichText::new("—").size(11.0).color(theme::DIM));
                                    ui.label(RichText::new(&activity.detail).size(11.5).color(theme::MUTED));
                                });
                                ui.label(
                                    RichText::new(format!("{}  •  {}", activity.waktu, activity.aktor))
                                        .size(10.5)
                                        .color(theme::DIM),
                                );
                            });
                        });
                        ui.add_space(6.0);
                    }
                },
            );
        });
    }

    fn render_logbook_preview(&mut self, ui: &mut egui::Ui) {
        let entries: Vec<LogbookEntry> = self.repo.logbooks().to_vec();
        theme::window_card(
            ui,
            "Daftar Logbook Harian",
            Some("Tahap 2: Form & CRUD"),
            |ui| {
                ui.label(
                    RichText::new("Tahap 1 menampilkan data dummy dari MockRepository. Form input (maks 4000 karakter, validasi HH:MM, matkul wajib jika 'Ya', peringatan kata SQL, status simpan, dan hapus dengan konfirmasi) akan diaktifkan pada Tahap 2.")
                        .size(12.0)
                        .color(theme::MUTED),
                );
                ui.add_space(10.0);
                render_rekap_table(ui, &entries);
            },
        );
    }

    fn render_dokumen_preview(&mut self, ui: &mut egui::Ui) {
        let docs = self.repo.documents_by_week(self.active_week);
        theme::window_card(
            ui,
            &format!("Dokumentasi — Minggu {}", self.active_week),
            Some("Tahap 3: Upload & Buka File"),
            |ui| {
                ui.label(
                    RichText::new("Aturan aktif pada modul validasi: PDF progres maks 1 MB (minimal 1x seminggu), foto JPG/JPEG maks 500 KB.")
                        .size(12.0)
                        .color(theme::MUTED),
                );
                ui.add_space(10.0);

                if docs.is_empty() {
                    ui.label(RichText::new("Belum ada dokumen pada minggu ini.").color(theme::DIM));
                    return;
                }

                for doc in docs {
                    egui::Frame::new()
                        .fill(theme::SURFACE_TOP)
                        .stroke(Stroke::new(1.0, theme::BORDER))
                        .corner_radius(egui::CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(12, 10))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                theme::status_badge(ui, doc.kind.icon(), doc.kind.label());
                                ui.label(RichText::new(&doc.file_name).size(12.5).strong().color(theme::TEXT));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let kb = doc.size_bytes as f32 / 1024.0;
                                    ui.label(RichText::new(format!("{kb:.0} KB • {}", doc.tanggal_upload)).size(11.0).color(theme::MUTED));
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
    }

    fn render_catatan_preview(&mut self, ui: &mut egui::Ui) {
        let notes = self.repo.notes_by_week(self.active_week);
        theme::window_card(
            ui,
            &format!("Catatan Pembimbing — Minggu {}", self.active_week),
            Some("Tahap 3: Tambah & Riwayat"),
            |ui| {
                if notes.is_empty() {
                    ui.label(RichText::new("Belum ada catatan pembimbing pada minggu ini.").color(theme::DIM));
                    return;
                }
                for note in notes {
                    egui::Frame::new()
                        .fill(theme::SURFACE_TOP)
                        .stroke(Stroke::new(1.0, theme::BORDER))
                        .corner_radius(egui::CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(12, 10))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.horizontal(|ui| {
                                theme::status_badge(ui, "▪", note.source.label());
                                ui.label(RichText::new(&note.author).size(12.0).strong().color(theme::TEXT));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.label(RichText::new(&note.tanggal).size(11.0).color(theme::DIM));
                                });
                            });
                            ui.add_space(6.0);
                            ui.label(RichText::new(&note.isi).size(12.0).color(theme::MUTED));
                        });
                    ui.add_space(8.0);
                }
            },
        );
    }

    fn render_admin_gate(&mut self, ui: &mut egui::Ui) {
        if !self.session.can_access_admin() {
            theme::window_card(ui, "Akses Terbatas", Some("Tahap 4: Auth & Role"), |ui| {
                theme::status_badge(ui, "[x]", "Khusus Role Admin");
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Sesi saat ini adalah Tamu (READ-ONLY) dengan data demo. Mode tamu tidak pernah mendapat akses admin maupun manajemen hak akses.")
                        .size(12.5)
                        .color(theme::MUTED),
                );
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Login akun (mock), sesi + timeout, dan manajemen role akan dibangun pada Tahap 4.")
                        .size(11.5)
                        .color(theme::DIM),
                );
            });
            return;
        }

        theme::window_card(ui, "Manajemen Akun & Hak Akses", Some("Admin"), |ui| {
            for acc in self.repo.accounts() {
                ui.horizontal(|ui| {
                    theme::status_badge(ui, acc.role.icon(), acc.role.label());
                    ui.label(RichText::new(&acc.display_name).color(theme::TEXT));
                    ui.label(RichText::new(format!("({})", acc.username)).color(theme::DIM));
                });
            }
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let total_weeks = self.repo.summary(self.active_week, DEMO_TODAY).total_minggu_kp;
        if self.active_week > total_weeks {
            self.active_week = total_weeks;
        }

        self.render_sidebar(ui);

        let central_frame = egui::Frame::new()
            .fill(theme::BG)
            .inner_margin(Margin::symmetric(24, 20));

        egui::CentralPanel::default()
            .frame(central_frame)
            .show(ui, |ui| {
                // Draw subtle dot grid across the background canvas
                let full_rect = ui.max_rect();
                theme::draw_dot_grid(ui.painter(), full_rect.expand(24.0));

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.render_top_bar(ui, total_weeks);
                        ui.add_space(16.0);

                        match self.active_section {
                            NavSection::Ringkas => self.render_ringkas(ui),
                            NavSection::Logbook => self.render_logbook_preview(ui),
                            NavSection::Dokumen => self.render_dokumen_preview(ui),
                            NavSection::Catatan => self.render_catatan_preview(ui),
                            NavSection::Admin => self.render_admin_gate(ui),
                        }
                    });
            });
    }
}

fn info_row(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.label(RichText::new(label).size(11.5).color(theme::DIM));
    ui.label(RichText::new(value).size(12.0).color(theme::TEXT));
    ui.end_row();
}

fn render_rekap_table(ui: &mut egui::Ui, entries: &[LogbookEntry]) {
    if entries.is_empty() {
        ui.label(RichText::new("Belum ada entri logbook pada periode ini.").size(12.0).color(theme::DIM));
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
                    ui.label(RichText::new(header).size(11.5).strong().color(theme::MUTED));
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
                        Stroke::new(0.5, Color32::from_rgb(0x23, 0x23, 0x23)),
                        StrokeKind::Inside,
                    );

                    ui.label(RichText::new(format!("{}", idx + 1)).size(12.0).color(theme::DIM));
                    ui.label(RichText::new(&entry.tanggal).size(12.0).color(theme::TEXT));
                    ui.label(
                        RichText::new(format!("{}-{}", entry.jam_mulai, entry.jam_selesai))
                            .size(11.5)
                            .color(theme::MUTED),
                    );
                    let snippet = truncate_chars(&entry.kegiatan, 56);
                    ui.label(RichText::new(snippet).size(12.0).color(theme::TEXT));
                    let matkul = if entry.sesuai_matkul {
                        entry.matkul_terkait.as_str()
                    } else {
                        "—"
                    };
                    ui.label(RichText::new(matkul).size(11.5).color(theme::MUTED));
                    ui.label(
                        RichText::new(entry.file_progres.as_deref().unwrap_or("—"))
                            .size(11.5)
                            .color(theme::MUTED),
                    );
                    ui.label(
                        RichText::new(entry.file_foto.as_deref().unwrap_or("—"))
                            .size(11.5)
                            .color(theme::MUTED),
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

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}...")
    } else {
        collected
    }
}
