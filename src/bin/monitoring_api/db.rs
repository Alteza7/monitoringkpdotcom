use anyhow::{Context, Result};
use chrono::Utc;
use monitoringkpdotcom::core::monitoring_types::{
    HealthResponse, MonitoringAnnouncement, MonitoringLogbookEntry, MonitoringOverviewResponse,
    MonitoringPagination, MonitoringRecentEntry, MonitoringStudentLogbooksResponse,
    MonitoringStudentSummary, MonitoringSyncMeta,
};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct CentralDb {
    path: PathBuf,
}

pub struct PreparedLogbookRow {
    pub portal_id: Option<String>,
    pub dedup_key: String,
    pub minggu: u32,
    pub tanggal: String,
    pub jam_mulai: String,
    pub jam_selesai: String,
    pub kegiatan: String,
    pub mata_kuliah: String,
    pub sesuai_kuliah: bool,
    pub has_file_progres: bool,
    pub has_file_foto: bool,
    pub file_progres_url: Option<String>,
    pub file_foto_url: Option<String>,
    pub tahun_akademik: String,
    pub semester: String,
}

impl CentralDb {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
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
                 sync_account_index INTEGER,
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
                 file_progres_url TEXT,
                 file_foto_url TEXT,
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
        db.ensure_student_column("sync_account_index", "INTEGER")?;
        let added_progres_url = db.ensure_logbook_column("file_progres_url", "TEXT")?;
        let added_foto_url = db.ensure_logbook_column("file_foto_url", "TEXT")?;
        if added_progres_url || added_foto_url {
            db.connection()?.execute(
                "UPDATE monitoring_students SET last_full_sync_at = NULL",
                [],
            )?;
        }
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

    fn ensure_logbook_column(&self, column: &str, sql_type: &str) -> Result<bool> {
        let conn = self.connection()?;
        let mut stmt = conn.prepare("PRAGMA table_info(monitoring_logbooks)")?;
        let exists = stmt
            .query_map([], |r| r.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .iter()
            .any(|name| name == column);
        if !exists {
            conn.execute(
                &format!("ALTER TABLE monitoring_logbooks ADD COLUMN {column} {sql_type}"),
                [],
            )?;
        }
        Ok(!exists)
    }

    fn connection(&self) -> Result<Connection> {
        let conn = Connection::open(&self.path)
            .with_context(|| format!("Gagal membuka database: {}", self.path.display()))?;
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")?;
        Ok(conn)
    }

    pub fn ensure_meta_defaults(&self, academic_year: &str, semester: &str) -> Result<()> {
        let conn = self.connection()?;
        conn.execute(
            "INSERT OR IGNORE INTO monitoring_sync_meta(id, last_synced_at, academic_year, semester, partial, warnings_json)
             VALUES (1, NULL, ?1, ?2, 0, '[]')",
            params![academic_year, semester],
        )?;
        Ok(())
    }

    pub fn update_meta(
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

    pub fn student_sync_cursor(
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

    pub fn ensure_student_header(
        &self,
        nrp: &str,
        nama: &str,
        tahun_akademik: &str,
        semester: &str,
        account_index: usize,
    ) -> Result<()> {
        let conn = self.connection()?;
        let now = now_rfc3339();
        conn.execute(
            "INSERT INTO monitoring_students(nrp, nama, tahun_akademik, semester, last_synced_at, sync_account_index, sync_state, sync_error, updated_at)
             VALUES (?1, ?2, ?3, ?4, NULL, ?5, 'pending', NULL, ?6)
             ON CONFLICT(nrp) DO UPDATE SET
                 nama = excluded.nama,
                 tahun_akademik = excluded.tahun_akademik,
                 semester = excluded.semester,
                 sync_account_index = excluded.sync_account_index,
                 updated_at = excluded.updated_at",
            params![nrp, nama, tahun_akademik, semester, account_index as i64, now],
        )?;
        Ok(())
    }

    pub fn upsert_student_week(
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
                     file_progres_url, file_foto_url, tahun_akademik, semester, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)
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
                     file_progres_url = excluded.file_progres_url,
                     file_foto_url = excluded.file_foto_url,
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
                    entry.file_progres_url,
                    entry.file_foto_url,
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

    pub fn logbook_attachment(
        &self,
        nrp: &str,
        logbook_id: i64,
        kind: &str,
    ) -> Result<Option<(String, usize)>> {
        let column = match kind {
            "buku-kp" => "file_progres_url",
            "foto" => "file_foto_url",
            _ => return Ok(None),
        };
        let conn = self.connection()?;
        let sql = format!(
            "SELECT l.{column}, s.sync_account_index
             FROM monitoring_logbooks l
             JOIN monitoring_students s ON s.nrp = l.nrp
             WHERE l.nrp = ?1 AND l.id = ?2"
        );
        conn.query_row(&sql, params![nrp, logbook_id], |r| {
            Ok((r.get::<_, Option<String>>(0)?, r.get::<_, Option<i64>>(1)?))
        })
        .optional()?
        .and_then(|(url, index)| Some((url?, index?)))
        .map(|(url, index)| Ok((url, index.max(0) as usize)))
        .transpose()
    }

    pub fn finalize_student_sync(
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
    pub fn upsert_student_sync_success(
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
                    tx.execute(
                        "DELETE FROM monitoring_logbooks WHERE id = ?1",
                        params![row_id],
                    )?;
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

    pub fn read_meta(
        &self,
        default_year: &str,
        default_semester: &str,
    ) -> Result<MonitoringSyncMeta> {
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
        let (last_synced_at, academic_year, semester, partial, warnings_json) =
            row.unwrap_or_else(|| {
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

    pub fn get_health(&self) -> Result<HealthResponse> {
        let conn = self.connection()?;
        let students: usize =
            conn.query_row("SELECT COUNT(*) FROM monitoring_students", [], |r| {
                r.get::<_, i64>(0)
            })? as usize;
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

    pub fn get_overview(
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

    pub fn read_announcements(&self, limit: usize) -> Result<Vec<MonitoringAnnouncement>> {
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
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(Into::into)
    }

    pub fn get_student_logbooks(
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

pub fn now_rfc3339() -> String {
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
