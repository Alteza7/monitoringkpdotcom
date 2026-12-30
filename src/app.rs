mod admin;
mod dashboard;
mod documents;
mod logbook;
mod notes;
mod sidebar;
mod table;
mod top_bar;

use crate::models::Session;
use crate::repository::{LogbookRepository, MockRepository};
use eframe::egui;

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
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let total_weeks = self
            .repo
            .summary(self.active_week, DEMO_TODAY)
            .total_minggu_kp;
        if self.active_week > total_weeks {
            self.active_week = total_weeks;
        }

        self.render_sidebar(ui);

        let central_frame = egui::Frame::new()
            .fill(crate::theme::BG)
            .inner_margin(egui::Margin::symmetric(24, 20));

        egui::CentralPanel::default()
            .frame(central_frame)
            .show(ui, |ui| {
                let full_rect = ui.max_rect();
                crate::theme::draw_dot_grid(ui.painter(), full_rect.expand(24.0));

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
