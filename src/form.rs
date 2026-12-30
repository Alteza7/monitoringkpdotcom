use crate::models::{LogbookEntry, LogbookStatus};
use crate::theme;
use crate::validation::validate_logbook;
use eframe::egui::{self, RichText};

pub struct LogbookForm {
    tanggal: String,
    mulai: String,
    selesai: String,
    kegiatan: String,
    sesuai: bool,
    matkul: String,
    benar: bool,
    errors: Vec<String>,
}

impl LogbookForm {
    pub fn new(today: &str) -> Self {
        Self {
            tanggal: today.to_string(),
            mulai: "08:00".to_string(),
            selesai: "16:00".to_string(),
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
            ui.label("Tanggal");
            ui.add(egui::TextEdit::singleline(&mut self.tanggal).desired_width(100.0));
            ui.label("Jam");
            ui.add(egui::TextEdit::singleline(&mut self.mulai).desired_width(50.0));
            ui.label("sampai");
            ui.add(egui::TextEdit::singleline(&mut self.selesai).desired_width(50.0));
        });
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
            tanggal: self.tanggal.trim().to_string(),
            jam_mulai: self.mulai.trim().to_string(),
            jam_selesai: self.selesai.trim().to_string(),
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
