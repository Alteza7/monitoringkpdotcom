use crate::portal::http::{
    ensure_portal_response, send_manual, send_manual_multipart, send_manual_with_referer,
};
use crate::portal::parser::{
    configured_logbook_term, extract_js_alerts, normalize_whitespace, parse_form_context,
    parse_logbook_html, sanitize_portal_filename,
};
use crate::portal::types::{
    DASHBOARD_URL, LOGBOOK_URL, LOGBOOK_WEEK_URL, LogbookTerm, PortalDeleteParams, PortalError,
    PortalFormContext, PortalLogbookEntry, PortalLogbookPage, PortalLogbookSubmission,
    PortalUploadKind, StudentIdentity,
};
use reqwest::{Client, Method, Url};
use scraper::Selector;

pub async fn fetch_student_identity(client: &Client) -> Result<StudentIdentity, PortalError> {
    let dashboard_url =
        Url::parse(DASHBOARD_URL).map_err(|e| PortalError::Parsing(e.to_string()))?;
    let (status, final_url, html) = send_manual(client, Method::GET, dashboard_url, None).await?;
    let dashboard = ensure_portal_response(status, &final_url, &html)?;

    let mut identity = StudentIdentity::default();
    let a_sel = Selector::parse("a[href]")
        .map_err(|_| PortalError::Parsing("Selector link tidak valid".to_string()))?;
    for link in dashboard.select(&a_sel) {
        let text = normalize_whitespace(&link.text().collect::<String>());
        if let Some(start) = text.find("USER :") {
            let user = text[start + "USER :".len()..].trim();
            if let (Some(open), Some(close)) = (user.rfind('('), user.rfind(')')) {
                if open < close {
                    let nrp = normalize_whitespace(&user[open + 1..close]);
                    let name = normalize_whitespace(&user[..open]);
                    identity.nrp = (!nrp.is_empty()).then_some(nrp);
                    identity.nama = (!name.is_empty()).then_some(name);
                }
            }
        }
    }

    let entry_url = Url::parse(LOGBOOK_URL).map_err(|e| PortalError::Parsing(e.to_string()))?;
    let (status, final_url, html) = send_manual(client, Method::GET, entry_url, None).await?;
    let entry = ensure_portal_response(status, &final_url, &html)?;

    let tr_sel = Selector::parse("tr")
        .map_err(|_| PortalError::Parsing("Selector tr tidak valid".to_string()))?;
    let cell_sel = Selector::parse("th, td")
        .map_err(|_| PortalError::Parsing("Selector sel tidak valid".to_string()))?;
    for tr in entry.select(&tr_sel) {
        let cells: Vec<String> = tr
            .select(&cell_sel)
            .map(|c| normalize_whitespace(&c.text().collect::<String>()))
            .filter(|t| !t.is_empty())
            .collect();
        if cells.is_empty() {
            continue;
        }
        let lower = cells[0].to_ascii_lowercase();
        if lower.contains("tahun ajaran") || lower.contains("tahun akademik") {
            if let Some(value) = cells.last() {
                let value = normalize_whitespace(value);
                let after_colon = value.split(':').last().unwrap_or(&value).trim();
                if !after_colon.is_empty() && after_colon != "/1" {
                    identity.tahun_akademik = Some(after_colon.to_string());
                }
            }
        }
        if lower.starts_with("semester") {
            if let Some(value) = cells.last() {
                let value = normalize_whitespace(value);
                let after_colon = value.split(':').last().unwrap_or(&value).trim();
                if !after_colon.is_empty() {
                    identity.semester = Some(after_colon.to_string());
                }
            }
        }
    }

    if identity.nrp.is_none() && identity.nama.is_none() {
        return Err(PortalError::HtmlChanged(
            "identitas USER/NRP tidak ditemukan pada dashboard".to_string(),
        ));
    }
    Ok(identity)
}

pub async fn fetch_logbook_page(
    client: &Client,
    identity: &StudentIdentity,
    minggu: u32,
) -> Result<PortalLogbookPage, PortalError> {
    let term = configured_logbook_term();
    fetch_logbook_page_for_term(client, identity, minggu, &term.tahun, &term.semester).await
}

async fn fetch_logbook_page_for_term(
    client: &Client,
    identity: &StudentIdentity,
    minggu: u32,
    tahun: &str,
    semester: &str,
) -> Result<PortalLogbookPage, PortalError> {
    if !(1..=24).contains(&minggu) {
        return Err(PortalError::Parsing(
            "Minggu logbook harus berada pada rentang 1–24".to_string(),
        ));
    }

    let nrp = identity
        .nrp
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| PortalError::HtmlChanged("NRP akun PENS tidak ditemukan".to_string()))?;
    let (tahun, semester) = (tahun.trim(), semester.trim());
    if tahun.is_empty() || semester.is_empty() {
        return Err(PortalError::Parsing(
            "Tahun dan semester logbook wajib diisi".to_string(),
        ));
    }
    let sid = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64();
    let week_url = build_logbook_week_url(nrp, tahun, semester, minggu, &format!("{sid:.9}"))?;

    let (status, final_url, html) =
        send_manual_with_referer(client, Method::GET, week_url, None, Some(LOGBOOK_URL)).await?;
    let week_doc = ensure_portal_response(status, &final_url, &html)?;
    let form_context = parse_form_context(&week_doc);
    let mut entries = parse_logbook_html(&week_doc)?;
    for entry in &mut entries {
        entry.minggu = Some(minggu.to_string());
        entry.nrp = Some(nrp.to_string());
        entry.tahun_akademik = Some(tahun.to_string());
        entry.semester = Some(semester.to_string());
    }
    Ok(PortalLogbookPage {
        entries,
        form_context,
    })
}

pub async fn fetch_logbook_entries_for_term(
    client: &Client,
    identity: &StudentIdentity,
    minggu: u32,
    tahun: &str,
    semester: &str,
) -> Result<Vec<PortalLogbookEntry>, PortalError> {
    fetch_logbook_page_for_term(client, identity, minggu, tahun, semester)
        .await
        .map(|page| page.entries)
}

pub async fn fetch_logbook_entries(
    client: &Client,
    identity: &StudentIdentity,
    minggu: u32,
) -> Result<Vec<PortalLogbookEntry>, PortalError> {
    fetch_logbook_page(client, identity, minggu)
        .await
        .map(|page| page.entries)
}

pub(crate) fn build_logbook_submit_params(
    nrp: &str,
    term: &LogbookTerm,
    form_ctx: &PortalFormContext,
    sub: &PortalLogbookSubmission,
    sid: &str,
) -> Vec<(String, String)> {
    let sesuai = if sub.sesuai_kuliah { "1" } else { "2" };
    let matakuliah = if sub.sesuai_kuliah {
        sub.matakuliah_id.trim().to_string()
    } else {
        String::new()
    };
    vec![
        ("valnrpMahasiswa".to_string(), nrp.to_string()),
        ("valTahun".to_string(), term.tahun.clone()),
        ("valSemester".to_string(), term.semester.clone()),
        ("Simpan".to_string(), "1".to_string()),
        ("valMinggu".to_string(), sub.minggu.to_string()),
        ("tanggal".to_string(), sub.tanggal.trim().to_string()),
        ("jam_mulai".to_string(), sub.jam_mulai.trim().to_string()),
        (
            "jam_selesai".to_string(),
            sub.jam_selesai.trim().to_string(),
        ),
        ("kegiatan".to_string(), sub.kegiatan.trim().to_string()),
        ("sesuai_kuliah".to_string(), sesuai.to_string()),
        ("matakuliah".to_string(), matakuliah),
        ("kp_daftar".to_string(), form_ctx.kp_daftar.clone()),
        ("mahasiswa".to_string(), form_ctx.mahasiswa.clone()),
        (
            "Setuju".to_string(),
            if sub.setuju { "1" } else { "0" }.to_string(),
        ),
        ("sid".to_string(), sid.to_string()),
    ]
}

pub async fn submit_logbook_entry(
    client: &Client,
    identity: &StudentIdentity,
    form_ctx: &PortalFormContext,
    sub: &PortalLogbookSubmission,
) -> Result<(Vec<PortalLogbookEntry>, PortalFormContext, Vec<String>), PortalError> {
    if !(1..=24).contains(&sub.minggu) {
        return Err(PortalError::Parsing(
            "Minggu logbook harus berada pada rentang 1–24".to_string(),
        ));
    }
    if !sub.setuju {
        return Err(PortalError::Parsing(
            "Pernyataan kebenaran wajib dicentang.".to_string(),
        ));
    }
    if sub.kegiatan.trim().is_empty() {
        return Err(PortalError::Parsing("Kegiatan wajib diisi.".to_string()));
    }
    if sub.sesuai_kuliah && sub.matakuliah_id.trim().is_empty() {
        return Err(PortalError::Parsing(
            "Mata kuliah wajib dipilih jika memilih 'Ya'.".to_string(),
        ));
    }
    if form_ctx.kp_daftar.trim().is_empty() || form_ctx.mahasiswa.trim().is_empty() {
        return Err(PortalError::HtmlChanged(
            "ID kp_daftar atau mahasiswa belum tersedia. Silakan refresh logbook dari CAS."
                .to_string(),
        ));
    }

    let nrp = identity
        .nrp
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| PortalError::HtmlChanged("NRP akun PENS tidak ditemukan".to_string()))?;
    let term = configured_logbook_term();
    let sid = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64();
    let params = build_logbook_submit_params(nrp, &term, form_ctx, sub, &format!("{sid:.9}"));
    let url = Url::parse(LOGBOOK_WEEK_URL).map_err(|e| PortalError::Parsing(e.to_string()))?;

    let (status, final_url, html) =
        send_manual_with_referer(client, Method::POST, url, Some(params), Some(LOGBOOK_URL))
            .await?;
    let doc = ensure_portal_response(status, &final_url, &html)?;
    let alerts: Vec<String> = extract_js_alerts(&html)
        .into_iter()
        .filter(|msg| !msg.eq_ignore_ascii_case("Hapus Data Gagal"))
        .collect();

    let parsed_ctx = parse_form_context(&doc);
    let next_ctx = if parsed_ctx.kp_daftar.is_empty() && parsed_ctx.mahasiswa.is_empty() {
        form_ctx.clone()
    } else if parsed_ctx.courses.is_empty() {
        PortalFormContext {
            kp_daftar: if parsed_ctx.kp_daftar.is_empty() {
                form_ctx.kp_daftar.clone()
            } else {
                parsed_ctx.kp_daftar
            },
            mahasiswa: if parsed_ctx.mahasiswa.is_empty() {
                form_ctx.mahasiswa.clone()
            } else {
                parsed_ctx.mahasiswa
            },
            courses: form_ctx.courses.clone(),
            catatan: parsed_ctx.catatan,
        }
    } else {
        parsed_ctx
    };

    let mut entries = parse_logbook_html(&doc)?;
    for entry in &mut entries {
        entry.minggu = Some(sub.minggu.to_string());
        entry.nrp = Some(nrp.to_string());
        entry.tahun_akademik = Some(term.tahun.clone());
        entry.semester = Some(term.semester.clone());
    }

    Ok((entries, next_ctx, alerts))
}

pub(crate) fn build_multipart_body(
    boundary: &str,
    fields: &[(&str, &str)],
    file_field: &str,
    file_name: &str,
    mime_type: &str,
    file_bytes: &[u8],
) -> Vec<u8> {
    let mut body = Vec::with_capacity(file_bytes.len() + 1024);
    for (name, value) in fields {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").as_bytes(),
        );
    }
    let safe_name = sanitize_portal_filename(file_name);
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"{file_field}\"; filename=\"{safe_name}\"\r\nContent-Type: {mime_type}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(file_bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

pub fn validate_portal_upload(
    kind: PortalUploadKind,
    file_name: &str,
    size_bytes: usize,
) -> Result<(), PortalError> {
    let lower = file_name.trim().to_ascii_lowercase();
    if size_bytes == 0 {
        return Err(PortalError::Parsing("File kosong (0 byte).".to_string()));
    }
    match kind {
        PortalUploadKind::ProgresPdf => {
            if !lower.ends_with(".pdf") {
                return Err(PortalError::Parsing(
                    "File progres harus berformat PDF (.pdf).".to_string(),
                ));
            }
            if size_bytes > kind.max_bytes() {
                return Err(PortalError::Parsing(
                    "Ukuran file progres maksimal 1 MB.".to_string(),
                ));
            }
        }
        PortalUploadKind::FotoJpg => {
            if !(lower.ends_with(".jpg") || lower.ends_with(".jpeg")) {
                return Err(PortalError::Parsing(
                    "File foto harus berformat JPG/JPEG (.jpg/.jpeg).".to_string(),
                ));
            }
            if size_bytes > kind.max_bytes() {
                return Err(PortalError::Parsing(
                    "Ukuran foto maksimal 500 KB.".to_string(),
                ));
            }
        }
    }
    Ok(())
}

pub async fn upload_logbook_file(
    client: &Client,
    form_ctx: &PortalFormContext,
    minggu: u32,
    tanggal: &str,
    kind: PortalUploadKind,
    file_name: &str,
    file_bytes: Vec<u8>,
) -> Result<Vec<String>, PortalError> {
    validate_portal_upload(kind, file_name, file_bytes.len())?;
    if !(1..=24).contains(&minggu) {
        return Err(PortalError::Parsing(
            "Minggu logbook harus berada pada rentang 1–24".to_string(),
        ));
    }
    if form_ctx.kp_daftar.trim().is_empty() || form_ctx.mahasiswa.trim().is_empty() {
        return Err(PortalError::HtmlChanged(
            "ID kp_daftar atau mahasiswa belum tersedia. Silakan refresh logbook dari CAS."
                .to_string(),
        ));
    }

    let term = configured_logbook_term();
    let minggu_str = minggu.to_string();
    let fields: Vec<(&str, &str)> = vec![
        ("tahun", term.tahun.as_str()),
        ("cbSemester", term.semester.as_str()),
        ("minggu", minggu_str.as_str()),
        ("tanggal", tanggal.trim()),
        ("kp_daftar", form_ctx.kp_daftar.as_str()),
        ("mahasiswa", form_ctx.mahasiswa.as_str()),
        (kind.flag_name(), "1"),
    ];
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let boundary = format!("----monitoringkp-{stamp}");
    let body = build_multipart_body(
        &boundary,
        &fields,
        kind.field_name(),
        file_name,
        kind.mime_type(),
        &file_bytes,
    );
    let content_type = format!("multipart/form-data; boundary={boundary}");
    let url = Url::parse(LOGBOOK_URL).map_err(|e| PortalError::Parsing(e.to_string()))?;

    let (status, final_url, html) =
        send_manual_multipart(client, url, content_type, body, LOGBOOK_URL).await?;
    ensure_portal_response(status, &final_url, &html)?;
    let alerts: Vec<String> = extract_js_alerts(&html)
        .into_iter()
        .filter(|msg| !msg.eq_ignore_ascii_case("Hapus Data Gagal"))
        .collect();
    Ok(alerts)
}

pub(crate) fn build_logbook_week_url(
    nrp: &str,
    tahun: &str,
    semester: &str,
    minggu: u32,
    sid: &str,
) -> Result<Url, PortalError> {
    let mut url = Url::parse(LOGBOOK_WEEK_URL).map_err(|e| PortalError::Parsing(e.to_string()))?;
    url.query_pairs_mut()
        .append_pair("valnrpMahasiswa", nrp)
        .append_pair("valTahun", tahun)
        .append_pair("valSemester", semester)
        .append_pair("valMinggu", &minggu.to_string())
        .append_pair("sid", sid);
    Ok(url)
}

pub(crate) fn build_logbook_delete_url(
    nrp: &str,
    tahun: &str,
    semester: &str,
    minggu: &str,
    nokplogbook: &str,
    sid: &str,
) -> Result<Url, PortalError> {
    let mut url = Url::parse(LOGBOOK_WEEK_URL).map_err(|e| PortalError::Parsing(e.to_string()))?;
    url.query_pairs_mut()
        .append_pair("valnrpMahasiswa", nrp)
        .append_pair("valTahun", tahun)
        .append_pair("valSemester", semester)
        .append_pair("valMinggu", minggu)
        .append_pair("nokplogbook", nokplogbook)
        .append_pair("Hapus", "1")
        .append_pair("sid", sid);
    Ok(url)
}

pub async fn delete_logbook_entry(
    client: &Client,
    identity: &StudentIdentity,
    minggu: u32,
    nokplogbook: &str,
    delete_params: Option<&PortalDeleteParams>,
) -> Result<(Vec<PortalLogbookEntry>, PortalFormContext, bool, Vec<String>), PortalError> {
    if !(1..=24).contains(&minggu) {
        return Err(PortalError::Parsing(
            "Minggu logbook harus berada pada rentang 1–24".to_string(),
        ));
    }
    let term = configured_logbook_term();
    let fallback_nrp = identity
        .nrp
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| PortalError::HtmlChanged("NRP akun PENS tidak ditemukan".to_string()))?;

    let (nrp, tahun, semester, minggu_str, target_id) = match delete_params {
        Some(p) if !p.nokplogbook.trim().is_empty() => (
            if p.nrp.trim().is_empty() {
                fallback_nrp
            } else {
                p.nrp.trim()
            },
            if p.tahun.trim().is_empty() {
                term.tahun.as_str()
            } else {
                p.tahun.trim()
            },
            if p.semester.trim().is_empty() {
                term.semester.as_str()
            } else {
                p.semester.trim()
            },
            if p.minggu.trim().is_empty() {
                minggu.to_string()
            } else {
                p.minggu.trim().to_string()
            },
            p.nokplogbook.trim().to_string(),
        ),
        _ => {
            let trimmed = nokplogbook.trim();
            if trimmed.is_empty() {
                return Err(PortalError::Parsing(
                    "ID nokplogbook tidak valid untuk dihapus.".to_string(),
                ));
            }
            (
                fallback_nrp,
                term.tahun.as_str(),
                term.semester.as_str(),
                minggu.to_string(),
                trimmed.to_string(),
            )
        }
    };

    let sid = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64();
    let delete_url = build_logbook_delete_url(
        nrp,
        tahun,
        semester,
        &minggu_str,
        &target_id,
        &format!("{sid:.9}"),
    )?;

    let (status, final_url, html) =
        send_manual_with_referer(client, Method::GET, delete_url, None, Some(LOGBOOK_URL)).await?;
    let doc = ensure_portal_response(status, &final_url, &html)?;
    // entry_logbook_kp1.php emits `alert('Hapus Data Gagal')` even on normal GET loads,
    // so deletion is verified by checking whether `nokplogbook` is absent from the table.
    let alerts: Vec<String> = extract_js_alerts(&html)
        .into_iter()
        .filter(|msg| !msg.eq_ignore_ascii_case("Hapus Data Gagal"))
        .collect();
    let form_ctx = parse_form_context(&doc);
    let mut entries = parse_logbook_html(&doc)?;
    for entry in &mut entries {
        entry.minggu = Some(minggu_str.clone());
        entry.nrp = Some(nrp.to_string());
        entry.tahun_akademik = Some(tahun.to_string());
        entry.semester = Some(semester.to_string());
    }
    let removed_confirmed = !entries
        .iter()
        .any(|entry| entry.portal_id.as_deref() == Some(target_id.as_str()));
    Ok((entries, form_ctx, removed_confirmed, alerts))
}
