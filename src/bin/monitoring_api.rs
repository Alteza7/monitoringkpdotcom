#[path = "../monitoring_types.rs"]
mod monitoring_types;
#[path = "../portal.rs"]
mod portal;

use anyhow::{Context, Result};
use chrono::Utc;
use monitoring_types::{
    ApiErrorBody, ApiErrorResponse, HealthResponse, MonitoringAnnouncement,
    MonitoringAnnouncementsResponse, MonitoringLogbookEntry, MonitoringOverviewResponse,
    MonitoringPagination, MonitoringRecentEntry, MonitoringStudentLogbooksResponse,
    MonitoringStudentSummary, MonitoringSyncMeta,
};
use portal::{PortalError, PortalLogbookEntry};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::{BTreeMap, HashSet};
use std::env;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

const DEFAULT_BIND: &str = "127.0.0.1:8787";
const DEFAULT_DB_PATH: &str = "data/monitoring_api.sqlite3";
const DEFAULT_SYNC_INTERVAL_SECS: u64 = 900;
const DEFAULT_LOGBOOK_YEAR: &str = "2026";
const DEFAULT_LOGBOOK_SEMESTER: &str = "2";
const DEFAULT_LOGBOOK_MAX_WEEK: u32 = 24;
const WEEK_BATCH_SIZE: usize = 4;
const EARLY_STOP_EMPTY_WEEKS: u32 = 2;
const FULL_SYNC_EVERY_SECS: i64 = 6 * 3600;
const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 64 * 1024;

#[derive(Clone)]
struct SyncAccount {
    index: usize,
    email: String,
    password: String,
}

#[derive(Clone)]
struct ServerConfig {
    bind: String,
    db_path: PathBuf,
    sync_interval_secs: u64,
    logbook_year: String,
    logbook_semester: String,
    max_week: u32,
    sync_token: Option<String>,
    accounts: Vec<SyncAccount>,
    config_warnings: Vec<String>,
}

#[derive(Clone)]
struct AppState {
    db: CentralDb,
    config: Arc<ServerConfig>,
    syncing: Arc<AtomicBool>,
}

#[derive(Clone)]
struct CentralDb {
    path: PathBuf,
}

struct PreparedLogbookRow {
    portal_id: Option<String>,
    dedup_key: String,
    minggu: u32,
    tanggal: String,
    jam_mulai: String,
    jam_selesai: String,
    kegiatan: String,
    mata_kuliah: String,
    sesuai_kuliah: bool,
    has_file_progres: bool,
    has_file_foto: bool,
    tahun_akademik: String,
    semester: String,
}

struct HttpRequest {
    method: String,
    path: String,
    query: BTreeMap<String, String>,
    headers: BTreeMap<String, String>,
}

struct HttpResponse {
    status: u16,
    reason: &'static str,
    content_type: &'static str,
    etag: Option<String>,
    allow: Option<&'static str>,
    body: Vec<u8>,
}

impl HttpResponse {
    fn json<T: serde::Serialize>(status: u16, reason: &'static str, payload: &T) -> Self {
        let body = serde_json::to_vec(payload).unwrap_or_else(|_| {
            br#"{"error":{"code":"INTERNAL","message":"Gagal membentuk respons JSON.","retryable":false}}"#.to_vec()
        });
        let etag = Some(compute_etag(&body));
        Self {
            status,
            reason,
            content_type: "application/json; charset=utf-8",
            etag,
            allow: None,
            body,
        }
    }

    fn json_stable_etag<T: serde::Serialize>(
        status: u16,
        reason: &'static str,
        payload: &T,
    ) -> Self {
        let mut resp = Self::json(status, reason, payload);
        // Kecualikan `meta.generated_at` agar ETag tetap stabil lintas detik bila data tidak berubah.
        if let Ok(mut value) = serde_json::from_slice::<serde_json::Value>(&resp.body) {
            if let Some(meta) = value.get_mut("meta").and_then(|m| m.as_object_mut()) {
                meta.remove("generated_at");
            }
            if let Ok(canonical) = serde_json::to_vec(&value) {
                resp.etag = Some(compute_etag(&canonical));
            }
        }
        resp
    }

    fn json_error(status: u16, reason: &'static str, code: &str, message: &str, retryable: bool) -> Self {
        Self::json(
            status,
            reason,
            &ApiErrorResponse {
                error: ApiErrorBody {
                    code: code.to_string(),
                    message: message.to_string(),
                    retryable,
                },
            },
        )
    }

    fn not_modified(etag: String) -> Self {
        Self {
            status: 304,
            reason: "Not Modified",
            content_type: "application/json; charset=utf-8",
            etag: Some(etag),
            allow: None,
            body: Vec::new(),
        }
    }

    fn no_content(allow: &'static str) -> Self {
        Self {
            status: 204,
            reason: "No Content",
            content_type: "text/plain; charset=utf-8",
            etag: None,
            allow: Some(allow),
            body: Vec::new(),
        }
    }
}

impl CentralDb {
    fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).with_context(|| {
                    format!("Gagal membuat folder database: {}", parent.display())
                })?;
            }
        }
        let db = Self { path };
        db.connection()?.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;

             CREATE TABLE IF NOT EXISTS monitoring_students (
                 nrp TEXT PRIMARY KEY,
                 nama TEXT NOT NULL,
                 tahun_akademik TEXT,
                 semester TEXT,
                 last_synced_at TEXT,
                 last_full_sync_at TEXT,
                 sync_state TEXT NOT NULL DEFAULT 'pending',
                 sync_error TEXT,
                 updated_at TEXT NOT NULL
             );

             CREATE TABLE IF NOT EXISTS monitoring_logbooks (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 nrp TEXT NOT NULL,
                 portal_id TEXT,
                 dedup_key TEXT NOT NULL,
                 minggu INTEGER NOT NULL,
                 tanggal TEXT NOT NULL,
                 jam_mulai TEXT NOT NULL,
                 jam_selesai TEXT NOT NULL,
                 kegiatan TEXT NOT NULL,
                 mata_kuliah TEXT NOT NULL DEFAULT '',
                 sesuai_kuliah INTEGER NOT NULL DEFAULT 0,
                 has_file_progres INTEGER NOT NULL DEFAULT 0,
                 has_file_foto INTEGER NOT NULL DEFAULT 0,
                 tahun_akademik TEXT NOT NULL,
                 semester TEXT NOT NULL,
                 updated_at TEXT NOT NULL,
                 FOREIGN KEY(nrp) REFERENCES monitoring_students(nrp) ON UPDATE CASCADE ON DELETE CASCADE
             );

             CREATE UNIQUE INDEX IF NOT EXISTS idx_mon_logbooks_nrp_key
                 ON monitoring_logbooks(nrp, dedup_key);
             CREATE INDEX IF NOT EXISTS idx_mon_logbooks_nrp_minggu
                 ON monitoring_logbooks(nrp, minggu);
             CREATE INDEX IF NOT EXISTS idx_mon_logbooks_tanggal
                 ON monitoring_logbooks(tanggal DESC, id DESC);

             CREATE TABLE IF NOT EXISTS monitoring_announcements (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 isi TEXT NOT NULL,
                 created_at TEXT NOT NULL,
                 pinned INTEGER NOT NULL DEFAULT 0
             );

             CREATE TABLE IF NOT EXISTS monitoring_sync_meta (
                 id INTEGER PRIMARY KEY CHECK(id = 1),
                 last_synced_at TEXT,
                 academic_year TEXT NOT NULL,
                 semester TEXT NOT NULL,
                 partial INTEGER NOT NULL DEFAULT 0,
                 warnings_json TEXT NOT NULL DEFAULT '[]'
             );",
        )?;
        db.ensure_student_column("last_full_sync_at", "TEXT")?;
        Ok(db)
    }

    fn ensure_student_column(&self, column: &str, sql_type: &str) -> Result<()> {
        let conn = self.connection()?;
        let mut stmt = conn.prepare("PRAGMA table_info(monitoring_students)")?;
        let exists = stmt
            .query_map([], |r| r.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .iter()
            .any(|name| name == column);
        if !exists {
            conn.execute(
                &format!("ALTER TABLE monitoring_students ADD COLUMN {column} {sql_type}"),
                [],
            )?;
        }
        Ok(())
    }

    fn connection(&self) -> Result<Connection> {
        let conn = Connection::open(&self.path)
            .with_context(|| format!("Gagal membuka database: {}", self.path.display()))?;
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")?;
        Ok(conn)
    }

    fn ensure_meta_defaults(&self, academic_year: &str, semester: &str) -> Result<()> {
        let conn = self.connection()?;
        conn.execute(
            "INSERT OR IGNORE INTO monitoring_sync_meta(id, last_synced_at, academic_year, semester, partial, warnings_json)
             VALUES (1, NULL, ?1, ?2, 0, '[]')",
            params![academic_year, semester],
        )?;
        Ok(())
    }

    fn update_meta(
        &self,
        last_synced_at: Option<&str>,
        academic_year: &str,
        semester: &str,
        partial: bool,
        warnings: &[String],
    ) -> Result<()> {
        let conn = self.connection()?;
        let warnings_json = serde_json::to_string(warnings).unwrap_or_else(|_| "[]".to_string());
        conn.execute(
            "INSERT INTO monitoring_sync_meta(id, last_synced_at, academic_year, semester, partial, warnings_json)
             VALUES (1, ?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET
                 last_synced_at = COALESCE(excluded.last_synced_at, monitoring_sync_meta.last_synced_at),
                 academic_year = excluded.academic_year,
                 semester = excluded.semester,
                 partial = excluded.partial,
                 warnings_json = excluded.warnings_json",
            params![
                last_synced_at,
                academic_year,
                semester,
                partial as i64,
                warnings_json
            ],
        )?;
        Ok(())
    }

    fn student_sync_cursor(
        &self,
        nrp: &str,
        tahun_akademik: &str,
        semester: &str,
    ) -> Result<(u32, Option<String>)> {
        let conn = self.connection()?;
        let max_week: u32 = conn
            .query_row(
                "SELECT COALESCE(MAX(minggu), 0) FROM monitoring_logbooks
                 WHERE nrp = ?1 AND tahun_akademik = ?2 AND semester = ?3",
                params![nrp, tahun_akademik, semester],
                |r| r.get::<_, i64>(0),
            )?
            .max(0) as u32;
        let last_full_sync_at: Option<String> = conn
            .query_row(
                "SELECT last_full_sync_at FROM monitoring_students WHERE nrp = ?1",
                params![nrp],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        Ok((max_week, last_full_sync_at))
    }

    fn ensure_student_header(
        &self,
        nrp: &str,
        nama: &str,
        tahun_akademik: &str,
        semester: &str,
    ) -> Result<()> {
        let conn = self.connection()?;
        let now = now_rfc3339();
        conn.execute(
            "INSERT INTO monitoring_students(nrp, nama, tahun_akademik, semester, last_synced_at, sync_state, sync_error, updated_at)
             VALUES (?1, ?2, ?3, ?4, NULL, 'pending', NULL, ?5)
             ON CONFLICT(nrp) DO UPDATE SET
                 nama = excluded.nama,
                 tahun_akademik = excluded.tahun_akademik,
                 semester = excluded.semester,
                 updated_at = excluded.updated_at",
            params![nrp, nama, tahun_akademik, semester, now],
        )?;
        Ok(())
    }

    fn upsert_student_week(
        &self,
        nrp: &str,
        tahun_akademik: &str,
        semester: &str,
        week: u32,
        entries: &[PreparedLogbookRow],
    ) -> Result<()> {
        let mut conn = self.connection()?;
        let tx = conn.transaction()?;
        let now = now_rfc3339();

        let keep_keys: HashSet<&str> = entries.iter().map(|e| e.dedup_key.as_str()).collect();
        let existing_keys: Vec<(i64, String)> = {
            let mut stmt = tx.prepare(
                "SELECT id, dedup_key FROM monitoring_logbooks
                 WHERE nrp = ?1 AND tahun_akademik = ?2 AND semester = ?3 AND minggu = ?4",
            )?;
            let rows = stmt.query_map(params![nrp, tahun_akademik, semester, week], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };

        for (row_id, key) in existing_keys {
            if !keep_keys.contains(key.as_str()) {
                tx.execute(
                    "DELETE FROM monitoring_logbooks WHERE id = ?1",
                    params![row_id],
                )?;
            }
        }

        for entry in entries {
            tx.execute(
                "INSERT INTO monitoring_logbooks(
                     nrp, portal_id, dedup_key, minggu, tanggal, jam_mulai, jam_selesai,
                     kegiatan, mata_kuliah, sesuai_kuliah, has_file_progres, has_file_foto,
                     tahun_akademik, semester, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
                 ON CONFLICT(nrp, dedup_key) DO UPDATE SET
                     portal_id = excluded.portal_id,
                     minggu = excluded.minggu,
                     tanggal = excluded.tanggal,
                     jam_mulai = excluded.jam_mulai,
                     jam_selesai = excluded.jam_selesai,
                     kegiatan = excluded.kegiatan,
                     mata_kuliah = excluded.mata_kuliah,
                     sesuai_kuliah = excluded.sesuai_kuliah,
                     has_file_progres = excluded.has_file_progres,
                     has_file_foto = excluded.has_file_foto,
                     tahun_akademik = excluded.tahun_akademik,
                     semester = excluded.semester,
                     updated_at = excluded.updated_at",
                params![
                    nrp,
                    entry.portal_id,
                    entry.dedup_key,
                    entry.minggu,
                    entry.tanggal,
                    entry.jam_mulai,
                    entry.jam_selesai,
                    entry.kegiatan,
                    entry.mata_kuliah,
                    entry.sesuai_kuliah as i64,
                    entry.has_file_progres as i64,
                    entry.has_file_foto as i64,
                    entry.tahun_akademik,
                    entry.semester,
                    now,
                ],
            )?;
        }

        tx.execute(
            "UPDATE monitoring_students SET last_synced_at = ?1, updated_at = ?1 WHERE nrp = ?2",
            params![now, nrp],
        )?;
        tx.commit()?;
        Ok(())
    }

    fn finalize_student_sync(
        &self,
        nrp: &str,
        nama: &str,
        tahun_akademik: &str,
        semester: &str,
        sync_state: &str,
        sync_error: Option<&str>,
        mark_full_sync: bool,
    ) -> Result<()> {
        let conn = self.connection()?;
        let now = now_rfc3339();
        let full_ts = mark_full_sync.then_some(now.as_str());
        conn.execute(
            "INSERT INTO monitoring_students(nrp, nama, tahun_akademik, semester, last_synced_at, last_full_sync_at, sync_state, sync_error, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?5)
             ON CONFLICT(nrp) DO UPDATE SET
                 nama = excluded.nama,
                 tahun_akademik = excluded.tahun_akademik,
                 semester = excluded.semester,
                 last_synced_at = excluded.last_synced_at,
                 last_full_sync_at = COALESCE(excluded.last_full_sync_at, monitoring_students.last_full_sync_at),
                 sync_state = excluded.sync_state,
                 sync_error = excluded.sync_error,
                 updated_at = excluded.updated_at",
            params![
                nrp,
                nama,
                tahun_akademik,
                semester,
                now,
                full_ts,
                sync_state,
                sync_error
            ],
        )?;
        Ok(())
    }

    #[cfg(test)]
    fn upsert_student_sync_success(
        &self,
        nrp: &str,
        nama: &str,
        tahun_akademik: &str,
        semester: &str,
        sync_state: &str,
        sync_error: Option<&str>,
        successful_weeks: &[u32],
        entries: &[PreparedLogbookRow],
    ) -> Result<()> {
        let mut conn = self.connection()?;
        let tx = conn.transaction()?;
        let now = now_rfc3339();

        tx.execute(
            "INSERT INTO monitoring_students(nrp, nama, tahun_akademik, semester, last_synced_at, sync_state, sync_error, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?5)
             ON CONFLICT(nrp) DO UPDATE SET
                 nama = excluded.nama,
                 tahun_akademik = excluded.tahun_akademik,
                 semester = excluded.semester,
                 last_synced_at = excluded.last_synced_at,
                 sync_state = excluded.sync_state,
                 sync_error = excluded.sync_error,
                 updated_at = excluded.updated_at",
            params![
                nrp,
                nama,
                tahun_akademik,
                semester,
                now,
                sync_state,
                sync_error
            ],
        )?;

        for &week in successful_weeks {
            let keep_keys: HashSet<&str> = entries
                .iter()
                .filter(|e| e.minggu == week)
                .map(|e| e.dedup_key.as_str())
                .collect();

            let existing_keys: Vec<(i64, String)> = {
                let mut stmt = tx.prepare(
                    "SELECT id, dedup_key FROM monitoring_logbooks
                     WHERE nrp = ?1 AND tahun_akademik = ?2 AND semester = ?3 AND minggu = ?4",
                )?;
                let rows = stmt.query_map(params![nrp, tahun_akademik, semester, week], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
                })?;
                rows.collect::<rusqlite::Result<Vec<_>>>()?
            };

            for (row_id, key) in existing_keys {
                if !keep_keys.contains(key.as_str()) {
                    tx.execute("DELETE FROM monitoring_logbooks WHERE id = ?1", params![row_id])?;
                }
            }
        }

        for entry in entries {
            tx.execute(
                "INSERT INTO monitoring_logbooks(
                     nrp, portal_id, dedup_key, minggu, tanggal, jam_mulai, jam_selesai,
                     kegiatan, mata_kuliah, sesuai_kuliah, has_file_progres, has_file_foto,
                     tahun_akademik, semester, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
                 ON CONFLICT(nrp, dedup_key) DO UPDATE SET
                     portal_id = excluded.portal_id,
                     minggu = excluded.minggu,
                     tanggal = excluded.tanggal,
                     jam_mulai = excluded.jam_mulai,
                     jam_selesai = excluded.jam_selesai,
                     kegiatan = excluded.kegiatan,
                     mata_kuliah = excluded.mata_kuliah,
                     sesuai_kuliah = excluded.sesuai_kuliah,
                     has_file_progres = excluded.has_file_progres,
                     has_file_foto = excluded.has_file_foto,
                     tahun_akademik = excluded.tahun_akademik,
                     semester = excluded.semester,
                     updated_at = excluded.updated_at",
                params![
                    nrp,
                    entry.portal_id,
                    entry.dedup_key,
                    entry.minggu,
                    entry.tanggal,
                    entry.jam_mulai,
                    entry.jam_selesai,
                    entry.kegiatan,
                    entry.mata_kuliah,
                    entry.sesuai_kuliah as i64,
                    entry.has_file_progres as i64,
                    entry.has_file_foto as i64,
                    entry.tahun_akademik,
                    entry.semester,
                    now,
                ],
            )?;
        }

        tx.commit()?;
        Ok(())
    }

    fn read_meta(&self, default_year: &str, default_semester: &str) -> Result<MonitoringSyncMeta> {
        let conn = self.connection()?;
        let row = conn
            .query_row(
                "SELECT last_synced_at, academic_year, semester, partial, warnings_json
                 FROM monitoring_sync_meta WHERE id = 1",
                [],
                |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)? != 0,
                        r.get::<_, String>(4)?,
                    ))
                },
            )
            .optional()?;
        let (last_synced_at, academic_year, semester, partial, warnings_json) = row
            .unwrap_or_else(|| {
                (
                    None,
                    default_year.to_string(),
                    default_semester.to_string(),
                    false,
                    "[]".to_string(),
                )
            });
        let warnings: Vec<String> = serde_json::from_str(&warnings_json).unwrap_or_default();
        Ok(MonitoringSyncMeta {
            generated_at: now_rfc3339(),
            last_synced_at,
            academic_year,
            semester,
            partial,
            warnings,
        })
    }

    fn get_health(&self) -> Result<HealthResponse> {
        let conn = self.connection()?;
        let students: usize = conn.query_row(
            "SELECT COUNT(*) FROM monitoring_students",
            [],
            |r| r.get::<_, i64>(0),
        )? as usize;
        let last_synced_at: Option<String> = conn
            .query_row(
                "SELECT last_synced_at FROM monitoring_sync_meta WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        Ok(HealthResponse {
            status: "ok".to_string(),
            students,
            last_synced_at,
        })
    }

    fn get_overview(
        &self,
        query: Option<&str>,
        recent_limit: usize,
        default_year: &str,
        default_semester: &str,
    ) -> Result<MonitoringOverviewResponse> {
        let conn = self.connection()?;
        let mut students = Vec::new();
        let search = query.map(str::trim).filter(|s| !s.is_empty());

        if let Some(q) = search {
            let pattern = format!("%{}%", escape_like(q));
            let mut stmt = conn.prepare(
                "SELECT s.nrp, s.nama, s.tahun_akademik, s.semester,
                        COUNT(l.id) AS logbook_count,
                        MAX(l.tanggal) AS latest_entry_date,
                        s.last_synced_at, s.sync_state
                 FROM monitoring_students s
                 LEFT JOIN monitoring_logbooks l ON l.nrp = s.nrp
                 WHERE s.nrp LIKE ?1 ESCAPE '\\' OR s.nama LIKE ?1 ESCAPE '\\'
                 GROUP BY s.nrp
                 ORDER BY s.nrp ASC",
            )?;
            let rows = stmt.query_map(params![pattern], row_to_student_summary)?;
            for row in rows {
                students.push(row?);
            }
        } else {
            let mut stmt = conn.prepare(
                "SELECT s.nrp, s.nama, s.tahun_akademik, s.semester,
                        COUNT(l.id) AS logbook_count,
                        MAX(l.tanggal) AS latest_entry_date,
                        s.last_synced_at, s.sync_state
                 FROM monitoring_students s
                 LEFT JOIN monitoring_logbooks l ON l.nrp = s.nrp
                 GROUP BY s.nrp
                 ORDER BY s.nrp ASC",
            )?;
            let rows = stmt.query_map([], row_to_student_summary)?;
            for row in rows {
                students.push(row?);
            }
        }

        let mut recent_logbooks = Vec::new();
        {
            let mut stmt = conn.prepare(
                "SELECT l.id, l.nrp, s.nama, l.minggu, l.tanggal, l.kegiatan
                 FROM monitoring_logbooks l
                 INNER JOIN monitoring_students s ON s.nrp = l.nrp
                 ORDER BY l.tanggal DESC, l.id DESC
                 LIMIT ?1",
            )?;
            let rows = stmt.query_map(params![recent_limit as i64], |r| {
                let kegiatan: String = r.get(5)?;
                Ok(MonitoringRecentEntry {
                    id: r.get(0)?,
                    nrp: r.get(1)?,
                    nama: r.get(2)?,
                    minggu: r.get::<_, i64>(3)? as u32,
                    tanggal: r.get(4)?,
                    kegiatan_preview: truncate_chars(&kegiatan, 90),
                })
            })?;
            for row in rows {
                recent_logbooks.push(row?);
            }
        }

        let announcements = self.read_announcements(50)?;
        let meta = self.read_meta(default_year, default_semester)?;

        Ok(MonitoringOverviewResponse {
            students,
            recent_logbooks,
            announcements,
            meta,
        })
    }

    fn read_announcements(&self, limit: usize) -> Result<Vec<MonitoringAnnouncement>> {
        let conn = self.connection()?;
        let mut stmt = conn.prepare(
            "SELECT id, isi, created_at, pinned
             FROM monitoring_announcements
             ORDER BY pinned DESC, id DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |r| {
            Ok(MonitoringAnnouncement {
                id: r.get(0)?,
                isi: r.get(1)?,
                created_at: r.get(2)?,
                pinned: r.get::<_, i64>(3)? != 0,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(Into::into)
    }

    fn get_student_logbooks(
        &self,
        nrp: &str,
        minggu: Option<u32>,
        query: Option<&str>,
        page: usize,
        limit: usize,
        sort_asc: bool,
        default_year: &str,
        default_semester: &str,
    ) -> Result<Option<MonitoringStudentLogbooksResponse>> {
        let conn = self.connection()?;
        let student = conn
            .query_row(
                "SELECT s.nrp, s.nama, s.tahun_akademik, s.semester,
                        COUNT(l.id) AS logbook_count,
                        MAX(l.tanggal) AS latest_entry_date,
                        s.last_synced_at, s.sync_state
                 FROM monitoring_students s
                 LEFT JOIN monitoring_logbooks l ON l.nrp = s.nrp
                 WHERE s.nrp = ?1
                 GROUP BY s.nrp",
                params![nrp],
                row_to_student_summary,
            )
            .optional()?;
        let Some(student) = student else {
            return Ok(None);
        };

        let search_pattern = query
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|q| format!("%{}%", escape_like(q)));
        let minggu_val = minggu.map(i64::from);

        let total: usize = conn.query_row(
            "SELECT COUNT(*) FROM monitoring_logbooks
             WHERE nrp = ?1
               AND (?2 IS NULL OR minggu = ?2)
               AND (?3 IS NULL OR kegiatan LIKE ?3 ESCAPE '\\' OR mata_kuliah LIKE ?3 ESCAPE '\\' OR tanggal LIKE ?3 ESCAPE '\\')",
            params![nrp, minggu_val, search_pattern],
            |r| r.get::<_, i64>(0),
        )? as usize;

        let offset = page.saturating_sub(1).saturating_mul(limit);
        let order_sql = if sort_asc {
            "ORDER BY tanggal ASC, jam_mulai ASC, id ASC"
        } else {
            "ORDER BY tanggal DESC, jam_mulai DESC, id DESC"
        };
        let sql = format!(
            "SELECT id, nrp, minggu, tanggal, jam_mulai, jam_selesai, kegiatan,
                    mata_kuliah, sesuai_kuliah, has_file_progres, has_file_foto, updated_at
             FROM monitoring_logbooks
             WHERE nrp = ?1
               AND (?2 IS NULL OR minggu = ?2)
               AND (?3 IS NULL OR kegiatan LIKE ?3 ESCAPE '\\' OR mata_kuliah LIKE ?3 ESCAPE '\\' OR tanggal LIKE ?3 ESCAPE '\\')
             {order_sql}
             LIMIT ?4 OFFSET ?5"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(
            params![nrp, minggu_val, search_pattern, limit as i64, offset as i64],
            |r| {
                Ok(MonitoringLogbookEntry {
                    id: r.get(0)?,
                    nrp: r.get(1)?,
                    minggu: r.get::<_, i64>(2)? as u32,
                    tanggal: r.get(3)?,
                    jam_mulai: r.get(4)?,
                    jam_selesai: r.get(5)?,
                    kegiatan: r.get(6)?,
                    mata_kuliah: r.get(7)?,
                    sesuai_kuliah: r.get::<_, i64>(8)? != 0,
                    has_file_progres: r.get::<_, i64>(9)? != 0,
                    has_file_foto: r.get::<_, i64>(10)? != 0,
                    updated_at: r.get(11)?,
                })
            },
        )?;
        let items = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        let has_more = offset.saturating_add(items.len()) < total;
        let meta = self.read_meta(default_year, default_semester)?;

        Ok(Some(MonitoringStudentLogbooksResponse {
            student,
            items,
            pagination: MonitoringPagination {
                page,
                limit,
                total,
                has_more,
            },
            meta,
        }))
    }
}

fn row_to_student_summary(r: &rusqlite::Row<'_>) -> rusqlite::Result<MonitoringStudentSummary> {
    Ok(MonitoringStudentSummary {
        nrp: r.get(0)?,
        nama: r.get(1)?,
        tahun_akademik: r.get(2)?,
        semester: r.get(3)?,
        logbook_count: r.get::<_, i64>(4)? as usize,
        latest_entry_date: r.get(5)?,
        last_synced_at: r.get(6)?,
        sync_state: r.get(7)?,
    })
}

fn now_rfc3339() -> String {
    Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

fn escape_like(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}...")
    } else {
        collected
    }
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn compute_etag(body: &[u8]) -> String {
    format!("\"v1-{}-{:016x}\"", body.len(), fnv1a_64(body))
}

fn etag_matches(header_value: &str, current_etag: &str) -> bool {
    let current = current_etag.trim();
    header_value.split(',').any(|candidate| {
        let candidate = candidate.trim();
        let stripped = candidate.strip_prefix("W/").unwrap_or(candidate).trim();
        candidate == "*" || stripped == current
    })
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn is_valid_nrp(nrp: &str) -> bool {
    !nrp.is_empty() && nrp.len() <= 32 && nrp.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn build_dedup_key(
    portal_id: Option<&str>,
    minggu: u32,
    tanggal: &str,
    jam_mulai: &str,
    jam_selesai: &str,
    kegiatan: &str,
) -> String {
    if let Some(pid) = portal_id.map(str::trim).filter(|v| !v.is_empty()) {
        return format!("portal:{pid}");
    }
    let raw = format!("{minggu}|{tanggal}|{jam_mulai}|{jam_selesai}|{kegiatan}");
    format!("row:{:016x}", fnv1a_64(raw.as_bytes()))
}

fn prepare_portal_row(
    entry: PortalLogbookEntry,
    fallback_week: u32,
    tahun: &str,
    semester: &str,
) -> Option<PreparedLogbookRow> {
    let entry = portal::normalize_portal_entry(entry);
    let tanggal = entry.tanggal.filter(|v| !v.trim().is_empty())?;
    let kegiatan = entry.kegiatan.filter(|v| !v.trim().is_empty())?;
    let jam_mulai = entry.jam_mulai.unwrap_or_else(|| "08:00".to_string());
    let jam_selesai = entry.jam_selesai.unwrap_or_else(|| "17:00".to_string());
    let minggu = entry
        .minggu
        .as_deref()
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|w| (1..=24).contains(w))
        .unwrap_or(fallback_week);
    let sesuai_kuliah = entry
        .sesuai_kuliah
        .as_deref()
        .map(|v| {
            let lower = v.to_ascii_lowercase();
            lower.contains("ya") || lower == "1"
        })
        .unwrap_or_else(|| entry.mata_kuliah.as_deref().is_some_and(|m| !m.trim().is_empty()));
    let mata_kuliah = entry.mata_kuliah.unwrap_or_default();
    let has_file_progres = entry.file_progres.as_deref().is_some_and(|v| !v.trim().is_empty());
    let has_file_foto = entry.file_foto.as_deref().is_some_and(|v| !v.trim().is_empty());
    let portal_id = entry.portal_id.map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    let dedup_key = build_dedup_key(
        portal_id.as_deref(),
        minggu,
        &tanggal,
        &jam_mulai,
        &jam_selesai,
        &kegiatan,
    );
    Some(PreparedLogbookRow {
        portal_id,
        dedup_key,
        minggu,
        tanggal,
        jam_mulai,
        jam_selesai,
        kegiatan,
        mata_kuliah,
        sesuai_kuliah,
        has_file_progres,
        has_file_foto,
        tahun_akademik: tahun.to_string(),
        semester: semester.to_string(),
    })
}

fn load_sync_accounts_from_iter<I>(vars: I) -> (Vec<SyncAccount>, Vec<String>)
where
    I: IntoIterator<Item = (String, String)>,
{
    let mut grouped: BTreeMap<usize, (Option<String>, Option<String>)> = BTreeMap::new();
    for (key, val) in vars {
        let Some(rest) = key.strip_prefix("PENS_ACCOUNT_") else {
            continue;
        };
        if let Some(idx_str) = rest.strip_suffix("_EMAIL") {
            if let Ok(idx) = idx_str.parse::<usize>() {
                let entry = grouped.entry(idx).or_default();
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    entry.0 = Some(trimmed.to_string());
                }
            }
        } else if let Some(idx_str) = rest.strip_suffix("_PASSWORD") {
            if let Ok(idx) = idx_str.parse::<usize>() {
                let entry = grouped.entry(idx).or_default();
                if !val.trim().is_empty() {
                    entry.1 = Some(val);
                }
            }
        }
    }

    let mut accounts = Vec::new();
    let mut warnings = Vec::new();
    for (index, (email, password)) in grouped {
        match (email, password) {
            (Some(email), Some(password)) => accounts.push(SyncAccount {
                index,
                email,
                password,
            }),
            _ => warnings.push(format!(
                "Konfigurasi PENS_ACCOUNT_{index} tidak lengkap dan dilewati."
            )),
        }
    }
    (accounts, warnings)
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
            eprintln!("[WARN] Gagal memuat file env {}: {}", env_path.display(), err);
        } else {
            println!("[ENV] Memuat konfigurasi dari {}", env_path.display());
        }
    } else if let Some(env_path) = auto_detect_env_file() {
        if let Err(err) = dotenvy::from_path(&env_path) {
            eprintln!("[WARN] Gagal memuat file env {}: {}", env_path.display(), err);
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

struct AccountSyncOutcome {
    any_success: bool,
    partial: bool,
    warnings: Vec<String>,
}

fn should_full_sync(
    cached_max_week: u32,
    last_full_sync_at: Option<&str>,
    now_epoch: i64,
    force_full: bool,
) -> bool {
    if force_full || cached_max_week == 0 {
        return true;
    }
    let Some(raw) = last_full_sync_at.map(str::trim).filter(|v| !v.is_empty()) else {
        return true;
    };
    let Ok(parsed) = chrono::DateTime::parse_from_rfc3339(raw) else {
        return true;
    };
    now_epoch.saturating_sub(parsed.timestamp()) >= FULL_SYNC_EVERY_SECS
}

fn compute_sync_start_week(cached_max_week: u32, full_sync: bool) -> u32 {
    if full_sync || cached_max_week == 0 {
        1
    } else {
        cached_max_week.saturating_sub(1).max(1)
    }
}

fn should_early_stop(
    week: u32,
    highest_known_week: u32,
    consecutive_empty: u32,
    threshold: u32,
) -> bool {
    consecutive_empty >= threshold && week >= highest_known_week.saturating_add(threshold)
}

fn sync_single_account(state: &AppState, account: &SyncAccount, force_full: bool) -> AccountSyncOutcome {
    let config = &state.config;
    println!("[SYNC] Memproses PENS_ACCOUNT_{}...", account.index);

    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(err) => {
            let msg = format!(
                "Gagal membuat runtime sync PENS_ACCOUNT_{}: {err}",
                account.index
            );
            eprintln!("[SYNC] {msg}");
            return AccountSyncOutcome {
                any_success: false,
                partial: true,
                warnings: vec![msg],
            };
        }
    };

    let (client, identity, nrp, nama) = match runtime.block_on(async {
        let client = portal::authenticate_pens(&account.email, &account.password).await?;
        let identity = portal::fetch_student_identity(&client).await?;
        let nrp = identity
            .nrp
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .ok_or_else(|| PortalError::HtmlChanged("NRP mahasiswa tidak ditemukan".to_string()))?
            .to_string();
        let nama = identity
            .nama
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .unwrap_or(&nrp)
            .to_string();
        Ok::<_, PortalError>((client, identity, nrp, nama))
    }) {
        Ok(val) => val,
        Err(err) => {
            let msg = format!("Sync PENS_ACCOUNT_{} gagal: {err}", account.index);
            eprintln!("[SYNC] {msg}");
            return AccountSyncOutcome {
                any_success: false,
                partial: true,
                warnings: vec![msg],
            };
        }
    };

    if let Err(err) = state.db.ensure_student_header(
        &nrp,
        &nama,
        &config.logbook_year,
        &config.logbook_semester,
    ) {
        let msg = format!("Gagal menyimpan header NRP {nrp}: {err}");
        eprintln!("[SYNC] {msg}");
        return AccountSyncOutcome {
            any_success: false,
            partial: true,
            warnings: vec![msg],
        };
    }

    let (cached_max_week, last_full_sync_at) = state
        .db
        .student_sync_cursor(&nrp, &config.logbook_year, &config.logbook_semester)
        .unwrap_or((0, None));
    let full_sync = should_full_sync(
        cached_max_week,
        last_full_sync_at.as_deref(),
        Utc::now().timestamp(),
        force_full,
    );
    let start_week = compute_sync_start_week(cached_max_week, full_sync);
    let mode_label = if full_sync { "full" } else { "inkremental" };
    println!(
        "[SYNC] NRP {nrp} ({mode_label}): mulai minggu {start_week}..={} (cache maks minggu {cached_max_week})",
        config.max_week
    );

    let mut account_warnings: Vec<String> = Vec::new();
    let mut table_seen = false;
    let mut total_entries_fetched = 0usize;
    let mut weeks_checked = 0usize;
    let mut highest_known_week = cached_max_week;
    let mut consecutive_empty = 0u32;
    let mut session_expired = false;
    let mut early_stopped = false;
    let mut current_week = start_week;

    while current_week <= config.max_week && !session_expired && !early_stopped {
        let batch_end = current_week
            .saturating_add(WEEK_BATCH_SIZE as u32 - 1)
            .min(config.max_week);
        let batch_weeks: Vec<u32> = (current_week..=batch_end).collect();
        let year = config.logbook_year.clone();
        let semester = config.logbook_semester.clone();

        let batch_results = runtime.block_on(async {
            let mut handles = Vec::with_capacity(batch_weeks.len());
            for week in batch_weeks {
                let c = client.clone();
                let id = identity.clone();
                let y = year.clone();
                let s = semester.clone();
                handles.push(tokio::spawn(async move {
                    let res = portal::fetch_logbook_entries_for_term(&c, &id, week, &y, &s).await;
                    (week, res)
                }));
            }
            let mut out = Vec::with_capacity(handles.len());
            for handle in handles {
                if let Ok(item) = handle.await {
                    out.push(item);
                }
            }
            out
        });

        let mut ordered = batch_results;
        ordered.sort_by_key(|(w, _)| *w);

        for (week, result) in ordered {
            weeks_checked += 1;
            match result {
                Ok(entries) => {
                    table_seen = true;
                    let (deduped, _, _) = portal::deduplicate_portal_entries(entries);
                    let week_rows: Vec<PreparedLogbookRow> = deduped
                        .into_iter()
                        .filter_map(|e| {
                            prepare_portal_row(
                                e,
                                week,
                                &config.logbook_year,
                                &config.logbook_semester,
                            )
                        })
                        .collect();
                    let count = week_rows.len();
                    if let Err(err) = state.db.upsert_student_week(
                        &nrp,
                        &config.logbook_year,
                        &config.logbook_semester,
                        week,
                        &week_rows,
                    ) {
                        account_warnings.push(format!(
                            "Gagal menyimpan minggu {week} untuk NRP {nrp}: {err}"
                        ));
                    } else if count > 0 {
                        total_entries_fetched += count;
                        highest_known_week = highest_known_week.max(week);
                        consecutive_empty = 0;
                        println!("[SYNC] NRP {nrp} | minggu {week} OK ({count} entri)");
                    } else {
                        consecutive_empty += 1;
                        println!("[SYNC] NRP {nrp} | minggu {week} kosong");
                    }
                }
                Err(PortalError::LogbookTableNotFound) => {
                    consecutive_empty += 1;
                    println!("[SYNC] NRP {nrp} | minggu {week} kosong");
                }
                Err(PortalError::SessionExpired | PortalError::LoginRedirect) => {
                    account_warnings.push(format!(
                        "Sesi PENS_ACCOUNT_{} kedaluwarsa pada minggu {week}.",
                        account.index
                    ));
                    session_expired = true;
                    break;
                }
                Err(err) => {
                    // Jangan hitung error transien sebagai minggu kosong agar tidak early-stop salah.
                    account_warnings.push(format!(
                        "Gagal mengambil minggu {week} untuk PENS_ACCOUNT_{}: {err}",
                        account.index
                    ));
                    println!("[SYNC] NRP {nrp} | minggu {week} gagal: {err}");
                }
            }

            if should_early_stop(week, highest_known_week, consecutive_empty, EARLY_STOP_EMPTY_WEEKS)
            {
                println!(
                    "[SYNC] Early-stop NRP {nrp} di minggu {week} ({consecutive_empty} minggu kosong berturut-turut)"
                );
                early_stopped = true;
                break;
            }
        }

        current_week = batch_end.saturating_add(1);
    }

    if !table_seen && cached_max_week == 0 && account_warnings.is_empty() {
        account_warnings.push(format!(
            "Tidak ada tabel logbook ditemukan untuk PENS_ACCOUNT_{} (minggu {start_week}–{}).",
            account.index, config.max_week
        ));
    }

    let partial = !account_warnings.is_empty();
    let sync_state = if partial { "partial" } else { "synced" };
    let sync_error = partial.then(|| account_warnings.join(" "));
    let mark_full_sync = full_sync && !partial;

    if let Err(err) = state.db.finalize_student_sync(
        &nrp,
        &nama,
        &config.logbook_year,
        &config.logbook_semester,
        sync_state,
        sync_error.as_deref(),
        mark_full_sync,
    ) {
        let msg = format!("Gagal finalisasi sync PENS_ACCOUNT_{}: {err}", account.index);
        eprintln!("[SYNC] {msg}");
        account_warnings.push(msg);
        return AccountSyncOutcome {
            any_success: false,
            partial: true,
            warnings: account_warnings,
        };
    }

    println!(
        "[SYNC] OK PENS_ACCOUNT_{} -> NRP {nrp} ({mode_label}, {weeks_checked} minggu dicek, {total_entries_fetched} entri)"
        , account.index
    );
    AccountSyncOutcome {
        any_success: true,
        partial,
        warnings: account_warnings,
    }
}

fn run_sync_once(state: &AppState, force_full: bool) -> bool {
    if state
        .syncing
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return false;
    }

    struct ResetFlag(Arc<AtomicBool>);
    impl Drop for ResetFlag {
        fn drop(&mut self) {
            self.0.store(false, Ordering::SeqCst);
        }
    }
    let _reset = ResetFlag(Arc::clone(&state.syncing));

    let config = &state.config;
    let mut warnings = config.config_warnings.clone();
    let mut partial = !warnings.is_empty();
    let mut any_success = false;

    if config.accounts.is_empty() {
        warnings.push(
            "Belum ada akun PENS_ACCOUNT_<N>_EMAIL/PASSWORD yang dikonfigurasi di server."
                .to_string(),
        );
        let _ = state.db.update_meta(
            None,
            &config.logbook_year,
            &config.logbook_semester,
            true,
            &warnings,
        );
        return true;
    }

    // Sinkronkan setiap akun secara paralel dengan sesi/cookie jar terisolasi.
    let outcomes: Vec<AccountSyncOutcome> = thread::scope(|scope| {
        let handles: Vec<_> = config
            .accounts
            .iter()
            .map(|account| scope.spawn(move || sync_single_account(state, account, force_full)))
            .collect();
        handles
            .into_iter()
            .map(|h| {
                h.join().unwrap_or_else(|_| AccountSyncOutcome {
                    any_success: false,
                    partial: true,
                    warnings: vec!["Thread sinkronisasi berhenti karena error internal.".to_string()],
                })
            })
            .collect()
    });

    for outcome in outcomes {
        if outcome.any_success {
            any_success = true;
        }
        if outcome.partial {
            partial = true;
        }
        warnings.extend(outcome.warnings);
    }

    let ts = any_success.then(now_rfc3339);
    if let Err(err) = state.db.update_meta(
        ts.as_deref(),
        &config.logbook_year,
        &config.logbook_semester,
        partial,
        &warnings,
    ) {
        eprintln!("[SYNC] Gagal memperbarui metadata sync: {err}");
    }
    true
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                    out.push((hi << 4) | lo);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn parse_query_string(raw: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for pair in raw.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = match pair.split_once('=') {
            Some((k, v)) => (k, v),
            None => (pair, ""),
        };
        map.insert(percent_decode(k), percent_decode(v));
    }
    map
}

fn parse_http_request(raw: &[u8]) -> Option<HttpRequest> {
    let text = std::str::from_utf8(raw).ok()?;
    let mut lines = text.split("\r\n");
    let request_line = lines.next()?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next()?.to_ascii_uppercase();
    let target = parts.next()?;
    let (raw_path, raw_query) = match target.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (target, None),
    };
    let path = percent_decode(raw_path);
    let query = raw_query.map(parse_query_string).unwrap_or_default();

    let mut headers = BTreeMap::new();
    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }

    Some(HttpRequest {
        method,
        path,
        query,
        headers,
    })
}

fn apply_etag(req: &HttpRequest, resp: HttpResponse) -> HttpResponse {
    if resp.status == 200 {
        if let (Some(inm), Some(etag)) = (req.headers.get("if-none-match"), resp.etag.as_deref()) {
            if etag_matches(inm, etag) {
                return HttpResponse::not_modified(etag.to_string());
            }
        }
    }
    resp
}

fn handle_request(state: &AppState, req: &HttpRequest) -> HttpResponse {
    let is_head = req.method == "HEAD";
    let method = if is_head { "GET" } else { req.method.as_str() };
    let path = req.path.trim_end_matches('/');
    let path = if path.is_empty() { "/" } else { path };

    if method == "OPTIONS" {
        let allow = if path == "/api/v1/admin/sync" {
            "POST, OPTIONS"
        } else {
            "GET, HEAD, OPTIONS"
        };
        return HttpResponse::no_content(allow);
    }

    let mut resp = match (method, path) {
        ("GET", "/api/v1/health") => match state.db.get_health() {
            Ok(health) => HttpResponse::json(200, "OK", &health),
            Err(err) => {
                eprintln!("[API] Health error: {err}");
                HttpResponse::json_error(
                    500,
                    "Internal Server Error",
                    "INTERNAL",
                    "Gagal membaca status database.",
                    true,
                )
            }
        },
        ("GET", "/api/v1/monitoring/overview") => {
            let q = req.query.get("q").map(String::as_str);
            let recent_limit = req
                .query
                .get("recent_limit")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(5)
                .clamp(1, 20);
            match state.db.get_overview(
                q,
                recent_limit,
                &state.config.logbook_year,
                &state.config.logbook_semester,
            ) {
                Ok(overview) => apply_etag(req, HttpResponse::json_stable_etag(200, "OK", &overview)),
                Err(err) => {
                    eprintln!("[API] Overview error: {err}");
                    HttpResponse::json_error(
                        500,
                        "Internal Server Error",
                        "INTERNAL",
                        "Gagal memuat ringkasan monitoring.",
                        true,
                    )
                }
            }
        }
        ("GET", "/api/v1/monitoring/announcements") => {
            let limit = req
                .query
                .get("limit")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(50)
                .clamp(1, 100);
            match (
                state.db.read_announcements(limit),
                state
                    .db
                    .read_meta(&state.config.logbook_year, &state.config.logbook_semester),
            ) {
                (Ok(items), Ok(meta)) => apply_etag(
                    req,
                    HttpResponse::json_stable_etag(
                        200,
                        "OK",
                        &MonitoringAnnouncementsResponse { items, meta },
                    ),
                ),
                (Err(err), _) | (_, Err(err)) => {
                    eprintln!("[API] Announcements error: {err}");
                    HttpResponse::json_error(
                        500,
                        "Internal Server Error",
                        "INTERNAL",
                        "Gagal memuat pengumuman.",
                        true,
                    )
                }
            }
        }
        ("GET", p) if p.starts_with("/api/v1/monitoring/students/") && p.ends_with("/logbooks") => {
            let inner = &p["/api/v1/monitoring/students/".len()..p.len() - "/logbooks".len()];
            if !is_valid_nrp(inner) {
                HttpResponse::json_error(
                    400,
                    "Bad Request",
                    "INVALID_NRP",
                    "Parameter NRP tidak valid.",
                    false,
                )
            } else {
                let minggu = match req.query.get("minggu").map(String::as_str) {
                    None | Some("") => None,
                    Some(raw) => match raw.parse::<u32>() {
                        Ok(w) if (1..=24).contains(&w) => Some(w),
                        _ => {
                            return HttpResponse::json_error(
                                400,
                                "Bad Request",
                                "INVALID_WEEK",
                                "Parameter minggu harus berada pada rentang 1–24.",
                                false,
                            );
                        }
                    },
                };
                let q = req.query.get("q").map(String::as_str);
                let page = req
                    .query
                    .get("page")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(1)
                    .max(1);
                let limit = req
                    .query
                    .get("limit")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(100)
                    .clamp(1, 200);
                let sort_asc = req
                    .query
                    .get("sort")
                    .is_some_and(|v| v.eq_ignore_ascii_case("asc"));

                match state.db.get_student_logbooks(
                    inner,
                    minggu,
                    q,
                    page,
                    limit,
                    sort_asc,
                    &state.config.logbook_year,
                    &state.config.logbook_semester,
                ) {
                    Ok(Some(payload)) => {
                        apply_etag(req, HttpResponse::json_stable_etag(200, "OK", &payload))
                    }
                    Ok(None) => HttpResponse::json_error(
                        404,
                        "Not Found",
                        "NOT_FOUND",
                        "Mahasiswa dengan NRP tersebut tidak ditemukan.",
                        false,
                    ),
                    Err(err) => {
                        eprintln!("[API] Student logbooks error: {err}");
                        HttpResponse::json_error(
                            500,
                            "Internal Server Error",
                            "INTERNAL",
                            "Gagal memuat riwayat logbook mahasiswa.",
                            true,
                        )
                    }
                }
            }
        }
        ("POST", "/api/v1/admin/sync") => {
            let Some(expected) = state.config.sync_token.as_deref() else {
                return HttpResponse::json_error(
                    403,
                    "Forbidden",
                    "SYNC_DISABLED",
                    "Endpoint sync manual belum diaktifkan di konfigurasi server.",
                    false,
                );
            };
            let provided = req
                .headers
                .get("authorization")
                .and_then(|v| v.strip_prefix("Bearer "))
                .map(str::trim)
                .unwrap_or("");
            if !constant_time_eq(provided.as_bytes(), expected.as_bytes()) {
                return HttpResponse::json_error(
                    401,
                    "Unauthorized",
                    "UNAUTHORIZED",
                    "Token sync tidak valid.",
                    false,
                );
            }
            let force_full = req
                .query
                .get("full")
                .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
            let state_clone = state.clone();
            if state.syncing.load(Ordering::SeqCst) {
                HttpResponse::json(
                    202,
                    "Accepted",
                    &serde_json::json!({ "status": "already_running" }),
                )
            } else {
                thread::spawn(move || {
                    let _ = run_sync_once(&state_clone, force_full);
                });
                HttpResponse::json(
                    202,
                    "Accepted",
                    &serde_json::json!({ "status": "started", "full": force_full }),
                )
            }
        }
        (m, p) if m != "GET" && (p.starts_with("/api/v1/monitoring/") || p == "/api/v1/health") => {
            let mut r = HttpResponse::json_error(
                405,
                "Method Not Allowed",
                "METHOD_NOT_ALLOWED",
                "Endpoint Monitoring Cepat bersifat read-only.",
                false,
            );
            r.allow = Some("GET, HEAD, OPTIONS");
            r
        }
        _ => HttpResponse::json_error(
            404,
            "Not Found",
            "NOT_FOUND",
            "Endpoint tidak ditemukan.",
            false,
        ),
    };

    if is_head {
        resp.body.clear();
    }
    resp
}

fn write_http_response(stream: &mut TcpStream, resp: &HttpResponse) {
    let mut header = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nConnection: close\r\n",
        resp.status,
        resp.reason,
        resp.content_type,
        resp.body.len()
    );
    if let Some(etag) = &resp.etag {
        header.push_str(&format!("ETag: {etag}\r\n"));
    }
    if let Some(allow) = resp.allow {
        header.push_str(&format!("Allow: {allow}\r\n"));
    }
    header.push_str("X-Content-Type-Options: nosniff\r\n\r\n");

    let _ = stream.write_all(header.as_bytes());
    if !resp.body.is_empty() {
        let _ = stream.write_all(&resp.body);
    }
    let _ = stream.flush();
}

fn read_http_head(stream: &mut TcpStream) -> Option<Vec<u8>> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => return None,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    buf.truncate(pos + 4);
                    return Some(buf);
                }
                if buf.len() > MAX_HEADER_BYTES || buf.len() > MAX_BODY_BYTES {
                    return None;
                }
            }
            Err(_) => return None,
        }
    }
}

fn handle_client(state: &AppState, mut stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));

    let Some(raw) = read_http_head(&mut stream) else {
        let resp = HttpResponse::json_error(
            400,
            "Bad Request",
            "BAD_REQUEST",
            "Request HTTP tidak valid.",
            false,
        );
        write_http_response(&mut stream, &resp);
        return;
    };

    let Some(req) = parse_http_request(&raw) else {
        let resp = HttpResponse::json_error(
            400,
            "Bad Request",
            "BAD_REQUEST",
            "Header HTTP tidak dapat dibaca.",
            false,
        );
        write_http_response(&mut stream, &resp);
        return;
    };

    let resp = handle_request(state, &req);
    write_http_response(&mut stream, &resp);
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

    // Sinkronisasi dijalankan di background agar server langsung responsif.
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
                thread::spawn(move || handle_client(&st, stream));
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

    fn sample_row(portal_id: &str, minggu: u32, tanggal: &str, kegiatan: &str) -> PreparedLogbookRow {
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
            tahun_akademik: "2026".to_string(),
            semester: "2".to_string(),
        }
    }

    #[test]
    fn loads_numbered_accounts_sorted_and_warns_on_incomplete() {
        let vars = vec![
            ("PENS_ACCOUNT_10_EMAIL".to_string(), "ten@pens.ac.id".to_string()),
            ("PENS_ACCOUNT_10_PASSWORD".to_string(), "pw10".to_string()),
            ("PENS_ACCOUNT_2_EMAIL".to_string(), "two@pens.ac.id".to_string()),
            ("PENS_ACCOUNT_2_PASSWORD".to_string(), "pw2".to_string()),
            ("PENS_ACCOUNT_1_EMAIL".to_string(), "one@pens.ac.id".to_string()),
            ("PENS_ACCOUNT_1_PASSWORD".to_string(), "pw1".to_string()),
            ("PENS_ACCOUNT_3_EMAIL".to_string(), "only-email@pens.ac.id".to_string()),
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

        let req = parse_http_request(b"GET /api/v1/monitoring/overview HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
        let resp = handle_request(&state, &req);
        assert_eq!(resp.status, 200);
        let overview: MonitoringOverviewResponse = serde_json::from_slice(&resp.body).unwrap();
        assert_eq!(
            overview.students.iter().map(|s| s.nrp.as_str()).collect::<Vec<_>>(),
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

        // Sync ulang minggu 1 saja -> minggu 2 tidak boleh terhapus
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

        let req_post = parse_http_request(
            b"POST /api/v1/monitoring/overview HTTP/1.1\r\n\r\n",
        )
        .unwrap();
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
    fn prepare_portal_row_hides_raw_file_urls_as_booleans() {
        let entry = PortalLogbookEntry {
            portal_id: Some("12345".to_string()),
            tanggal: Some("28-DEC-26".to_string()),
            jam_mulai: Some("8:00".to_string()),
            jam_selesai: Some("17:00".to_string()),
            kegiatan: Some("Uji coba".to_string()),
            mata_kuliah: Some("Basis Data".to_string()),
            file_progres: Some("https://online.mis.pens.ac.id/lihat_file_progres.php?nokplogbook=12345".to_string()),
            file_foto: None,
            ..Default::default()
        };
        let row = prepare_portal_row(entry, 1, "2026", "2").unwrap();
        assert_eq!(row.tanggal, "2026-12-28");
        assert_eq!(row.jam_mulai, "08:00");
        assert!(row.has_file_progres);
        assert!(!row.has_file_foto);
        assert_eq!(row.dedup_key, "portal:12345");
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

        // Threshold 2 minggu kosong berturut-turut:
        // Libur 1 minggu (minggu 2 kosong) belum berhenti.
        assert!(!should_early_stop(2, 1, 1, EARLY_STOP_EMPTY_WEEKS));
        // Brand-new (cache 0) berhenti di minggu 2 bila minggu 1 & 2 kosong.
        assert!(should_early_stop(2, 0, 2, EARLY_STOP_EMPTY_WEEKS));
        // Saat di minggu 15, berhenti di minggu 17 bila minggu 16 & 17 kosong.
        assert!(!should_early_stop(16, 15, 1, EARLY_STOP_EMPTY_WEEKS));
        assert!(should_early_stop(17, 15, 2, EARLY_STOP_EMPTY_WEEKS));
    }

    #[test]
    fn upsert_student_week_persists_incrementally_and_updates_cursor() {
        let (state, path) = temp_state();
        state
            .db
            .ensure_student_header("3224600033", "Mahasiswa Satu", "2026", "2")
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

        // Replace week 15 saja, week 1 tetap utuh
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
