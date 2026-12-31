use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    Admin,
    Mahasiswa,
    Pembimbing,
    Tamu,
}

impl Role {
    pub fn label(self) -> &'static str {
        match self {
            Role::Admin => "Admin",
            Role::Mahasiswa => "Mahasiswa",
            Role::Pembimbing => "Pembimbing",
            Role::Tamu => "Tamu (Read-Only)",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Role::Admin => "[A]",
            Role::Mahasiswa => "[M]",
            Role::Pembimbing => "[P]",
            Role::Tamu => "[T]",
        }
    }

    pub fn is_read_only(self) -> bool {
        matches!(self, Role::Tamu)
    }

    pub fn can_access_admin(self) -> bool {
        matches!(self, Role::Admin)
    }

    pub fn can_monitor(self) -> bool {
        matches!(self, Role::Admin | Role::Pembimbing)
    }

    pub fn can_edit_logbook(self) -> bool {
        matches!(self, Role::Admin | Role::Mahasiswa)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserAccount {
    pub id: u64,
    pub username: String,
    pub display_name: String,
    pub role: Role,
    pub aktif: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub user_id: Option<u64>,
    pub username: String,
    pub display_name: String,
    pub role: Role,
    pub started_at: String,
    pub timeout_minutes: u32,
    pub active: bool,
}

impl Session {
    pub fn guest() -> Self {
        Self {
            user_id: None,
            username: "tamu-demo".to_string(),
            display_name: "Pengunjung Demo".to_string(),
            role: Role::Tamu,
            started_at: "2026-12-30 09:00".to_string(),
            timeout_minutes: 30,
            active: true,
        }
    }

    pub fn is_read_only(&self) -> bool {
        self.role.is_read_only() || !self.active
    }

    pub fn can_access_admin(&self) -> bool {
        self.active && self.role.can_access_admin()
    }

    pub fn can_monitor(&self) -> bool {
        self.active && self.role.can_monitor()
    }

    pub fn can_edit_logbook(&self) -> bool {
        self.active && self.role.can_edit_logbook()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IdentitasKp {
    pub nama: String,
    pub nrp: String,
    pub pembimbing_pens: String,
    #[serde(default)]
    pub pembimbing_perusahaan: String,
    pub tempat_kp: String,
    pub tanggal_mulai: String,
    pub tanggal_selesai: String,
    pub tahun_ajaran: String,
    pub semester: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LogbookStatus {
    Draf,
    Tersimpan,
    PerluRevisi,
    Terverifikasi,
}

impl LogbookStatus {
    pub fn icon(self) -> &'static str {
        match self {
            LogbookStatus::Draf => "○",
            LogbookStatus::Tersimpan => "✓",
            LogbookStatus::PerluRevisi => "!",
            LogbookStatus::Terverifikasi => "◆",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            LogbookStatus::Draf => "Draf",
            LogbookStatus::Tersimpan => "Tersimpan",
            LogbookStatus::PerluRevisi => "Revisi",
            LogbookStatus::Terverifikasi => "Terverifikasi",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LogbookSyncStatus {
    #[default]
    LocalCreated,
    PortalImported,
    Synced,
    Conflict,
    PendingReview,
}

impl LogbookSyncStatus {
    pub fn as_db_str(self) -> &'static str {
        match self {
            Self::LocalCreated => "LocalCreated",
            Self::PortalImported => "PortalImported",
            Self::Synced => "Synced",
            Self::Conflict => "Conflict",
            Self::PendingReview => "PendingReview",
        }
    }

    pub fn from_db_str(value: &str) -> Self {
        match value {
            "PortalImported" => Self::PortalImported,
            "Synced" => Self::Synced,
            "Conflict" => Self::Conflict,
            "PendingReview" => Self::PendingReview,
            _ => Self::LocalCreated,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogbookEntry {
    pub id: u64,
    #[serde(default)]
    pub portal_id: Option<String>,
    pub minggu: u32,
    pub tanggal: String,
    pub jam_mulai: String,
    pub jam_selesai: String,
    pub kegiatan: String,
    pub sesuai_matkul: bool,
    pub matkul_terkait: String,
    pub pernyataan_kebenaran: bool,
    pub status_simpan: LogbookStatus,
    pub file_progres: Option<String>,
    pub file_foto: Option<String>,
    #[serde(default)]
    pub sync_status: LogbookSyncStatus,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DocumentKind {
    ProgresPdf,
    FotoJpg,
}

impl DocumentKind {
    pub fn label(self) -> &'static str {
        match self {
            DocumentKind::ProgresPdf => "PDF Progres",
            DocumentKind::FotoJpg => "Foto Kegiatan",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            DocumentKind::ProgresPdf => "[PDF]",
            DocumentKind::FotoJpg => "[IMG]",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SupervisorSource {
    Pens,
    Perusahaan,
}

impl SupervisorSource {
    pub fn label(self) -> &'static str {
        match self {
            SupervisorSource::Pens => "Pembimbing PENS",
            SupervisorSource::Perusahaan => "Pembimbing Perusahaan",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SupervisorNote {
    pub id: u64,
    pub minggu: u32,
    pub tanggal: String,
    pub source: SupervisorSource,
    pub author: String,
    pub isi: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivityRecord {
    pub id: u64,
    pub waktu: String,
    pub aktor: String,
    pub aksi: String,
    pub detail: String,
}

#[derive(Debug, Clone)]
pub struct DashboardSummary {
    pub entri_hari_ini: usize,
    pub entri_minggu_ini: usize,
    pub total_entri: usize,
    pub total_foto: usize,
    pub total_pdf: usize,
    pub foto_minggu_ini: usize,
    pub pdf_minggu_ini: usize,
    pub kelengkapan_logbook_pct: f32,
    pub kelengkapan_dokumentasi_pct: f32,
    pub total_minggu_kp: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppDatabase {
    pub identitas: IdentitasKp,
    pub accounts: Vec<UserAccount>,
    pub logbooks: Vec<LogbookEntry>,
    pub documents: Vec<DocumentRecord>,
    pub notes: Vec<SupervisorNote>,
    pub activities: Vec<ActivityRecord>,
    pub next_id: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocumentRecord {
    pub id: u64,
    pub minggu: u32,
    pub tanggal_upload: String,
    pub kind: DocumentKind,
    pub file_name: String,
    pub file_path: String,
    pub size_bytes: u64,
}
