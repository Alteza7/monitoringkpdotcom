use reqwest::StatusCode;

pub(crate) const LOGIN_URL: &str = "https://login.pens.ac.id/cas/login?service=https%3A%2F%2Fonline.mis.pens.ac.id%2Findex.php%3FLogin%3D1%26halAwal%3D1";
pub(crate) const DASHBOARD_URL: &str = "https://online.mis.pens.ac.id/index.php?Login=1&halAwal=1";
pub(crate) const LOGBOOK_URL: &str = "https://online.mis.pens.ac.id/mEntry_Logbook_KP1.php";
pub(crate) const LOGBOOK_WEEK_URL: &str = "https://online.mis.pens.ac.id/entry_logbook_kp1.php";
pub(crate) const LOGBOOK_PORTAL_YEAR: &str = "2026";
pub(crate) const LOGBOOK_PORTAL_SEMESTER: &str = "2";
pub const LOGBOOK_ACADEMIC_CONTEXT: &str = "Tahun Akademik 2026/2027 • Semester 6 (Genap)";

pub const EXPECTED_APP_HOST: &str = "online.mis.pens.ac.id";
pub const EXPECTED_LOGIN_HOST: &str = "login.pens.ac.id";

#[derive(Debug, Clone)]
pub enum PortalError {
    SessionExpired,
    HttpStatus(StatusCode),
    LoginRedirect,
    NotFound,
    HtmlChanged(String),
    LogbookTableNotFound,
    Network(String),
    Parsing(String),
}

impl std::fmt::Display for PortalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SessionExpired => write!(f, "Sesi portal telah kedaluwarsa"),
            Self::HttpStatus(s) => write!(f, "Portal mengembalikan HTTP {}", s.as_u16()),
            Self::LoginRedirect => write!(f, "Sesi dialihkan kembali ke halaman login CAS"),
            Self::NotFound => write!(f, "Halaman portal tidak ditemukan (HTTP 404)"),
            Self::HtmlChanged(detail) => write!(f, "Struktur HTML portal berubah: {}", detail),
            Self::LogbookTableNotFound => {
                write!(f, "Tabel riwayat logbook tidak ditemukan pada halaman portal")
            }
            Self::Network(detail) => write!(f, "Gagal terhubung ke portal: {}", detail),
            Self::Parsing(detail) => write!(f, "Gagal membaca data portal: {}", detail),
        }
    }
}

impl std::error::Error for PortalError {}

#[derive(Debug, Clone, Default)]
pub struct StudentIdentity {
    pub nrp: Option<String>,
    pub nama: Option<String>,
    pub program_studi: Option<String>,
    pub jurusan: Option<String>,
    pub email: Option<String>,
    pub tahun_akademik: Option<String>,
    pub semester: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PortalDeleteParams {
    pub nrp: String,
    pub tahun: String,
    pub semester: String,
    pub minggu: String,
    pub nokplogbook: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PortalCetakSheet {
    pub file_name: String,
    pub html: String,
    pub logo_png: Option<Vec<u8>>,
    pub nama: String,
    pub nrp: String,
    pub pembimbing: String,
    pub tempat_kp: String,
    pub periode_kp: String,
    pub tanggal: String,
    pub jam_mulai: String,
    pub jam_selesai: String,
    pub kegiatan: String,
    pub sesuai_kuliah: String,
    pub mata_kuliah: String,
    pub tempat_tanggal_ttd: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PortalLogbookEntry {
    pub portal_id: Option<String>,
    pub nrp: Option<String>,
    pub tanggal: Option<String>,
    pub jam_mulai: Option<String>,
    pub jam_selesai: Option<String>,
    pub kegiatan: Option<String>,
    pub sesuai_kuliah: Option<String>,
    pub mata_kuliah: Option<String>,
    pub file_progres: Option<String>,
    pub file_foto: Option<String>,
    pub cetak_url: Option<String>,
    pub minggu: Option<String>,
    pub tahun_akademik: Option<String>,
    pub semester: Option<String>,
    pub status: Option<String>,
    pub can_delete: bool,
    pub delete_params: Option<PortalDeleteParams>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LogbookTerm {
    pub tahun: String,
    pub semester: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PortalCourseOption {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PortalFormContext {
    pub kp_daftar: String,
    pub mahasiswa: String,
    pub courses: Vec<PortalCourseOption>,
    pub catatan: Vec<PortalCatatan>,
}

#[derive(Debug, Clone, Default)]
pub struct PortalLogbookPage {
    pub entries: Vec<PortalLogbookEntry>,
    pub form_context: PortalFormContext,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortalLogbookSubmission {
    pub minggu: u32,
    pub tanggal: String,
    pub jam_mulai: String,
    pub jam_selesai: String,
    pub kegiatan: String,
    pub sesuai_kuliah: bool,
    pub matakuliah_id: String,
    pub setuju: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortalUploadKind {
    ProgresPdf,
    FotoJpg,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PortalCatatan {
    pub judul: String,
    pub baris: Vec<Vec<String>>,
}

impl PortalUploadKind {
    pub fn field_name(self) -> &'static str {
        match self {
            Self::ProgresPdf => "fileupload",
            Self::FotoJpg => "fileupload2",
        }
    }

    pub fn flag_name(self) -> &'static str {
        match self {
            Self::ProgresPdf => "kirimfile1",
            Self::FotoJpg => "kirimfile2",
        }
    }

    pub fn mime_type(self) -> &'static str {
        match self {
            Self::ProgresPdf => "application/pdf",
            Self::FotoJpg => "image/jpeg",
        }
    }

    pub fn max_bytes(self) -> usize {
        match self {
            Self::ProgresPdf => 1_048_576,
            Self::FotoJpg => 512_000,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortalFoto {
    pub mime_type: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PortalProgresFile {
    Empty,
    File {
        file_name: String,
        content_type: Option<String>,
        bytes: Vec<u8>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncStatus {
    PortalImported,
    LocalCreated,
    Synced,
    Conflict,
    PendingReview,
}
