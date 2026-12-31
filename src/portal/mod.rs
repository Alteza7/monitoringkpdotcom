pub mod files;
pub mod http;
pub mod logbook;
pub mod parser;
pub mod types;

pub use files::{fetch_portal_cetak_sheet, fetch_portal_foto, fetch_portal_progres};
pub use http::authenticate_pens;
pub use logbook::{
    delete_logbook_entry, fetch_logbook_entries, fetch_logbook_entries_for_term,
    fetch_logbook_page, fetch_student_identity, submit_logbook_entry, upload_logbook_file,
    validate_portal_upload,
};
pub use parser::{
    deduplicate_portal_entries, normalize_portal_date, normalize_portal_entry,
    normalize_portal_time, normalize_whitespace,
};
pub use types::{
    EXPECTED_APP_HOST, EXPECTED_LOGIN_HOST, LOGBOOK_ACADEMIC_CONTEXT, PortalCetakSheet,
    PortalCourseOption, PortalDeleteParams, PortalError, PortalFormContext, PortalFoto,
    PortalLogbookEntry, PortalLogbookPage, PortalLogbookSubmission, PortalProgresFile,
    PortalUploadKind, StudentIdentity, SyncStatus, PortalCatatan
};
