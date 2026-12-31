use crate::ui::theme;
use crate::ui::widgets::{self, Tanggal};
use monitoringkpdotcom::core::models::{LogbookEntry, LogbookStatus, LogbookSyncStatus};
use monitoringkpdotcom::core::validation::{MAX_KEGIATAN_CHARS, validate_logbook};
use monitoringkpdotcom::portal::PortalCourseOption;
use eframe::egui::{self, RichText};

pub struct LogbookForm {
    tanggal: Tanggal,
    buka_kalender: bool,
    mulai: (u32, u32),
    selesai: (u32, u32),
    kegiatan: String,
    sesuai: Option<bool>,
    matkul: String,
    matkul_id: String,
    matkul_search: String,
    benar: bool,
    errors: Vec<String>,
}

impl LogbookForm {
    pub fn new(today: &str) -> Self {
        Self {
            tanggal: Tanggal::parse(today),
            buka_kalender: false,
            mulai: (8, 0),
            selesai: (17, 0),
            kegiatan: String::new(),
            sesuai: None,
            matkul: String::new(),
            matkul_id: String::new(),
            matkul_search: String::new(),
            benar: false,
            errors: Vec::new(),
        }
    }

    pub fn tanggal_iso(&self) -> String {
        self.tanggal.iso()
    }

    pub fn clear(&mut self) {
        self.kegiatan.clear();
        self.sesuai = None;
        self.matkul.clear();
        self.matkul_id.clear();
        self.matkul_search.clear();
        self.benar = false;
        self.errors.clear();
    }

    pub fn show(&mut self, ui: &mut egui::Ui, minggu: u32) -> Option<(LogbookEntry, Vec<String>)> {
        self.show_with_portal_courses(ui, minggu, &[], "Simpan (Ctrl+Enter)", "local_logbook_form")
            .map(|(entry, _, warnings)| (entry, warnings))
    }

    pub fn show_with_portal_courses(
        &mut self,
        ui: &mut egui::Ui,
        minggu: u32,
        courses: &[PortalCourseOption],
        submit_label: &str,
        id_salt: &str,
    ) -> Option<(LogbookEntry, String, Vec<String>)> {
        ui.horizontal(|ui| {
            ui.label("Jam");
            widgets::jam(ui, &mut self.mulai);
            ui.add_space(8.0);
            ui.label("sampai");
            ui.add_space(8.0);
            widgets::jam(ui, &mut self.selesai);
        });
        widgets::kalender(ui, &mut self.tanggal, &mut self.buka_kalender);
        ui.add(
            egui::TextEdit::multiline(&mut self.kegiatan)
                .hint_text("Hari ini ngapain saja? (Maks. 4000 karakter)")
                .desired_rows(4)
                .char_limit(MAX_KEGIATAN_CHARS)
                .desired_width(f32::INFINITY),
        );
        ui.label(
            RichText::new(
                "Apakah kegiatan yang dikerjakan/materi yang didapat sesuai dengan mata kuliah yang diajarkan?",
            )
            .size(12.5)
            .color(theme::text()),
        );
        ui.horizontal(|ui| {
            if ui.radio(self.sesuai == Some(true), "Ya").clicked() {
                self.sesuai = Some(true);
            }
            if ui.radio(self.sesuai == Some(false), "Tidak").clicked() {
                self.sesuai = Some(false);
                self.matkul.clear();
                self.matkul_id.clear();
                self.matkul_search.clear();
            }
        });
        if self.sesuai == Some(true) {
            if courses.is_empty() {
                ui.add(
                    egui::TextEdit::singleline(&mut self.matkul)
                        .hint_text("Nama mata kuliah")
                        .desired_width(360.0),
                );
            } else {
                let selected_text = if self.matkul.is_empty() {
                    "Pilih Matakuliah".to_string()
                } else {
                    self.matkul.clone()
                };
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Jika Ya, pilih mata kuliah:").size(12.0).color(theme::muted()));
                    egui::ComboBox::from_id_salt((id_salt, "matakuliah"))
                        .width(420.0)
                        .selected_text(selected_text)
                        .show_ui(ui, |ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.matkul_search)
                                    .hint_text("Cari kode atau nama mata kuliah…")
                                    .desired_width(f32::INFINITY),
                            );
                            ui.separator();
                            let query = self.matkul_search.trim().to_ascii_lowercase();
                            egui::ScrollArea::vertical()
                                .max_height(240.0)
                                .show(ui, |ui| {
                                    let mut any = false;
                                    for course in courses {
                                        if !query.is_empty()
                                            && !course.label.to_ascii_lowercase().contains(&query)
                                        {
                                            continue;
                                        }
                                        any = true;
                                        let is_selected = self.matkul_id == course.id;
                                        if ui.selectable_label(is_selected, &course.label).clicked()
                                        {
                                            self.matkul_id = course.id.clone();
                                            self.matkul = course.label.clone();
                                        }
                                    }
                                    if !any {
                                        ui.label(
                                            RichText::new("Tidak ada mata kuliah yang cocok.")
                                                .size(12.0)
                                                .color(theme::dim()),
                                        );
                                    }
                                });
                        });
                });
            }
        }
        ui.checkbox(
            &mut self.benar,
            "Saya menyatakan bahwa apa yang saya isikan dalam form ini adalah benar adanya.",
        );

        let shortcut = ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter));
        let clicked = theme::primary_button(ui, submit_label).clicked();
        for e in &self.errors {
            ui.label(RichText::new(e).size(12.0).color(theme::text()));
        }
        if !(clicked || shortcut) {
            return None;
        }

        let Some(sesuai_matkul) = self.sesuai else {
            self.errors = vec![
                "Pertanyaan kesesuaian mata kuliah wajib dijawab (Ya / Tidak).".to_string(),
            ];
            return None;
        };

        let entry = LogbookEntry {
            id: 0,
            portal_id: None,
            minggu,
            tanggal: self.tanggal.iso(),
            jam_mulai: format!("{:02}:{:02}", self.mulai.0, self.mulai.1),
            jam_selesai: format!("{:02}:{:02}", self.selesai.0, self.selesai.1),
            kegiatan: self.kegiatan.trim().to_string(),
            sesuai_matkul,
            matkul_terkait: if sesuai_matkul {
                self.matkul.trim().to_string()
            } else {
                String::new()
            },
            pernyataan_kebenaran: self.benar,
            status_simpan: LogbookStatus::Tersimpan,
            file_progres: None,
            file_foto: None,
            sync_status: LogbookSyncStatus::LocalCreated,
            created_at: String::new(),
            updated_at: String::new(),
        };
        let mut report = validate_logbook(&entry);
        if sesuai_matkul && !courses.is_empty() && self.matkul_id.trim().is_empty() {
            report
                .errors
                .push("Mata kuliah wajib dipilih dari daftar portal jika memilih 'Ya'.".to_string());
        }
        let ok = report.is_ok();
        self.errors = report.errors;
        let selected_id = if sesuai_matkul {
            self.matkul_id.trim().to_string()
        } else {
            String::new()
        };
        ok.then_some((entry, selected_id, report.warnings))
    }

    pub fn load(&mut self, entry: &LogbookEntry) {
        self.tanggal = Tanggal::parse(&entry.tanggal);
        if let (Some((h, m)), Some((eh, em))) = (
            entry
                .jam_mulai
                .split_once(':')
                .and_then(|(h, m)| Some((h.parse::<u32>().ok()?, m.parse::<u32>().ok()?))),
            entry
                .jam_selesai
                .split_once(':')
                .and_then(|(h, m)| Some((h.parse::<u32>().ok()?, m.parse::<u32>().ok()?))),
        ) {
            self.mulai = (h, m);
            self.selesai = (eh, em);
        }
        self.kegiatan = entry.kegiatan.clone();
        self.sesuai = Some(entry.sesuai_matkul);
        self.matkul = entry.matkul_terkait.clone();
        self.matkul_id.clear();
        self.matkul_search.clear();
        self.benar = entry.pernyataan_kebenaran;
        self.errors.clear();
    }
}
