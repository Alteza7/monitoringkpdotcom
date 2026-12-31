use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MonitoringStudentSummary {
    pub nrp: String,
    pub nama: String,
    pub tahun_akademik: Option<String>,
    pub semester: Option<String>,
    pub logbook_count: usize,
    pub latest_entry_date: Option<String>,
    pub last_synced_at: Option<String>,
    pub sync_state: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MonitoringLogbookEntry {
    pub id: i64,
    pub nrp: String,
    pub minggu: u32,
    pub tanggal: String,
    pub jam_mulai: String,
    pub jam_selesai: String,
    pub kegiatan: String,
    pub mata_kuliah: String,
    pub sesuai_kuliah: bool,
    pub has_file_progres: bool,
    pub has_file_foto: bool,
    pub updated_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonitoringAttachmentKind {
    BukuKp,
    Foto,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MonitoringRecentEntry {
    pub id: i64,
    pub nrp: String,
    pub nama: String,
    pub minggu: u32,
    pub tanggal: String,
    pub kegiatan_preview: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MonitoringAnnouncement {
    pub id: i64,
    pub isi: String,
    pub created_at: String,
    pub pinned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MonitoringSyncMeta {
    pub generated_at: String,
    pub last_synced_at: Option<String>,
    pub academic_year: String,
    pub semester: String,
    pub partial: bool,
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MonitoringOverviewResponse {
    pub students: Vec<MonitoringStudentSummary>,
    pub recent_logbooks: Vec<MonitoringRecentEntry>,
    pub announcements: Vec<MonitoringAnnouncement>,
    pub meta: MonitoringSyncMeta,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MonitoringPagination {
    pub page: usize,
    pub limit: usize,
    pub total: usize,
    pub has_more: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MonitoringStudentLogbooksResponse {
    pub student: MonitoringStudentSummary,
    pub items: Vec<MonitoringLogbookEntry>,
    pub pagination: MonitoringPagination,
    pub meta: MonitoringSyncMeta,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MonitoringAnnouncementsResponse {
    pub items: Vec<MonitoringAnnouncement>,
    pub meta: MonitoringSyncMeta,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ApiErrorBody {
    pub code: String,
    pub message: String,
    pub retryable: bool,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ApiErrorResponse {
    pub error: ApiErrorBody,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HealthResponse {
    pub status: String,
    pub students: usize,
    pub last_synced_at: Option<String>,
}
