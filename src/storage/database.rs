use crate::core::models::{LogbookEntry, LogbookStatus, LogbookSyncStatus};
use anyhow::{Context, Result};
use chrono::Utc;
use rusqlite::{Connection, params};
use std::path::{Path, PathBuf};

pub const DEFAULT_DB_PATH: &str = "data/monitoring_kp.sqlite3";

pub struct LogbookDatabase {
    path: PathBuf,
}

impl LogbookDatabase {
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
            "PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;

             CREATE TABLE IF NOT EXISTS users (
                 username TEXT PRIMARY KEY,
                 display_name TEXT NOT NULL,
                 role TEXT NOT NULL,
                 aktif INTEGER NOT NULL DEFAULT 1,
                 created_at TEXT NOT NULL,
                 updated_at TEXT NOT NULL
             );

             CREATE TABLE IF NOT EXISTS students (
                 nrp TEXT PRIMARY KEY,
                 nama TEXT NOT NULL,
                 created_at TEXT NOT NULL,
                 updated_at TEXT NOT NULL
             );

             CREATE TABLE IF NOT EXISTS logbooks (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 student_nrp TEXT NOT NULL,
                 portal_id TEXT,
                 minggu INTEGER NOT NULL,
                 tanggal TEXT NOT NULL,
                 jam_mulai TEXT NOT NULL,
                 jam_selesai TEXT NOT NULL,
                 kegiatan TEXT NOT NULL CHECK(length(kegiatan) <= 4000),
                 sesuai_matkul INTEGER NOT NULL DEFAULT 0,
                 matkul_terkait TEXT NOT NULL DEFAULT '',
                 pernyataan_kebenaran INTEGER NOT NULL DEFAULT 0,
                 status_simpan TEXT NOT NULL,
                 file_progres TEXT,
                 file_foto TEXT,
                 sync_status TEXT NOT NULL DEFAULT 'LocalCreated',
                 created_at TEXT NOT NULL,
                 updated_at TEXT NOT NULL,
                 FOREIGN KEY(student_nrp) REFERENCES students(nrp) ON UPDATE CASCADE ON DELETE CASCADE
             );

             CREATE INDEX IF NOT EXISTS idx_logbooks_student_tanggal ON logbooks(student_nrp, tanggal);
             CREATE INDEX IF NOT EXISTS idx_logbooks_student_minggu ON logbooks(student_nrp, minggu);",
        ).context("Gagal menjalankan migrasi SQLite")?;
        db.ensure_logbook_portal_id_column()?;
        db.connection()?.execute_batch(
            "CREATE UNIQUE INDEX IF NOT EXISTS idx_logbooks_student_portal_id
             ON logbooks(student_nrp, portal_id) WHERE portal_id IS NOT NULL;",
        )?;
        db.ensure_local_users()?;
        Ok(db)
    }

    fn ensure_logbook_portal_id_column(&self) -> Result<()> {
        let conn = self.connection()?;
        let mut stmt = conn.prepare("PRAGMA table_info(logbooks)")?;
        let columns = stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if !columns.iter().any(|column| column == "portal_id") {
            conn.execute("ALTER TABLE logbooks ADD COLUMN portal_id TEXT", [])?;
        }
        Ok(())
    }

    fn connection(&self) -> Result<Connection> {
        let conn = Connection::open(&self.path)
            .with_context(|| format!("Gagal membuka database SQLite: {}", self.path.display()))?;
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")
            .context("Gagal mengaktifkan pengaturan SQLite")?;
        Ok(conn)
    }

    pub fn ensure_student(&self, nrp: &str, nama: &str) -> Result<()> {
        let conn = self.connection()?;
        let now = Utc::now().format("%Y-%m-%d %H:%M:%S").to_string();
        conn.execute(
            "INSERT INTO students(nrp, nama, created_at, updated_at) VALUES (?1, ?2, ?3, ?3)
             ON CONFLICT(nrp) DO UPDATE SET nama=excluded.nama, updated_at=excluded.updated_at",
            params![nrp, nama, now],
        )?;
        Ok(())
    }

    pub fn list_by_student(&self, nrp: &str) -> Result<Vec<LogbookEntry>> {
        let conn = self.connection()?;
        let mut stmt = conn.prepare(
            "SELECT id, minggu, tanggal, jam_mulai, jam_selesai, kegiatan,
                    sesuai_matkul, matkul_terkait, pernyataan_kebenaran,
                    status_simpan, file_progres, file_foto, sync_status,
                    created_at, updated_at, portal_id
             FROM logbooks WHERE student_nrp=?1
             ORDER BY tanggal DESC, jam_mulai DESC, id DESC",
        )?;
        let rows = stmt.query_map(params![nrp], row_to_entry)?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(Into::into)
    }

    pub fn search_by_student(&self, nrp: &str, query: &str) -> Result<Vec<LogbookEntry>> {
        let conn = self.connection()?;
        let pattern = format!("%{}%", query.trim());
        let mut stmt = conn.prepare(
            "SELECT id, minggu, tanggal, jam_mulai, jam_selesai, kegiatan,
                    sesuai_matkul, matkul_terkait, pernyataan_kebenaran,
                    status_simpan, file_progres, file_foto, sync_status,
                    created_at, updated_at, portal_id
             FROM logbooks
             WHERE student_nrp=?1 AND (
                 kegiatan LIKE ?2 ESCAPE '\\' OR matkul_terkait LIKE ?2 ESCAPE '\\'
                 OR tanggal LIKE ?2 ESCAPE '\\'
             )
             ORDER BY tanggal DESC, jam_mulai DESC, id DESC",
        )?;
        let rows = stmt.query_map(params![nrp, pattern], row_to_entry)?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(Into::into)
    }

    pub fn create(&self, nrp: &str, mut entry: LogbookEntry) -> Result<u64> {
        validate_entry(&entry)?;
        let conn = self.connection()?;
        let now = Utc::now().format("%Y-%m-%d %H:%M:%S").to_string();
        entry.created_at = now.clone();
        entry.updated_at = now;

        conn.execute(
            "INSERT INTO logbooks(
                     student_nrp, portal_id, minggu, tanggal, jam_mulai, jam_selesai, kegiatan,
                sesuai_matkul, matkul_terkait, pernyataan_kebenaran, status_simpan,
                file_progres, file_foto, sync_status, created_at, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?15)",
            params![
                nrp,
                entry.portal_id,
                entry.minggu,
                entry.tanggal,
                entry.jam_mulai,
                entry.jam_selesai,
                entry.kegiatan,
                entry.sesuai_matkul as i64,
                entry.matkul_terkait,
                entry.pernyataan_kebenaran as i64,
                status_to_db(entry.status_simpan),
                entry.file_progres,
                entry.file_foto,
                entry.sync_status.as_db_str(),
                entry.created_at,
            ],
        )?;
        Ok(conn.last_insert_rowid() as u64)
    }

    pub fn update(&self, nrp: &str, mut entry: LogbookEntry) -> Result<()> {
        validate_entry(&entry)?;
        let conn = self.connection()?;
        let now = Utc::now().format("%Y-%m-%d %H:%M:%S").to_string();
        entry.updated_at = now.clone();
        let changed = conn.execute(
            "UPDATE logbooks SET minggu=?1, tanggal=?2, jam_mulai=?3, jam_selesai=?4,
                kegiatan=?5, sesuai_matkul=?6, matkul_terkait=?7,
                pernyataan_kebenaran=?8, status_simpan=?9, file_progres=?10,
                     file_foto=?11, sync_status=?12, updated_at=?13, portal_id=?14
                 WHERE id=?15 AND student_nrp=?16",
            params![
                entry.minggu,
                entry.tanggal,
                entry.jam_mulai,
                entry.jam_selesai,
                entry.kegiatan,
                entry.sesuai_matkul as i64,
                entry.matkul_terkait,
                entry.pernyataan_kebenaran as i64,
                status_to_db(entry.status_simpan),
                entry.file_progres,
                entry.file_foto,
                entry.sync_status.as_db_str(),
                entry.updated_at,
                entry.portal_id,
                entry.id,
                nrp,
            ],
        )?;
        if changed == 0 {
            anyhow::bail!("Entri logbook tidak ditemukan atau bukan milik akun ini.");
        }
        Ok(())
    }

    /// Upsert a portal record without replacing a locally edited entry.
    /// Returns true when the incoming record conflicts with preserved local data.
    pub fn upsert_portal_entry(&self, nrp: &str, mut entry: LogbookEntry) -> Result<bool> {
        validate_entry(&entry)?;
        let conn = self.connection()?;
        let now = Utc::now().format("%Y-%m-%d %H:%M:%S").to_string();
        entry.sync_status = LogbookSyncStatus::PortalImported;
        entry.created_at = now.clone();
        entry.updated_at = now.clone();

        let existing_id = if let Some(portal_id) = entry.portal_id.as_deref() {
            conn.query_row(
                "SELECT id FROM logbooks WHERE student_nrp=?1 AND portal_id=?2",
                params![nrp, portal_id],
                |row| row.get::<_, i64>(0),
            )
            .ok()
        } else {
            None
        };

        if let Some(id) = existing_id {
            let existing = conn.query_row(
                "SELECT sync_status FROM logbooks WHERE id=?1 AND student_nrp=?2",
                params![id, nrp],
                |row| row.get::<_, String>(0),
            )?;
            if existing != LogbookSyncStatus::PortalImported.as_db_str() {
                conn.execute(
                    "UPDATE logbooks SET sync_status=?1, updated_at=?2 WHERE id=?3 AND student_nrp=?4",
                    params![LogbookSyncStatus::Conflict.as_db_str(), now, id, nrp],
                )?;
                return Ok(true);
            }
            entry.id = id as u64;
            entry.updated_at = now;
            conn.execute(
                "UPDATE logbooks SET minggu=?1, tanggal=?2, jam_mulai=?3, jam_selesai=?4,
                    kegiatan=?5, sesuai_matkul=?6, matkul_terkait=?7, pernyataan_kebenaran=?8,
                    status_simpan=?9, file_progres=?10, file_foto=?11, updated_at=?12
                 WHERE id=?13 AND student_nrp=?14",
                params![
                    entry.minggu,
                    entry.tanggal,
                    entry.jam_mulai,
                    entry.jam_selesai,
                    entry.kegiatan,
                    entry.sesuai_matkul as i64,
                    entry.matkul_terkait,
                    entry.pernyataan_kebenaran as i64,
                    status_to_db(entry.status_simpan),
                    entry.file_progres,
                    entry.file_foto,
                    entry.updated_at,
                    entry.id,
                    nrp,
                ],
            )?;
            return Ok(false);
        }

        let matching_local = conn
            .query_row(
                "SELECT id FROM logbooks WHERE student_nrp=?1 AND portal_id IS NULL
             AND tanggal=?2 AND jam_mulai=?3 AND jam_selesai=?4 AND kegiatan=?5 LIMIT 1",
                params![
                    nrp,
                    entry.tanggal,
                    entry.jam_mulai,
                    entry.jam_selesai,
                    entry.kegiatan
                ],
                |row| row.get::<_, i64>(0),
            )
            .ok();
        if let Some(id) = matching_local {
            if let Some(portal_id) = entry.portal_id {
                conn.execute(
                    "UPDATE logbooks SET portal_id=?1, sync_status=?2, file_progres=?3, file_foto=?4,
                        updated_at=?5 WHERE id=?6 AND student_nrp=?7",
                    params![portal_id, LogbookSyncStatus::Synced.as_db_str(), entry.file_progres,
                        entry.file_foto, now, id, nrp],
                )?;
            }
            return Ok(false);
        }

        conn.execute(
            "INSERT INTO logbooks(student_nrp, portal_id, minggu, tanggal, jam_mulai, jam_selesai,
                kegiatan, sesuai_matkul, matkul_terkait, pernyataan_kebenaran, status_simpan,
                file_progres, file_foto, sync_status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?15)",
            params![
                nrp,
                entry.portal_id,
                entry.minggu,
                entry.tanggal,
                entry.jam_mulai,
                entry.jam_selesai,
                entry.kegiatan,
                entry.sesuai_matkul as i64,
                entry.matkul_terkait,
                entry.pernyataan_kebenaran as i64,
                status_to_db(entry.status_simpan),
                entry.file_progres,
                entry.file_foto,
                LogbookSyncStatus::PortalImported.as_db_str(),
                now
            ],
        )?;
        Ok(false)
    }

    pub fn delete(&self, nrp: &str, id: u64) -> Result<()> {
        let conn = self.connection()?;
        let changed = conn.execute(
            "DELETE FROM logbooks WHERE id=?1 AND student_nrp=?2",
            params![id as i64, nrp],
        )?;
        if changed == 0 {
            anyhow::bail!("Entri logbook tidak ditemukan.");
        }
        Ok(())
    }

    pub fn ensure_local_users(&self) -> Result<()> {
        let conn = self.connection()?;
        let now = Utc::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let users = [
            ("admin", "Administrator", "Admin"),
            ("rasya", "Moch Rassya Ahyari Fadhil", "Mahasiswa"),
            ("aufa", "Aufa Muzaki Dipo Alam", "Mahasiswa"),
            ("pembimbing", "Pembimbing Lapangan", "Pembimbing"),
        ];

        for (username, display_name, role) in users {
            conn.execute(
                "INSERT INTO users(username, display_name, role, aktif, created_at, updated_at)
                 VALUES (?1, ?2, ?3, 1, ?4, ?4)
                 ON CONFLICT(username) DO UPDATE SET
                    display_name=excluded.display_name,
                    role=excluded.role,
                    aktif=1,
                    updated_at=excluded.updated_at",
                params![username, display_name, role, now],
            )?;
        }
        Ok(())
    }

    pub fn get_local_user(&self, username: &str) -> Result<Option<(String, String)>> {
        let conn = self.connection()?;
        let mut stmt =
            conn.prepare("SELECT display_name, role FROM users WHERE username=?1 AND aktif=1")?;
        let mut rows = stmt.query(params![username])?;
        if let Some(row) = rows.next()? {
            Ok(Some((row.get(0)?, row.get(1)?)))
        } else {
            Ok(None)
        }
    }
}

fn validate_entry(entry: &LogbookEntry) -> Result<()> {
    use crate::core::validation::{parse_hhmm, validate_logbook};

    let report = validate_logbook(entry);
    if !report.is_ok() {
        anyhow::bail!("{}", report.errors.join(" "));
    }

    if entry.tanggal.trim().is_empty() {
        anyhow::bail!("Tanggal wajib diisi.");
    }
    chrono::NaiveDate::parse_from_str(&entry.tanggal, "%Y-%m-%d")
        .context("Format tanggal harus YYYY-MM-DD.")?;

    let start = parse_hhmm(&entry.jam_mulai).context("Format jam mulai harus HH:MM.")?;
    let end = parse_hhmm(&entry.jam_selesai).context("Format jam selesai harus HH:MM.")?;
    if end <= start {
        anyhow::bail!("Jam selesai harus setelah jam mulai.");
    }

    let char_count = entry.kegiatan.chars().count();
    if char_count > 4000 {
        anyhow::bail!("Deskripsi kegiatan maksimal 4.000 karakter.");
    }
    Ok(())
}

fn status_to_db(status: LogbookStatus) -> &'static str {
    match status {
        LogbookStatus::Draf => "Draf",
        LogbookStatus::Tersimpan => "Tersimpan",
        LogbookStatus::PerluRevisi => "PerluRevisi",
        LogbookStatus::Terverifikasi => "Terverifikasi",
    }
}

fn status_from_db(status: &str) -> LogbookStatus {
    match status {
        "Draf" => LogbookStatus::Draf,
        "PerluRevisi" => LogbookStatus::PerluRevisi,
        "Terverifikasi" => LogbookStatus::Terverifikasi,
        _ => LogbookStatus::Tersimpan,
    }
}

fn row_to_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<LogbookEntry> {
    let id: i64 = row.get(0)?;
    let minggu: i64 = row.get(1)?;
    let sesuai: i64 = row.get(6)?;
    let pernyataan: i64 = row.get(8)?;
    let status: String = row.get(9)?;
    let sync: String = row.get(12)?;

    Ok(LogbookEntry {
        id: id as u64,
        portal_id: row.get(15)?,
        minggu: minggu as u32,
        tanggal: row.get(2)?,
        jam_mulai: row.get(3)?,
        jam_selesai: row.get(4)?,
        kegiatan: row.get(5)?,
        sesuai_matkul: sesuai != 0,
        matkul_terkait: row.get(7)?,
        pernyataan_kebenaran: pernyataan != 0,
        status_simpan: status_from_db(&status),
        file_progres: row.get(10)?,
        file_foto: row.get(11)?,
        sync_status: LogbookSyncStatus::from_db_str(&sync),
        created_at: row.get(13)?,
        updated_at: row.get(14)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::models::{LogbookStatus, LogbookSyncStatus};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_db() -> (LogbookDatabase, PathBuf) {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("monitoring_kp_test_{nanos}.sqlite3"));
        let db = LogbookDatabase::open(&path).unwrap();
        (db, path)
    }

    fn entry(kegiatan: &str) -> LogbookEntry {
        LogbookEntry {
            id: 0,
            portal_id: None,
            minggu: 1,
            tanggal: "2026-12-30".to_string(),
            jam_mulai: "08:00".to_string(),
            jam_selesai: "16:00".to_string(),
            kegiatan: kegiatan.to_string(),
            sesuai_matkul: true,
            matkul_terkait: "Basis Data".to_string(),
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
    fn sqlite_crud_search_and_delete() {
        let (db, path) = temp_db();
        db.ensure_student("3224600033", "Test Mahasiswa").unwrap();

        let id = db
            .create("3224600033", entry("Implementasi CRUD SQLite"))
            .unwrap();
        assert!(id > 0);
        assert_eq!(db.list_by_student("3224600033").unwrap().len(), 1);

        let mut updated = entry("Implementasi CRUD SQLite sudah diperbarui");
        updated.id = id;
        db.update("3224600033", updated).unwrap();

        let found = db.search_by_student("3224600033", "diperbarui").unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(
            found[0].kegiatan,
            "Implementasi CRUD SQLite sudah diperbarui"
        );

        db.delete("3224600033", id).unwrap();
        assert!(db.list_by_student("3224600033").unwrap().is_empty());

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn sqlite_rejects_invalid_time_and_empty_activity() {
        let (db, path) = temp_db();
        db.ensure_student("3224600043", "Test Mahasiswa Dua")
            .unwrap();

        let mut invalid = entry(" ");
        assert!(db.create("3224600043", invalid.clone()).is_err());

        invalid.kegiatan = "Kegiatan valid".to_string();
        invalid.jam_selesai = "07:00".to_string();
        assert!(db.create("3224600043", invalid).is_err());

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn local_users_have_expected_roles() {
        let (db, path) = temp_db();

        for (username, role) in [
            ("admin", "Admin"),
            ("rasya", "Mahasiswa"),
            ("aufa", "Mahasiswa"),
            ("pembimbing", "Pembimbing"),
        ] {
            let user = db.get_local_user(username).unwrap().unwrap();
            assert_eq!(user.1, role);
        }

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn portal_entry_upsert_is_idempotent_and_preserves_local_edit() {
        let (db, path) = temp_db();
        db.ensure_student("3224600033", "Test Mahasiswa Portal")
            .unwrap();

        let mut portal = entry("Aktivitas portal");
        portal.portal_id = Some("portal-123".to_string());
        portal.sync_status = LogbookSyncStatus::PortalImported;

        assert!(
            !db.upsert_portal_entry("3224600033", portal.clone())
                .unwrap()
        );
        assert!(
            !db.upsert_portal_entry("3224600033", portal.clone())
                .unwrap()
        );
        assert_eq!(db.list_by_student("3224600033").unwrap().len(), 1);

        let mut local = db.list_by_student("3224600033").unwrap().remove(0);
        local.kegiatan = "Aktivitas sudah diedit lokal".to_string();
        local.sync_status = LogbookSyncStatus::Synced;
        db.update("3224600033", local).unwrap();

        assert!(db.upsert_portal_entry("3224600033", portal).unwrap());
        let result = db.list_by_student("3224600033").unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].kegiatan, "Aktivitas sudah diedit lokal");

        let _ = std::fs::remove_file(path);
    }
}
