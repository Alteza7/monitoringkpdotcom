use crate::AppState;
use crate::db::{PreparedLogbookRow, now_rfc3339};
use chrono::Utc;
use monitoringkpdotcom::portal::{self, PortalError, PortalLogbookEntry};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

pub const WEEK_BATCH_SIZE: usize = 4;
pub const EARLY_STOP_EMPTY_WEEKS: u32 = 2;
pub const FULL_SYNC_EVERY_SECS: i64 = 6 * 3600;

#[derive(Clone)]
pub struct SyncAccount {
    pub index: usize,
    pub email: String,
    pub password: String,
}

struct AccountSyncOutcome {
    any_success: bool,
    partial: bool,
    warnings: Vec<String>,
}

pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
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

pub fn prepare_portal_row(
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
        .unwrap_or_else(|| {
            entry
                .mata_kuliah
                .as_deref()
                .is_some_and(|m| !m.trim().is_empty())
        });
    let mata_kuliah = entry.mata_kuliah.unwrap_or_default();
    let has_file_progres = entry
        .file_progres
        .as_deref()
        .is_some_and(|v| !v.trim().is_empty());
    let has_file_foto = entry
        .file_foto
        .as_deref()
        .is_some_and(|v| !v.trim().is_empty());
    let portal_id = entry
        .portal_id
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty());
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
        file_progres_url: entry.file_progres,
        file_foto_url: entry.file_foto,
        tahun_akademik: tahun.to_string(),
        semester: semester.to_string(),
    })
}

pub fn load_sync_accounts_from_iter<I>(vars: I) -> (Vec<SyncAccount>, Vec<String>)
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

pub fn should_full_sync(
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

pub fn compute_sync_start_week(cached_max_week: u32, full_sync: bool) -> u32 {
    if full_sync || cached_max_week == 0 {
        1
    } else {
        cached_max_week.saturating_sub(1).max(1)
    }
}

pub fn should_early_stop(
    week: u32,
    highest_known_week: u32,
    consecutive_empty: u32,
    threshold: u32,
) -> bool {
    consecutive_empty >= threshold && week >= highest_known_week.saturating_add(threshold)
}

fn sync_single_account(
    state: &AppState,
    account: &SyncAccount,
    force_full: bool,
) -> AccountSyncOutcome {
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
        account.index,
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

        let mut ordered = runtime.block_on(async {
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
                    account_warnings.push(format!(
                        "Gagal mengambil minggu {week} untuk PENS_ACCOUNT_{}: {err}",
                        account.index
                    ));
                    println!("[SYNC] NRP {nrp} | minggu {week} gagal: {err}");
                }
            }

            if should_early_stop(
                week,
                highest_known_week,
                consecutive_empty,
                EARLY_STOP_EMPTY_WEEKS,
            ) {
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
        let msg = format!(
            "Gagal finalisasi sync PENS_ACCOUNT_{}: {err}",
            account.index
        );
        eprintln!("[SYNC] {msg}");
        account_warnings.push(msg);
        return AccountSyncOutcome {
            any_success: false,
            partial: true,
            warnings: account_warnings,
        };
    }

    println!(
        "[SYNC] OK PENS_ACCOUNT_{} -> NRP {nrp} ({mode_label}, {weeks_checked} minggu dicek, {total_entries_fetched} entri)",
        account.index
    );
    AccountSyncOutcome {
        any_success: true,
        partial,
        warnings: account_warnings,
    }
}

pub fn run_sync_once(state: &AppState, force_full: bool) -> bool {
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
                    warnings: vec![
                        "Thread sinkronisasi berhenti karena error internal.".to_string(),
                    ],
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
