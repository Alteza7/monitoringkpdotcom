mod db;
mod http;
mod sync;

use anyhow::{Context, Result};
use db::CentralDb;
use std::env;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::thread;
use std::time::Duration;
use sync::{SyncAccount, load_sync_accounts_from_iter, run_sync_once};

const DEFAULT_BIND: &str = "127.0.0.1:8787";
const DEFAULT_DB_PATH: &str = "data/monitoring_api.sqlite3";
const DEFAULT_SYNC_INTERVAL_SECS: u64 = 900;
const DEFAULT_LOGBOOK_YEAR: &str = "2026";
const DEFAULT_LOGBOOK_SEMESTER: &str = "2";
const DEFAULT_LOGBOOK_MAX_WEEK: u32 = 24;

#[derive(Clone)]
pub struct ServerConfig {
    pub bind: String,
    pub db_path: PathBuf,
    pub sync_interval_secs: u64,
    pub logbook_year: String,
    pub logbook_semester: String,
    pub max_week: u32,
    pub sync_token: Option<String>,
    pub accounts: Vec<SyncAccount>,
    pub config_warnings: Vec<String>,
}

#[derive(Clone)]
pub struct AppState {
    pub db: CentralDb,
    pub config: Arc<ServerConfig>,
    pub syncing: Arc<AtomicBool>,
}

fn parse_env_file_arg(args: &[String]) -> Option<PathBuf> {
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--env-file" {
            return args.get(i + 1).map(PathBuf::from);
        }
        if let Some(value) = args[i].strip_prefix("--env-file=") {
            return Some(PathBuf::from(value));
        }
        i += 1;
    }
    env::var("BACKEND_ENV_FILE")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

fn auto_detect_env_file() -> Option<PathBuf> {
    ["mis.backend.env", "backend.env", ".env"]
        .into_iter()
        .map(PathBuf::from)
        .find(|p| p.is_file())
}

fn load_config() -> ServerConfig {
    let args: Vec<String> = env::args().collect();
    if let Some(env_path) = parse_env_file_arg(&args) {
        if let Err(err) = dotenvy::from_path(&env_path) {
            eprintln!(
                "[WARN] Gagal memuat file env {}: {}",
                env_path.display(),
                err
            );
        } else {
            println!("[ENV] Memuat konfigurasi dari {}", env_path.display());
        }
    } else if let Some(env_path) = auto_detect_env_file() {
        if let Err(err) = dotenvy::from_path(&env_path) {
            eprintln!(
                "[WARN] Gagal memuat file env {}: {}",
                env_path.display(),
                err
            );
        } else {
            println!("[ENV] Memuat konfigurasi dari {}", env_path.display());
        }
    } else {
        dotenvy::dotenv().ok();
    }

    let bind = env::var("MONITORING_API_BIND")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_BIND.to_string());
    let db_path = env::var("MONITORING_API_DB")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_DB_PATH));
    let sync_interval_secs = env::var("MONITORING_SYNC_INTERVAL_SECS")
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_SYNC_INTERVAL_SECS);
    let logbook_year = env::var("PENS_LOGBOOK_YEAR")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_LOGBOOK_YEAR.to_string());
    let logbook_semester = env::var("PENS_LOGBOOK_SEMESTER")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_LOGBOOK_SEMESTER.to_string());
    let max_week = env::var("PENS_LOGBOOK_MAX_WEEK")
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
        .unwrap_or(DEFAULT_LOGBOOK_MAX_WEEK)
        .clamp(1, 24);
    let sync_token = env::var("MONITORING_SYNC_TOKEN")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let (accounts, config_warnings) = load_sync_accounts_from_iter(env::vars());

    ServerConfig {
        bind,
        db_path,
        sync_interval_secs,
        logbook_year,
        logbook_semester,
        max_week,
        sync_token,
        accounts,
        config_warnings,
    }
}

fn run() -> Result<()> {
    let config = Arc::new(load_config());
    let db = CentralDb::open(&config.db_path)?;
    db.ensure_meta_defaults(&config.logbook_year, &config.logbook_semester)?;

    let listener = TcpListener::bind(&config.bind)
        .with_context(|| format!("Gagal bind server Monitoring API ke {}", config.bind))?;

    println!("[API] Monitoring API berjalan di http://{}", config.bind);
    println!("[API] Database terpusat: {}", config.db_path.display());
    println!(
        "[API] Akun sinkronisasi terdeteksi: {} (periode {}/sem {}, maks minggu {})",
        config.accounts.len(),
        config.logbook_year,
        config.logbook_semester,
        config.max_week
    );
    for w in &config.config_warnings {
        eprintln!("[WARN] {w}");
    }

    let state = AppState {
        db,
        config: Arc::clone(&config),
        syncing: Arc::new(AtomicBool::new(false)),
    };

    let sync_state = state.clone();
    thread::spawn(move || {
        loop {
            let _ = run_sync_once(&sync_state, false);
            if sync_state.config.sync_interval_secs == 0 {
                break;
            }
            thread::sleep(Duration::from_secs(sync_state.config.sync_interval_secs));
        }
    });

    for incoming in listener.incoming() {
        match incoming {
            Ok(stream) => {
                let st = state.clone();
                thread::spawn(move || http::handle_client(&st, stream));
            }
            Err(err) => {
                eprintln!("[API] Gagal menerima koneksi: {err}");
            }
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("ERROR: {err:#}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::PreparedLogbookRow;
    use crate::http::{handle_client, handle_request, parse_http_request};
    use crate::sync::{
        EARLY_STOP_EMPTY_WEEKS, FULL_SYNC_EVERY_SECS, compute_sync_start_week, prepare_portal_row,
        should_early_stop, should_full_sync,
    };
    use monitoringkpdotcom::core::monitoring_types::{
        HealthResponse, MonitoringOverviewResponse, MonitoringStudentLogbooksResponse,
    };
    use monitoringkpdotcom::portal::PortalLogbookEntry;
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_state() -> (AppState, PathBuf) {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("monitoring_api_test_{nanos}.sqlite3"));
        let db = CentralDb::open(&path).unwrap();
        db.ensure_meta_defaults("2026", "2").unwrap();
        let config = Arc::new(ServerConfig {
            bind: "127.0.0.1:0".to_string(),
            db_path: path.clone(),
            sync_interval_secs: 0,
            logbook_year: "2026".to_string(),
            logbook_semester: "2".to_string(),
            max_week: 24,
            sync_token: Some("secret-token".to_string()),
            accounts: Vec::new(),
            config_warnings: Vec::new(),
        });
        let state = AppState {
            db,
            config,
            syncing: Arc::new(AtomicBool::new(false)),
        };
        (state, path)
    }

    fn sample_row(
        portal_id: &str,
        minggu: u32,
        tanggal: &str,
        kegiatan: &str,
    ) -> PreparedLogbookRow {
        PreparedLogbookRow {
            portal_id: Some(portal_id.to_string()),
            dedup_key: format!("portal:{portal_id}"),
            minggu,
            tanggal: tanggal.to_string(),
            jam_mulai: "08:00".to_string(),
            jam_selesai: "17:00".to_string(),
            kegiatan: kegiatan.to_string(),
            mata_kuliah: "Basis Data".to_string(),
            sesuai_kuliah: true,
            has_file_progres: true,
            has_file_foto: false,
            file_progres_url: Some(
                "https://online.mis.pens.ac.id/lihat_file_progres.php?nokplogbook=1".to_string(),
            ),
            file_foto_url: None,
            tahun_akademik: "2026".to_string(),
            semester: "2".to_string(),
        }
    }

    #[test]
    fn loads_numbered_accounts_sorted_and_warns_on_incomplete() {
        let vars = vec![
            (
                "PENS_ACCOUNT_10_EMAIL".to_string(),
                "ten@pens.ac.id".to_string(),
            ),
            ("PENS_ACCOUNT_10_PASSWORD".to_string(), "pw10".to_string()),
            (
                "PENS_ACCOUNT_2_EMAIL".to_string(),
                "two@pens.ac.id".to_string(),
            ),
            ("PENS_ACCOUNT_2_PASSWORD".to_string(), "pw2".to_string()),
            (
                "PENS_ACCOUNT_1_EMAIL".to_string(),
                "one@pens.ac.id".to_string(),
            ),
            ("PENS_ACCOUNT_1_PASSWORD".to_string(), "pw1".to_string()),
            (
                "PENS_ACCOUNT_3_EMAIL".to_string(),
                "only-email@pens.ac.id".to_string(),
            ),
        ];
        let (accounts, warnings) = load_sync_accounts_from_iter(vars);
        assert_eq!(
            accounts.iter().map(|a| a.index).collect::<Vec<_>>(),
            vec![1, 2, 10]
        );
        assert_eq!(warnings.len(), 1);
        assert!(!warnings[0].contains("only-email"));
        assert!(!warnings[0].contains("pw"));
    }

    #[test]
    fn overview_orders_students_by_nrp_ascending_and_supports_etag() {
        let (state, path) = temp_state();
        state
            .db
            .upsert_student_sync_success(
                "3224600043",
                "Mahasiswa Dua",
                "2026",
                "2",
                "synced",
                None,
                &[1],
                &[sample_row("p2", 1, "2026-12-29", "Kegiatan B")],
            )
            .unwrap();
        state
            .db
            .upsert_student_sync_success(
                "3224600033",
                "Mahasiswa Satu",
                "2026",
                "2",
                "synced",
                None,
                &[1],
                &[sample_row("p1", 1, "2026-12-30", "Kegiatan A")],
            )
            .unwrap();

        let req = parse_http_request(
            b"GET /api/v1/monitoring/overview HTTP/1.1\r\nHost: localhost\r\n\r\n",
        )
        .unwrap();
        let resp = handle_request(&state, &req);
        assert_eq!(resp.status, 200);
        let overview: MonitoringOverviewResponse = serde_json::from_slice(&resp.body).unwrap();
        assert_eq!(
            overview
                .students
                .iter()
                .map(|s| s.nrp.as_str())
                .collect::<Vec<_>>(),
            vec!["3224600033", "3224600043"]
        );
        assert_eq!(overview.recent_logbooks[0].nrp, "3224600033");

        let etag = resp.etag.unwrap();
        let raw_304 = format!(
            "GET /api/v1/monitoring/overview HTTP/1.1\r\nHost: localhost\r\nIf-None-Match: {etag}\r\n\r\n"
        );
        let resp_304 = handle_request(&state, &parse_http_request(raw_304.as_bytes()).unwrap());
        assert_eq!(resp_304.status, 304);
        assert!(resp_304.body.is_empty());

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn student_logbooks_filters_and_preserves_unsynced_weeks() {
        let (state, path) = temp_state();
        state
            .db
            .upsert_student_sync_success(
                "3224600033",
                "Mahasiswa Satu",
                "2026",
                "2",
                "synced",
                None,
                &[1, 2],
                &[
                    sample_row("w1a", 1, "2026-12-28", "Setup Rust"),
                    sample_row("w2a", 2, "2026-12-30", "Implementasi API"),
                ],
            )
            .unwrap();

        state
            .db
            .upsert_student_sync_success(
                "3224600033",
                "Mahasiswa Satu",
                "2026",
                "2",
                "synced",
                None,
                &[1],
                &[sample_row("w1b", 1, "2026-12-28", "Setup Rust Revisi")],
            )
            .unwrap();

        let req = parse_http_request(
            b"GET /api/v1/monitoring/students/3224600033/logbooks?sort=desc HTTP/1.1\r\n\r\n",
        )
        .unwrap();
        let resp = handle_request(&state, &req);
        assert_eq!(resp.status, 200);
        let data: MonitoringStudentLogbooksResponse = serde_json::from_slice(&resp.body).unwrap();
        assert_eq!(data.pagination.total, 2);
        assert_eq!(data.items[0].kegiatan, "Implementasi API");
        assert_eq!(data.items[1].kegiatan, "Setup Rust Revisi");

        let req_bad = parse_http_request(
            b"GET /api/v1/monitoring/students/bad!nrp/logbooks HTTP/1.1\r\n\r\n",
        )
        .unwrap();
        assert_eq!(handle_request(&state, &req_bad).status, 400);

        let req_404 = parse_http_request(
            b"GET /api/v1/monitoring/students/9999999999/logbooks HTTP/1.1\r\n\r\n",
        )
        .unwrap();
        assert_eq!(handle_request(&state, &req_404).status, 404);

        let req_invalid_attachment = parse_http_request(
            b"GET /api/v1/monitoring/students/3224600033/logbooks/1/attachments?kind=unknown HTTP/1.1\r\n\r\n",
        )
        .unwrap();
        assert_eq!(handle_request(&state, &req_invalid_attachment).status, 400);

        let req_post =
            parse_http_request(b"POST /api/v1/monitoring/overview HTTP/1.1\r\n\r\n").unwrap();
        assert_eq!(handle_request(&state, &req_post).status, 405);

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn http_loopback_roundtrip_serves_json() {
        let (state, path) = temp_state();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let st = state.clone();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            handle_client(&st, stream);
        });

        let mut client = TcpStream::connect(addr).unwrap();
        client
            .write_all(b"GET /api/v1/health HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
            .unwrap();
        let mut response = String::new();
        client.read_to_string(&mut response).unwrap();
        server.join().unwrap();

        assert!(response.starts_with("HTTP/1.1 200 OK\r\n"));
        let (_, body) = response.split_once("\r\n\r\n").unwrap();
        let health: HealthResponse = serde_json::from_str(body).unwrap();
        assert_eq!(health.status, "ok");

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn prepare_portal_row_keeps_file_urls_for_viewer() {
        let entry = PortalLogbookEntry {
            portal_id: Some("12345".to_string()),
            tanggal: Some("28-DEC-26".to_string()),
            jam_mulai: Some("8:00".to_string()),
            jam_selesai: Some("17:00".to_string()),
            kegiatan: Some("Uji coba".to_string()),
            mata_kuliah: Some("Basis Data".to_string()),
            file_progres: Some(
                "https://online.mis.pens.ac.id/lihat_file_progres.php?nokplogbook=12345"
                    .to_string(),
            ),
            file_foto: Some(
                "https://online.mis.pens.ac.id/lihat_file_foto.php?nokplogbook=12345".to_string(),
            ),
            ..Default::default()
        };
        let row = prepare_portal_row(entry, 1, "2026", "2").unwrap();
        assert_eq!(row.tanggal, "2026-12-28");
        assert_eq!(row.jam_mulai, "08:00");
        assert!(row.has_file_progres);
        assert!(row.has_file_foto);
        assert_eq!(
            row.file_progres_url.as_deref(),
            Some("https://online.mis.pens.ac.id/lihat_file_progres.php?nokplogbook=12345")
        );
        assert_eq!(
            row.file_foto_url.as_deref(),
            Some("https://online.mis.pens.ac.id/lihat_file_foto.php?nokplogbook=12345")
        );
        assert_eq!(row.dedup_key, "portal:12345");
    }

    #[test]
    fn legacy_logbook_schema_schedules_full_attachment_sync() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("monitoring_api_legacy_test_{nanos}.sqlite3"));
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE monitoring_students (
                 nrp TEXT PRIMARY KEY, nama TEXT NOT NULL, tahun_akademik TEXT, semester TEXT,
                 last_synced_at TEXT, last_full_sync_at TEXT, sync_state TEXT NOT NULL,
                 sync_error TEXT, updated_at TEXT NOT NULL
             );
             INSERT INTO monitoring_students
                 (nrp, nama, tahun_akademik, semester, last_full_sync_at, sync_state, updated_at)
             VALUES ('3224600033', 'Mahasiswa Satu', '2026', '2',
                     '2026-12-30T00:00:00Z', 'synced', '2026-12-30T00:00:00Z');
             CREATE TABLE monitoring_logbooks (
                 id INTEGER PRIMARY KEY, nrp TEXT NOT NULL, portal_id TEXT, dedup_key TEXT NOT NULL,
                 minggu INTEGER NOT NULL, tanggal TEXT NOT NULL, jam_mulai TEXT NOT NULL,
                 jam_selesai TEXT NOT NULL, kegiatan TEXT NOT NULL, mata_kuliah TEXT NOT NULL DEFAULT '',
                 sesuai_kuliah INTEGER NOT NULL DEFAULT 0, has_file_progres INTEGER NOT NULL DEFAULT 0,
                 has_file_foto INTEGER NOT NULL DEFAULT 0, tahun_akademik TEXT NOT NULL,
                 semester TEXT NOT NULL, updated_at TEXT NOT NULL
             );
             INSERT INTO monitoring_logbooks
                 (id, nrp, dedup_key, minggu, tanggal, jam_mulai, jam_selesai, kegiatan, tahun_akademik, semester, updated_at)
             VALUES (1, '3224600033', 'portal:old', 1, '2026-12-28', '08:00', '17:00',
                     'Kegiatan lama', '2026', '2', '2026-12-30T00:00:00Z');",
        )
        .unwrap();
        drop(conn);

        let db = CentralDb::open(&path).unwrap();
        let (_, full_sync_at) = db.student_sync_cursor("3224600033", "2026", "2").unwrap();
        assert!(full_sync_at.is_none());

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn incremental_sync_cursor_and_early_stop_rules() {
        let now = 1_800_000_000_i64;
        assert!(should_full_sync(0, None, now, false));
        assert!(should_full_sync(15, None, now, false));
        assert!(should_full_sync(15, Some("bukan-tanggal"), now, false));
        assert!(should_full_sync(
            15,
            Some("2026-12-30T00:00:00Z"),
            now,
            true
        ));
        let fresh = chrono::DateTime::from_timestamp(now - 60, 0)
            .unwrap()
            .format("%Y-%m-%dT%H:%M:%SZ")
            .to_string();
        assert!(!should_full_sync(15, Some(&fresh), now, false));
        let stale = chrono::DateTime::from_timestamp(now - FULL_SYNC_EVERY_SECS - 1, 0)
            .unwrap()
            .format("%Y-%m-%dT%H:%M:%SZ")
            .to_string();
        assert!(should_full_sync(15, Some(&stale), now, false));

        assert_eq!(compute_sync_start_week(0, true), 1);
        assert_eq!(compute_sync_start_week(15, true), 1);
        assert_eq!(compute_sync_start_week(15, false), 14);
        assert_eq!(compute_sync_start_week(1, false), 1);

        assert!(!should_early_stop(2, 1, 1, EARLY_STOP_EMPTY_WEEKS));
        assert!(should_early_stop(2, 0, 2, EARLY_STOP_EMPTY_WEEKS));
        assert!(!should_early_stop(16, 15, 1, EARLY_STOP_EMPTY_WEEKS));
        assert!(should_early_stop(17, 15, 2, EARLY_STOP_EMPTY_WEEKS));
    }

    #[test]
    fn upsert_student_week_persists_incrementally_and_updates_cursor() {
        let (state, path) = temp_state();
        state
            .db
            .ensure_student_header("3224600033", "Mahasiswa Satu", "2026", "2", 1)
            .unwrap();
        assert_eq!(
            state
                .db
                .student_sync_cursor("3224600033", "2026", "2")
                .unwrap()
                .0,
            0
        );

        state
            .db
            .upsert_student_week(
                "3224600033",
                "2026",
                "2",
                1,
                &[sample_row("w1a", 1, "2026-12-28", "Minggu 1")],
            )
            .unwrap();
        assert_eq!(
            state
                .db
                .logbook_attachment("3224600033", 1, "buku-kp")
                .unwrap(),
            Some((
                "https://online.mis.pens.ac.id/lihat_file_progres.php?nokplogbook=1".to_string(),
                1
            ))
        );
        state
            .db
            .upsert_student_week(
                "3224600033",
                "2026",
                "2",
                15,
                &[sample_row("w15a", 15, "2027-04-05", "Minggu 15")],
            )
            .unwrap();
        state
            .db
            .finalize_student_sync(
                "3224600033",
                "Mahasiswa Satu",
                "2026",
                "2",
                "synced",
                None,
                true,
            )
            .unwrap();

        let (max_week, full_ts) = state
            .db
            .student_sync_cursor("3224600033", "2026", "2")
            .unwrap();
        assert_eq!(max_week, 15);
        assert!(full_ts.is_some());

        state
            .db
            .upsert_student_week(
                "3224600033",
                "2026",
                "2",
                15,
                &[sample_row("w15b", 15, "2027-04-05", "Minggu 15 Revisi")],
            )
            .unwrap();
        let data = state
            .db
            .get_student_logbooks("3224600033", None, None, 1, 50, false, "2026", "2")
            .unwrap()
            .unwrap();
        assert_eq!(data.pagination.total, 2);
        assert_eq!(data.items[0].kegiatan, "Minggu 15 Revisi");
        assert_eq!(data.items[1].kegiatan, "Minggu 1");

        let _ = std::fs::remove_file(path);
    }
}
