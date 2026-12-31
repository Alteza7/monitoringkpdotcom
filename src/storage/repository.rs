use crate::core::models::{
    ActivityRecord, AppDatabase, DashboardSummary, DocumentKind, DocumentRecord, IdentitasKp,
    LogbookEntry, LogbookStatus, LogbookSyncStatus, Role, SupervisorNote, SupervisorSource,
    UserAccount,
};
use crate::storage::database::{DEFAULT_DB_PATH, LogbookDatabase};
use std::fs;
use std::path::{Path, PathBuf};

#[allow(dead_code)]
pub trait LogbookRepository {
    fn identitas(&self) -> &IdentitasKp;
    fn accounts(&self) -> &[UserAccount];
    fn logbooks(&self) -> &[LogbookEntry];
    fn documents(&self) -> &[DocumentRecord];
    fn notes(&self) -> &[SupervisorNote];
    fn activities(&self) -> &[ActivityRecord];

    fn logbooks_by_week(&self, minggu: u32) -> Vec<&LogbookEntry> {
        self.logbooks()
            .iter()
            .filter(|entry| entry.minggu == minggu)
            .collect()
    }

    fn documents_by_week(&self, minggu: u32) -> Vec<&DocumentRecord> {
        self.documents()
            .iter()
            .filter(|doc| doc.minggu == minggu)
            .collect()
    }

    fn notes_by_week(&self, minggu: u32) -> Vec<&SupervisorNote> {
        self.notes()
            .iter()
            .filter(|note| note.minggu == minggu)
            .collect()
    }

    fn summary(&self, active_week: u32, today: &str) -> DashboardSummary;

    fn add_logbook(&mut self, entry: LogbookEntry) -> Result<u64, String>;
    fn update_logbook(&mut self, entry: LogbookEntry) -> Result<(), String>;
    fn delete_logbook(&mut self, id: u64) -> Result<(), String>;
    fn add_document(&mut self, doc: DocumentRecord) -> Result<u64, String>;
    fn add_note(&mut self, note: SupervisorNote) -> Result<u64, String>;
    fn save(&self) -> Result<(), String>;

    fn search_logbooks(&self, query: &str) -> Result<Vec<LogbookEntry>, String>;
}

pub struct MockRepository {
    storage_path: PathBuf,
    db: AppDatabase,
    last_storage_note: String,
    sqlite: Option<LogbookDatabase>,
    student_nrp: Option<String>,
}

impl MockRepository {
    pub fn for_authenticated_student(nama: &str, nrp: &str) -> Result<Self, String> {
        let sqlite = LogbookDatabase::open(DEFAULT_DB_PATH).map_err(|error| error.to_string())?;
        sqlite
            .ensure_student(nrp, nama)
            .map_err(|error| error.to_string())?;
        let mut db = seed_dummy_db();
        db.identitas.nama = nama.to_string();
        db.identitas.nrp = nrp.to_string();
        db.logbooks = sqlite
            .list_by_student(nrp)
            .map_err(|error| error.to_string())?;
        db.documents.clear();
        db.notes.clear();
        db.activities.clear();
        db.accounts.clear();
        Ok(Self {
            storage_path: PathBuf::new(),
            db,
            last_storage_note: format!("Profil CAS terverifikasi untuk NRP {nrp}"),
            sqlite: Some(sqlite),
            student_nrp: Some(nrp.to_string()),
        })
    }

    pub fn load_or_seed(storage_path: impl AsRef<Path>) -> Self {
        let path = storage_path.as_ref().to_path_buf();
        if path.exists() {
            match fs::read_to_string(&path)
                .ok()
                .and_then(|raw| serde_json::from_str::<AppDatabase>(&raw).ok())
            {
                Some(db) => {
                    return Self {
                        last_storage_note: format!("JSON lokal dimuat ({})", path.display()),
                        storage_path: path,
                        db,
                        sqlite: LogbookDatabase::open(DEFAULT_DB_PATH).ok(),
                        student_nrp: None,
                    };
                }
                None => {
                    let db = seed_dummy_db();
                    let repo = Self {
                        last_storage_note: "JSON lokal tidak valid, memakai data demo.".to_string(),
                        storage_path: path,
                        db,
                        sqlite: LogbookDatabase::open(DEFAULT_DB_PATH).ok(),
                        student_nrp: None,
                    };
                    let _ = repo.save();
                    return repo;
                }
            }
        }

        let db = seed_dummy_db();
        let mut repo = Self {
            storage_path: path,
            db,
            last_storage_note: String::new(),
            sqlite: LogbookDatabase::open(DEFAULT_DB_PATH).ok(),
            student_nrp: None,
        };
        repo.last_storage_note = match repo.save() {
            Ok(()) => format!("Seed demo tersimpan ke {}", repo.storage_path.display()),
            Err(err) => format!("Mode memori sementara ({err})"),
        };
        repo
    }

    pub fn last_storage_note(&self) -> &str {
        &self.last_storage_note
    }

    pub fn storage_path_label(&self) -> String {
        self.storage_path.display().to_string()
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.db.next_id;
        self.db.next_id += 1;
        id
    }

    fn push_activity(&mut self, aktor: &str, aksi: &str, detail: String) {
        let id = self.alloc_id();
        self.db.activities.insert(
            0,
            ActivityRecord {
                id,
                waktu: "2026-12-30 09:00".to_string(),
                aktor: aktor.to_string(),
                aksi: aksi.to_string(),
                detail,
            },
        );
    }
}

impl LogbookRepository for MockRepository {
    fn identitas(&self) -> &IdentitasKp {
        &self.db.identitas
    }

    fn accounts(&self) -> &[UserAccount] {
        &self.db.accounts
    }

    fn logbooks(&self) -> &[LogbookEntry] {
        &self.db.logbooks
    }

    fn documents(&self) -> &[DocumentRecord] {
        &self.db.documents
    }

    fn notes(&self) -> &[SupervisorNote] {
        &self.db.notes
    }

    fn activities(&self) -> &[ActivityRecord] {
        &self.db.activities
    }

    fn summary(&self, active_week: u32, today: &str) -> DashboardSummary {
        let entri_hari_ini = self
            .db
            .logbooks
            .iter()
            .filter(|entry| entry.tanggal == today)
            .count();
        let entri_minggu_ini = self
            .db
            .logbooks
            .iter()
            .filter(|entry| entry.minggu == active_week)
            .count();
        let total_entri = self.db.logbooks.len();
        let total_foto = self
            .db
            .documents
            .iter()
            .filter(|d| d.kind == DocumentKind::FotoJpg)
            .count();
        let total_pdf = self
            .db
            .documents
            .iter()
            .filter(|d| d.kind == DocumentKind::ProgresPdf)
            .count();
        let foto_minggu_ini = self
            .db
            .documents
            .iter()
            .filter(|d| d.minggu == active_week && d.kind == DocumentKind::FotoJpg)
            .count();
        let pdf_minggu_ini = self
            .db
            .documents
            .iter()
            .filter(|d| d.minggu == active_week && d.kind == DocumentKind::ProgresPdf)
            .count();

        let target_minggu_entri = 5.0;
        let kelengkapan_logbook_pct =
            (entri_minggu_ini as f32 / target_minggu_entri).clamp(0.0, 1.0);
        let pdf_ok = if pdf_minggu_ini >= 1 { 0.5 } else { 0.0 };
        let foto_ok = if foto_minggu_ini >= 1 { 0.5 } else { 0.0 };
        let kelengkapan_dokumentasi_pct = pdf_ok + foto_ok;

        let max_week = self
            .db
            .logbooks
            .iter()
            .map(|e| e.minggu)
            .chain(self.db.documents.iter().map(|d| d.minggu))
            .chain(self.db.notes.iter().map(|n| n.minggu))
            .max()
            .unwrap_or(1)
            .max(1);

        DashboardSummary {
            entri_hari_ini,
            entri_minggu_ini,
            total_entri,
            total_foto,
            total_pdf,
            foto_minggu_ini,
            pdf_minggu_ini,
            kelengkapan_logbook_pct,
            kelengkapan_dokumentasi_pct,
            total_minggu_kp: max_week.max(24),
        }
    }

    fn add_logbook(&mut self, mut entry: LogbookEntry) -> Result<u64, String> {
        entry.sync_status = LogbookSyncStatus::LocalCreated;
        if let (Some(sqlite), Some(nrp)) = (&self.sqlite, &self.student_nrp) {
            let id = sqlite
                .create(nrp, entry.clone())
                .map_err(|e| e.to_string())?;
            entry.id = id;
            self.db.logbooks = sqlite.list_by_student(nrp).map_err(|e| e.to_string())?;
        } else {
            return Err("Database SQLite belum tersedia.".to_string());
        }

        let detail = format!("Minggu {} • {}", entry.minggu, entry.tanggal);
        self.push_activity(&self.db.identitas.nama.clone(), "Tambah logbook", detail);
        self.save().map_err(|e| {
            format!("Logbook tersimpan ke SQLite tetapi gagal memperbarui cache lokal: {e}")
        })?;
        Ok(entry.id)
    }

    fn update_logbook(&mut self, entry: LogbookEntry) -> Result<(), String> {
        if let (Some(sqlite), Some(nrp)) = (&self.sqlite, &self.student_nrp) {
            sqlite
                .update(nrp, entry.clone())
                .map_err(|e| e.to_string())?;
            self.db.logbooks = sqlite.list_by_student(nrp).map_err(|e| e.to_string())?;
        } else {
            return Err("Database SQLite belum tersedia.".to_string());
        }

        self.push_activity(
            &self.db.identitas.nama.clone(),
            "Edit logbook",
            format!("ID #{}", entry.id),
        );
        self.save().map(|_| ()).map_err(|e| {
            format!("Logbook diperbarui di SQLite tetapi gagal memperbarui cache lokal: {e}")
        })
    }

    fn delete_logbook(&mut self, id: u64) -> Result<(), String> {
        if let (Some(sqlite), Some(nrp)) = (&self.sqlite, &self.student_nrp) {
            sqlite.delete(nrp, id).map_err(|e| e.to_string())?;
            self.db.logbooks = sqlite.list_by_student(nrp).map_err(|e| e.to_string())?;
        } else {
            return Err("Database SQLite belum tersedia.".to_string());
        }

        self.push_activity(
            &self.db.identitas.nama.clone(),
            "Hapus logbook",
            format!("ID #{id}"),
        );
        self.save().map(|_| ()).map_err(|e| {
            format!("Logbook dihapus dari SQLite tetapi gagal memperbarui cache lokal: {e}")
        })
    }

    fn add_document(&mut self, mut doc: DocumentRecord) -> Result<u64, String> {
        let id = self.alloc_id();
        doc.id = id;
        let detail = format!("{} ({})", doc.file_name, doc.kind.label());
        self.db.documents.push(doc);
        self.push_activity(&self.db.identitas.nama.clone(), "Unggah dokumen", detail);
        self.save()?;
        Ok(id)
    }

    fn add_note(&mut self, mut note: SupervisorNote) -> Result<u64, String> {
        let id = self.alloc_id();
        note.id = id;
        let detail = format!("Minggu {} • {}", note.minggu, note.source.label());
        self.db.notes.push(note);
        self.push_activity("Pembimbing Demo", "Catatan baru", detail);
        self.save()?;
        Ok(id)
    }

    fn save(&self) -> Result<(), String> {
        if self.storage_path.as_os_str().is_empty() {
            return Ok(());
        }
        if let Some(parent) = self.storage_path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|e| format!("Gagal membuat folder data: {e}"))?;
        }
        let json = serde_json::to_string_pretty(&self.db)
            .map_err(|e| format!("Gagal serialisasi JSON: {e}"))?;
        fs::write(&self.storage_path, json).map_err(|e| format!("Gagal menulis file JSON: {e}"))
    }

    fn search_logbooks(&self, query: &str) -> Result<Vec<LogbookEntry>, String> {
        if let (Some(sqlite), Some(nrp)) = (&self.sqlite, &self.student_nrp) {
            sqlite
                .search_by_student(nrp, query)
                .map_err(|error| error.to_string())
        } else {
            Err("Database SQLite belum tersedia.".to_string())
        }
    }
}

fn seed_dummy_db() -> AppDatabase {
    AppDatabase {
        identitas: IdentitasKp {
            nama: "Mahasiswa Demo KP".to_string(),
            nrp: "3120600001".to_string(),
            pembimbing_pens: "Dosen Pembimbing Contoh, M.Kom.".to_string(),
            pembimbing_perusahaan: String::new(),
            tempat_kp: "PT Teknologi Contoh Nusantara".to_string(),
            tanggal_mulai: "2026-12-21".to_string(),
            tanggal_selesai: "2027-02-12".to_string(),
            tahun_ajaran: "2026/2027".to_string(),
            semester: "Ganjil".to_string(),
        },
        accounts: vec![
            UserAccount {
                id: 1,
                username: "admin-demo".to_string(),
                display_name: "Administrator Demo".to_string(),
                role: Role::Admin,
                aktif: true,
            },
            UserAccount {
                id: 2,
                username: "mahasiswa-demo".to_string(),
                display_name: "Mahasiswa Demo KP".to_string(),
                role: Role::Mahasiswa,
                aktif: true,
            },
            UserAccount {
                id: 3,
                username: "tamu-demo".to_string(),
                display_name: "Pengunjung Demo".to_string(),
                role: Role::Tamu,
                aktif: true,
            },
        ],
        logbooks: vec![
            LogbookEntry {
                id: 101,
                portal_id: None,
                minggu: 1,
                tanggal: "2026-12-21".to_string(),
                jam_mulai: "08:00".to_string(),
                jam_selesai: "16:30".to_string(),
                kegiatan: "Orientasi lingkungan kerja, pengenalan alur repositori internal, dan setup workstation lokal.".to_string(),
                sesuai_matkul: true,
                matkul_terkait: "Rekayasa Perangkat Lunak".to_string(),
                pernyataan_kebenaran: true,
                status_simpan: LogbookStatus::Terverifikasi,
                file_progres: None,
                file_foto: Some("m1_orientasi.jpg".to_string()),
                sync_status: LogbookSyncStatus::LocalCreated,
                created_at: String::new(),
                updated_at: String::new(),
            },
            LogbookEntry {
                id: 102,
                portal_id: None,
                minggu: 1,
                tanggal: "2026-12-22".to_string(),
                jam_mulai: "08:15".to_string(),
                jam_selesai: "16:45".to_string(),
                kegiatan: "Studi arsitektur modul monitoring layanan dan penyusunan daftar kebutuhan fungsional.".to_string(),
                sesuai_matkul: true,
                matkul_terkait: "Jaringan Komputer".to_string(),
                pernyataan_kebenaran: true,
                status_simpan: LogbookStatus::Tersimpan,
                file_progres: None,
                file_foto: None,
                sync_status: LogbookSyncStatus::LocalCreated,
                created_at: String::new(),
                updated_at: String::new(),
            },
            LogbookEntry {
                id: 103,
                portal_id: None,
                minggu: 1,
                tanggal: "2026-12-23".to_string(),
                jam_mulai: "08:00".to_string(),
                jam_selesai: "17:00".to_string(),
                kegiatan: "Pembuatan prototipe skema JSON untuk pencatatan aktivitas harian dan pengujian validasi input.".to_string(),
                sesuai_matkul: true,
                matkul_terkait: "Basis Data".to_string(),
                pernyataan_kebenaran: true,
                status_simpan: LogbookStatus::Tersimpan,
                file_progres: Some("progres_minggu_1.pdf".to_string()),
                file_foto: Some("m1_diskusi.jpg".to_string()),
                sync_status: LogbookSyncStatus::LocalCreated,
                created_at: String::new(),
                updated_at: String::new(),
            },
            LogbookEntry {
                id: 104,
                portal_id: None,
                minggu: 1,
                tanggal: "2026-12-24".to_string(),
                jam_mulai: "09:00".to_string(),
                jam_selesai: "15:30".to_string(),
                kegiatan: "Diskusi internal bersama mentor lapangan mengenai format laporan mingguan dan standar kode.".to_string(),
                sesuai_matkul: false,
                matkul_terkait: String::new(),
                pernyataan_kebenaran: true,
                status_simpan: LogbookStatus::Draf,
                file_progres: None,
                file_foto: None,
                sync_status: LogbookSyncStatus::LocalCreated,
                created_at: String::new(),
                updated_at: String::new(),
            },
            LogbookEntry {
                id: 105,
                portal_id: None,
                minggu: 2,
                tanggal: "2026-12-28".to_string(),
                jam_mulai: "08:00".to_string(),
                jam_selesai: "16:30".to_string(),
                kegiatan: "Implementasi antarmuka ringkasan awal dan verifikasi tampilan monokrom pada resolusi desktop.".to_string(),
                sesuai_matkul: true,
                matkul_terkait: "Interaksi Manusia dan Komputer".to_string(),
                pernyataan_kebenaran: true,
                status_simpan: LogbookStatus::Tersimpan,
                file_progres: Some("progres_minggu_2.pdf".to_string()),
                file_foto: Some("m2_ui_review.jpg".to_string()),
                sync_status: LogbookSyncStatus::LocalCreated,
                created_at: String::new(),
                updated_at: String::new(),
            },
            LogbookEntry {
                id: 106,
                portal_id: None,
                minggu: 2,
                tanggal: "2026-12-30".to_string(),
                jam_mulai: "08:00".to_string(),
                jam_selesai: "12:00".to_string(),
                kegiatan: "Evaluasi mingguan bersama tim pengembang dan perbaikan catatan validasi formulir.".to_string(),
                sesuai_matkul: true,
                matkul_terkait: "Rekayasa Perangkat Lunak".to_string(),
                pernyataan_kebenaran: true,
                status_simpan: LogbookStatus::PerluRevisi,
                file_progres: None,
                file_foto: None,
                sync_status: LogbookSyncStatus::LocalCreated,
                created_at: String::new(),
                updated_at: String::new(),
            },
        ],
        documents: vec![
            DocumentRecord {
                id: 201,
                minggu: 1,
                tanggal_upload: "2026-12-23".to_string(),
                kind: DocumentKind::ProgresPdf,
                file_name: "progres_minggu_1.pdf".to_string(),
                file_path: "demo/progres_minggu_1.pdf".to_string(),
                size_bytes: 428_000,
            },
            DocumentRecord {
                id: 202,
                minggu: 1,
                tanggal_upload: "2026-12-21".to_string(),
                kind: DocumentKind::FotoJpg,
                file_name: "m1_orientasi.jpg".to_string(),
                file_path: "demo/m1_orientasi.jpg".to_string(),
                size_bytes: 284_500,
            },
            DocumentRecord {
                id: 203,
                minggu: 1,
                tanggal_upload: "2026-12-23".to_string(),
                kind: DocumentKind::FotoJpg,
                file_name: "m1_diskusi.jpg".to_string(),
                file_path: "demo/m1_diskusi.jpg".to_string(),
                size_bytes: 312_000,
            },
            DocumentRecord {
                id: 204,
                minggu: 2,
                tanggal_upload: "2026-12-28".to_string(),
                kind: DocumentKind::ProgresPdf,
                file_name: "progres_minggu_2.pdf".to_string(),
                file_path: "demo/progres_minggu_2.pdf".to_string(),
                size_bytes: 512_400,
            },
            DocumentRecord {
                id: 205,
                minggu: 2,
                tanggal_upload: "2026-12-28".to_string(),
                kind: DocumentKind::FotoJpg,
                file_name: "m2_ui_review.jpg".to_string(),
                file_path: "demo/m2_ui_review.jpg".to_string(),
                size_bytes: 245_100,
            },
        ],
        notes: vec![
            SupervisorNote {
                id: 301,
                minggu: 1,
                tanggal: "2026-12-24".to_string(),
                source: SupervisorSource::Pens,
                author: "Dosen Pembimbing Contoh".to_string(),
                isi: "Pastikan deskripsi kegiatan teknis dilengkapi capaian terukur dan kaitkan dengan mata kuliah yang relevan.".to_string(),
            },
            SupervisorNote {
                id: 302,
                minggu: 1,
                tanggal: "2026-12-24".to_string(),
                source: SupervisorSource::Perusahaan,
                author: "Mentor Lapangan Demo".to_string(),
                isi: "Adaptasi tim baik. Minggu depan fokus pada penyusunan tabel rekap dan validasi aturan input.".to_string(),
            },
            SupervisorNote {
                id: 303,
                minggu: 2,
                tanggal: "2026-12-30".to_string(),
                source: SupervisorSource::Perusahaan,
                author: "Mentor Lapangan Demo".to_string(),
                isi: "Tambahkan ringkasan hasil uji coba pada entri tanggal 30 Desember sebelum penutupan minggu 2.".to_string(),
            },
        ],
        activities: vec![
            ActivityRecord {
                id: 401,
                waktu: "2026-12-30 08:45".to_string(),
                aktor: "Mentor Lapangan Demo".to_string(),
                aksi: "Catatan pembimbing".to_string(),
                detail: "Minggu 2 • Pembimbing Perusahaan".to_string(),
            },
            ActivityRecord {
                id: 402,
                waktu: "2026-12-28 16:40".to_string(),
                aktor: "Mahasiswa Demo KP".to_string(),
                aksi: "Unggah dokumen".to_string(),
                detail: "progres_minggu_2.pdf (PDF Progres)".to_string(),
            },
            ActivityRecord {
                id: 403,
                waktu: "2026-12-23 17:05".to_string(),
                aktor: "Mahasiswa Demo KP".to_string(),
                aksi: "Simpan logbook".to_string(),
                detail: "Minggu 1 • 2026-12-23".to_string(),
            },
            ActivityRecord {
                id: 404,
                waktu: "2026-12-21 16:35".to_string(),
                aktor: "Dosen Pembimbing Contoh".to_string(),
                aksi: "Verifikasi logbook".to_string(),
                detail: "Minggu 1 • 2026-12-21".to_string(),
            },
        ],
        next_id: 500,
    }
}

impl MockRepository {
    /// Pasang identitas asli. Data contoh dibuang sekali saja (file lama dicadangkan).
    pub fn with_profile(mut self, nama: &str, nrp: &str) -> Self {
        self.db.logbooks.clear();

        if let Some(sqlite) = &self.sqlite {
            match sqlite.ensure_student(nrp, nama) {
                Ok(()) => match sqlite.list_by_student(nrp) {
                    Ok(entries) => self.db.logbooks = entries,
                    Err(error) => {
                        self.last_storage_note = format!("Database SQLite gagal dibaca: {error}");
                    }
                },
                Err(error) => {
                    self.last_storage_note = format!("Database SQLite gagal dibuka: {error}");
                }
            }
        } else {
            self.last_storage_note = "Database SQLite gagal dibuka.".to_string();
        }

        let id = &mut self.db.identitas;
        id.nama = nama.to_string();
        id.nrp = nrp.to_string();
        id.pembimbing_pens = "Fernando Ardilla, S.ST, MT., Ph.D".to_string();
        id.pembimbing_perusahaan = "Muhammad Farizqo, S.Kom (Manajer Produksi)".to_string();
        id.tempat_kp = "PT. Evolusi Teknologi Indonesia".to_string();
        id.tanggal_mulai = "2026-12-28".to_string();
        id.tanggal_selesai = "2027-06-11".to_string();
        id.tahun_ajaran = "2026/2027".to_string();
        id.semester = "Genap".to_string();
        let _ = self.save();

        self.student_nrp = Some(nrp.to_string());

        self
    }

    pub fn sync_portal_entries(
        &mut self,
        entries: &[crate::portal::PortalLogbookEntry],
    ) -> Result<(usize, usize), String> {
        let (sqlite, nrp) = match (&self.sqlite, &self.student_nrp) {
            (Some(sqlite), Some(nrp)) => (sqlite, nrp.clone()),
            _ => return Err("Database mahasiswa belum terikat.".to_string()),
        };

        let mut imported = 0usize;
        let mut conflicts = 0usize;
        for entry in entries {
            let mut local = LogbookEntry {
                id: 0,
                portal_id: entry.portal_id.clone(),
                minggu: entry
                    .minggu
                    .as_deref()
                    .and_then(|value| value.parse::<u32>().ok())
                    .unwrap_or(1),
                tanggal: crate::portal::normalize_portal_date(entry.tanggal.clone())
                    .unwrap_or_else(|| String::new()),
                jam_mulai: crate::portal::normalize_portal_time(entry.jam_mulai.clone())
                    .unwrap_or_else(|| String::new()),
                jam_selesai: crate::portal::normalize_portal_time(entry.jam_selesai.clone())
                    .unwrap_or_else(|| String::new()),
                kegiatan: entry.kegiatan.clone().unwrap_or_else(|| String::new()),
                sesuai_matkul: entry
                    .sesuai_kuliah
                    .as_deref()
                    .map(|value| {
                        let value = value.to_ascii_lowercase();
                        value.contains("ya") || value == "1"
                    })
                    .unwrap_or(false),
                matkul_terkait: entry.mata_kuliah.clone().unwrap_or_default(),
                pernyataan_kebenaran: true,
                status_simpan: LogbookStatus::Tersimpan,
                file_progres: entry.file_progres.clone(),
                file_foto: entry.file_foto.clone(),
                sync_status: LogbookSyncStatus::PortalImported,
                created_at: String::new(),
                updated_at: String::new(),
            };
            if local.tanggal.is_empty() || local.kegiatan.trim().is_empty() {
                continue;
            }
            if local.jam_mulai.is_empty() {
                local.jam_mulai = "08:00".to_string();
            }
            if local.jam_selesai.is_empty() {
                local.jam_selesai = "17:00".to_string();
            }
            match sqlite.upsert_portal_entry(&nrp, local) {
                Ok(true) => conflicts += 1,
                Ok(false) => imported += 1,
                Err(error) => return Err(error.to_string()),
            }
        }

        self.db.logbooks = sqlite
            .list_by_student(&nrp)
            .map_err(|error| error.to_string())?;
        Ok((imported, conflicts))
    }
}
