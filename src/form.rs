use crate::models::{LogbookEntry, LogbookStatus};
use crate::theme;
use crate::widgets::{self, Tanggal};
use crate::validation::validate_logbook;
use eframe::egui::{self, RichText};

pub struct LogbookForm {
    tanggal: Tanggal,
    buka_kalender: bool,
    mulai: (u32, u32),
    selesai: (u32, u32),
    kegiatan: String,
    sesuai: bool,
    matkul: String,
    benar: bool,
    errors: Vec<String>,
}

impl LogbookForm {
    pub fn new(today: &str) -> Self {
        Self {
            tanggal: Tanggal::parse(today),
            buka_kalender: false,
            mulai: (8, 0),
            selesai: (16, 0),
            kegiatan: String::new(),
            sesuai: false,
            matkul: String::new(),
            benar: false,
            errors: Vec::new(),
        }
    }

    /// Kosongkan isian setelah tersimpan; tanggal dan jam dipertahankan.
    pub fn clear(&mut self) {
        self.kegiatan.clear();
        self.benar = false;
        self.errors.clear();
    }

    /// Mengembalikan entri (dan peringatan) jika isian valid dan diminta simpan.
    pub fn show(&mut self, ui: &mut egui::Ui, minggu: u32) -> Option<(LogbookEntry, Vec<String>)> {
        ui.horizontal(|ui| {
            ui.label("Jam");
            widgets::jam(ui, &mut self.mulai);
            ui.add_space(8.0);
            ui.label("sampai");
            ui.add_space(8.0);
            widgets::jam(ui, &mut self.selesai);
        });
        widgets::kalender(ui, &mut self.tanggal, &mut self.buka_kalender);
        ui.add(egui::TextEdit::multiline(&mut self.kegiatan)
            .hint_text("Hari ini ngapain saja?")
            .desired_rows(4)
            .char_limit(crate::validation::MAX_KEGIATAN_CHARS)
            .desired_width(f32::INFINITY));
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.sesuai, "Sesuai mata kuliah");
            if self.sesuai {
                ui.add(egui::TextEdit::singleline(&mut self.matkul).hint_text("Nama mata kuliah"));
            }
        });
        ui.checkbox(&mut self.benar, "Data yang saya isi benar");

        let shortcut = ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter));
        let clicked = theme::primary_button(ui, "Simpan (Ctrl+Enter)").clicked();
        for e in &self.errors {
            ui.label(RichText::new(e).size(12.0));
        }
        if !(clicked || shortcut) {
            return None;
        }

        let entry = LogbookEntry {
            id: 0,
            minggu,
            tanggal: self.tanggal.iso(),
            jam_mulai: format!("{:02}:{:02}", self.mulai.0, self.mulai.1),
            jam_selesai: format!("{:02}:{:02}", self.selesai.0, self.selesai.1),
            kegiatan: self.kegiatan.trim().to_string(),
            sesuai_matkul: self.sesuai,
            matkul_terkait: if self.sesuai { self.matkul.trim().to_string() } else { String::new() },
            pernyataan_kebenaran: self.benar,
            status_simpan: LogbookStatus::Tersimpan,
            file_progres: None,
            file_foto: None,
        };
        let report = validate_logbook(&entry);
        let ok = report.is_ok();
        self.errors = report.errors;
        ok.then_some((entry, report.warnings))
    }
}
