use crate::core::models::{DocumentKind, LogbookEntry};

pub const MAX_KEGIATAN_CHARS: usize = 4000;
pub const MAX_PDF_BYTES: u64 = 1_048_576;
pub const MAX_FOTO_BYTES: u64 = 512_000;

const RISKY_SQL_KEYWORDS: [&str; 4] = ["select", "insert", "update", "delete"];

#[derive(Debug, Default, Clone)]
pub struct ValidationReport {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

impl ValidationReport {
    pub fn is_ok(&self) -> bool {
        self.errors.is_empty()
    }
}

pub fn parse_hhmm(input: &str) -> Option<u32> {
    let s = input.trim();
    if s.len() != 5 || s.as_bytes()[2] != b':' {
        return None;
    }
    let hour: u32 = s[0..2].parse().ok()?;
    let minute: u32 = s[3..5].parse().ok()?;
    if hour > 23 || minute > 59 {
        return None;
    }
    Some(hour * 60 + minute)
}

pub fn find_risky_keywords(text: &str) -> Vec<&'static str> {
    let mut found = Vec::new();
    let lower = text.to_lowercase();
    let tokens: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|t| !t.is_empty())
        .collect();

    for kw in RISKY_SQL_KEYWORDS {
        if tokens.contains(&kw) {
            found.push(kw);
        }
    }
    found
}

pub fn validate_logbook(entry: &LogbookEntry) -> ValidationReport {
    let mut report = ValidationReport::default();

    let char_count = entry.kegiatan.chars().count();
    if entry.kegiatan.trim().is_empty() {
        report.errors.push("Kegiatan wajib diisi.".to_string());
    } else if char_count > MAX_KEGIATAN_CHARS {
        report.errors.push(format!(
            "Kegiatan melebihi batas {} karakter (saat ini {}).",
            MAX_KEGIATAN_CHARS, char_count
        ));
    }

    match (parse_hhmm(&entry.jam_mulai), parse_hhmm(&entry.jam_selesai)) {
        (Some(start), Some(end)) => {
            if end <= start {
                report
                    .errors
                    .push("Jam selesai harus lebih besar dari jam mulai.".to_string());
            }
        }
        (None, _) => report
            .errors
            .push("Format jam mulai harus HH:MM (contoh 08:00).".to_string()),
        (_, None) => report
            .errors
            .push("Format jam selesai harus HH:MM (contoh 16:30).".to_string()),
    }

    if entry.sesuai_matkul && entry.matkul_terkait.trim().is_empty() {
        report
            .errors
            .push("Mata kuliah terkait wajib diisi jika memilih 'Ya'.".to_string());
    }

    if !entry.pernyataan_kebenaran {
        report
            .errors
            .push("Pernyataan kebenaran wajib dicentang sebelum menyimpan.".to_string());
    }

    let mut risky = find_risky_keywords(&entry.kegiatan);
    for kw in find_risky_keywords(&entry.matkul_terkait) {
        if !risky.contains(&kw) {
            risky.push(kw);
        }
    }
    if !risky.is_empty() {
        report.warnings.push(format!(
            "Peringatan: teks mengandung kata {} yang bisa membuat sistem asli gagal menyimpan.",
            risky.join(", ")
        ));
    }

    if entry.tanggal.trim().is_empty() {
        report.errors.push("Tanggal wajib diisi.".to_string());
    } else if chrono::NaiveDate::parse_from_str(&entry.tanggal, "%Y-%m-%d").is_err() {
        report
            .errors
            .push("Format tanggal harus YYYY-MM-DD.".to_string());
    }

    report
}

pub fn validate_document(kind: DocumentKind, file_name: &str, size_bytes: u64) -> ValidationReport {
    let mut report = ValidationReport::default();
    let lower = file_name.trim().to_lowercase();

    match kind {
        DocumentKind::ProgresPdf => {
            if !lower.ends_with(".pdf") {
                report
                    .errors
                    .push("File progres harus berformat PDF (.pdf).".to_string());
            }
            if size_bytes > MAX_PDF_BYTES {
                report
                    .errors
                    .push("Ukuran file PDF maksimal 1 MB.".to_string());
            }
        }
        DocumentKind::FotoJpg => {
            if !(lower.ends_with(".jpg") || lower.ends_with(".jpeg")) {
                report
                    .errors
                    .push("Foto dokumentasi harus berformat JPG/JPEG (.jpg/.jpeg).".to_string());
            }
            if size_bytes > MAX_FOTO_BYTES {
                report
                    .errors
                    .push("Ukuran foto maksimal 500 KB.".to_string());
            }
        }
    }

    if size_bytes == 0 {
        report
            .errors
            .push("Ukuran file tidak boleh 0 byte.".to_string());
    }

    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::models::{LogbookStatus, LogbookSyncStatus, Role};

    fn sample_entry() -> LogbookEntry {
        LogbookEntry {
            id: 1,
            portal_id: None,
            minggu: 1,
            tanggal: "2026-12-28".to_string(),
            jam_mulai: "08:00".to_string(),
            jam_selesai: "16:00".to_string(),
            kegiatan: "Setup lingkungan pengembangan dan dokumentasi API.".to_string(),
            sesuai_matkul: true,
            matkul_terkait: "Pemrograman Web".to_string(),
            pernyataan_kebenaran: true,
            status_simpan: LogbookStatus::Tersimpan,
            file_progres: None,
            file_foto: None,
            sync_status: LogbookSyncStatus::LocalCreated,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    #[test]
    fn valid_entry_passes() {
        let report = validate_logbook(&sample_entry());
        assert!(report.is_ok());
        assert!(report.warnings.is_empty());
    }

    #[test]
    fn invalid_time_and_order_fail() {
        let mut entry = sample_entry();
        entry.jam_mulai = "8:00".to_string();
        assert!(!validate_logbook(&entry).is_ok());

        entry.jam_mulai = "16:00".to_string();
        entry.jam_selesai = "15:30".to_string();
        assert!(!validate_logbook(&entry).is_ok());
    }

    #[test]
    fn max_kegiatan_and_required_matkul() {
        let mut entry = sample_entry();
        entry.kegiatan = "a".repeat(MAX_KEGIATAN_CHARS + 1);
        assert!(!validate_logbook(&entry).is_ok());

        let mut entry2 = sample_entry();
        entry2.matkul_terkait = "   ".to_string();
        assert!(!validate_logbook(&entry2).is_ok());
    }

    #[test]
    fn warns_on_risky_sql_keywords() {
        let mut entry = sample_entry();
        entry.kegiatan = "Melakukan select data dan update konfigurasi layanan.".to_string();
        let report = validate_logbook(&entry);
        assert!(report.is_ok());
        assert_eq!(report.warnings.len(), 1);
        assert!(report.warnings[0].contains("select"));
        assert!(report.warnings[0].contains("update"));
    }

    #[test]
    fn validates_document_limits() {
        assert!(validate_document(DocumentKind::ProgresPdf, "minggu1.pdf", MAX_PDF_BYTES).is_ok());
        assert!(
            !validate_document(DocumentKind::ProgresPdf, "minggu1.pdf", MAX_PDF_BYTES + 1).is_ok()
        );
        assert!(!validate_document(DocumentKind::ProgresPdf, "minggu1.docx", 1024).is_ok());

        assert!(validate_document(DocumentKind::FotoJpg, "foto.jpeg", MAX_FOTO_BYTES).is_ok());
        assert!(!validate_document(DocumentKind::FotoJpg, "foto.jpg", MAX_FOTO_BYTES + 1).is_ok());
        assert!(!validate_document(DocumentKind::FotoJpg, "foto.png", 1024).is_ok());
    }

    #[test]
    fn guest_never_gets_admin_access() {
        assert!(!Role::Tamu.can_access_admin());
        assert!(Role::Tamu.is_read_only());
        assert!(!Role::Mahasiswa.can_access_admin());
        assert!(Role::Admin.can_access_admin());
    }
}
