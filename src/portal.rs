use base64::Engine as _;
use reqwest::{Client, Method, StatusCode, Url, redirect::Policy};
use scraper::{Html, Selector};
use std::time::Duration;

const LOGIN_URL: &str = "https://login.pens.ac.id/cas/login?service=https%3A%2F%2Fonline.mis.pens.ac.id%2Findex.php%3FLogin%3D1%26halAwal%3D1";
const DASHBOARD_URL: &str = "https://online.mis.pens.ac.id/index.php?Login=1&halAwal=1";
const LOGBOOK_URL: &str = "https://online.mis.pens.ac.id/mEntry_Logbook_KP1.php";
const LOGBOOK_WEEK_URL: &str = "https://online.mis.pens.ac.id/entry_logbook_kp1.php";
const LOGBOOK_PORTAL_YEAR: &str = "2026";
const LOGBOOK_PORTAL_SEMESTER: &str = "2";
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
            Self::LogbookTableNotFound => write!(
                f,
                "Tabel riwayat logbook tidak ditemukan pada halaman portal"
            ),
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
struct LogbookTerm {
    tahun: String,
    semester: String,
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

pub fn normalize_whitespace(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn has_password_input(doc: &Html) -> bool {
    Selector::parse("input[type=\"password\"]")
        .ok()
        .and_then(|sel| doc.select(&sel).next())
        .is_some()
}

fn has_logout_indicator(doc: &Html) -> bool {
    let Ok(sel) = Selector::parse("a") else {
        return false;
    };
    doc.select(&sel).any(|el| {
        let href = el.value().attr("href").unwrap_or("").to_ascii_lowercase();
        let text = el.text().collect::<String>().to_ascii_lowercase();
        href.contains("logout") || text.contains("logout") || text.contains("keluar")
    })
}

async fn send_manual(
    client: &Client,
    method: Method,
    url: Url,
    form: Option<Vec<(String, String)>>,
) -> Result<(StatusCode, Url, String), PortalError> {
    let mut method = method;
    let mut url = url;
    let mut form = form;

    for _ in 0..=10 {
        let mut req = client.request(method.clone(), url.clone());
        if let Some(params) = form.as_ref() {
            req = req.form(params);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| PortalError::Network(e.to_string()))?;
        let status = resp.status();

        if status.is_redirection() {
            let location = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| {
                    PortalError::Parsing("Redirect tanpa header Location".to_string())
                })?;
            url = url
                .join(location)
                .map_err(|e| PortalError::Parsing(format!("URL redirect tidak valid: {}", e)))?;
            if url.scheme() != "https"
                || (url.host_str() != Some(EXPECTED_LOGIN_HOST)
                    && url.host_str() != Some(EXPECTED_APP_HOST))
            {
                return Err(PortalError::HtmlChanged(
                    "redirect keluar dari host portal yang diizinkan".to_string(),
                ));
            }
            method = Method::GET;
            form = None;
            continue;
        }

        if status == StatusCode::NOT_FOUND {
            return Err(PortalError::NotFound);
        }
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(PortalError::SessionExpired);
        }
        let body = resp
            .text()
            .await
            .map_err(|e| PortalError::Network(e.to_string()))?;
        return Ok((status, url, body));
    }
    Err(PortalError::Parsing(
        "Batas redirect portal terlampaui".to_string(),
    ))
}

pub fn build_authenticated_client() -> Result<Client, PortalError> {
    Client::builder()
        .cookie_store(true)
        .redirect(Policy::none())
        .timeout(Duration::from_secs(15))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .build()
        .map_err(|e| PortalError::Parsing(format!("Gagal membangun HTTP client: {}", e)))
}

pub async fn authenticate_pens(username: &str, password: &str) -> Result<Client, PortalError> {
    let client = build_authenticated_client()?;
    let start_url = Url::parse(LOGIN_URL)
        .map_err(|e| PortalError::Parsing(format!("URL login tidak valid: {}", e)))?;
    let (status, login_url, html) = send_manual(&client, Method::GET, start_url, None).await?;
    if !status.is_success() {
        return Err(PortalError::HttpStatus(status));
    }

    let doc = Html::parse_document(&html);
    if login_url.host_str() != Some(EXPECTED_LOGIN_HOST) {
        return Err(PortalError::LoginRedirect);
    }
    let form_sel = Selector::parse("form#fm1")
        .map_err(|_| PortalError::Parsing("Selector form CAS tidak valid".to_string()))?;
    let form = doc
        .select(&form_sel)
        .next()
        .ok_or_else(|| PortalError::HtmlChanged("form#fm1 tidak ditemukan".to_string()))?;
    if form
        .value()
        .attr("method")
        .unwrap_or("get")
        .to_ascii_uppercase()
        != "POST"
    {
        return Err(PortalError::HtmlChanged(
            "method form CAS bukan POST".to_string(),
        ));
    }
    let action = form
        .value()
        .attr("action")
        .ok_or_else(|| PortalError::HtmlChanged("action form CAS tidak ditemukan".to_string()))?;
    let action_url = login_url
        .join(action)
        .map_err(|e| PortalError::Parsing(format!("URL action CAS tidak valid: {}", e)))?;
    if action_url.scheme() != "https" || action_url.host_str() != Some(EXPECTED_LOGIN_HOST) {
        return Err(PortalError::HtmlChanged(
            "action form CAS bukan endpoint HTTPS login.pens.ac.id".to_string(),
        ));
    }

    let mut fields = vec![
        ("username".to_string(), username.to_string()),
        ("password".to_string(), password.to_string()),
    ];
    let hidden_sel = Selector::parse("input[type=\"hidden\"]")
        .map_err(|_| PortalError::Parsing("Selector hidden tidak valid".to_string()))?;
    for hidden in form.select(&hidden_sel) {
        if let Some(name) = hidden.value().attr("name") {
            fields.push((
                name.to_string(),
                hidden.value().attr("value").unwrap_or("").to_string(),
            ));
        }
    }

    let (status, final_url, final_html) =
        send_manual(&client, Method::POST, action_url, Some(fields)).await?;
    let final_doc = Html::parse_document(&final_html);
    if final_url.host_str() == Some(EXPECTED_LOGIN_HOST) || has_password_input(&final_doc) {
        return Err(PortalError::LoginRedirect);
    }
    if final_url.host_str() != Some(EXPECTED_APP_HOST) {
        return Err(PortalError::HtmlChanged(
            "login berakhir di host tak terduga".to_string(),
        ));
    }
    if !status.is_success() {
        return Err(PortalError::HttpStatus(status));
    }
    if !has_logout_indicator(&final_doc) {
        return Err(PortalError::SessionExpired);
    }
    Ok(client)
}

fn ensure_portal_response(status: StatusCode, url: &Url, html: &str) -> Result<Html, PortalError> {
    let doc = Html::parse_document(html);
    if url.host_str() == Some(EXPECTED_LOGIN_HOST) || has_password_input(&doc) {
        return Err(PortalError::SessionExpired);
    }
    if status == StatusCode::NOT_FOUND {
        return Err(PortalError::NotFound);
    }
    if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
        return Err(PortalError::SessionExpired);
    }
    if url.host_str() != Some(EXPECTED_APP_HOST) {
        return Err(PortalError::LoginRedirect);
    }
    if !status.is_success() {
        return Err(PortalError::HttpStatus(status));
    }
    Ok(doc)
}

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

async fn send_manual_with_referer(
    client: &Client,
    method: Method,
    url: Url,
    form: Option<Vec<(String, String)>>,
    referer: Option<&str>,
) -> Result<(StatusCode, Url, String), PortalError> {
    let mut method = method;
    let mut url = url;
    let mut form = form;
    let mut referer = referer.map(str::to_string);

    for _ in 0..=10 {
        let mut req = client.request(method.clone(), url.clone());
        if let Some(ref_val) = referer.as_deref() {
            req = req.header(reqwest::header::REFERER, ref_val);
        }
        if let Some(params) = form.as_ref() {
            req = req.form(params);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| PortalError::Network(e.to_string()))?;
        let status = resp.status();

        if status.is_redirection() {
            let location = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| {
                    PortalError::Parsing("Redirect tanpa header Location".to_string())
                })?;
            let next_url = url
                .join(location)
                .map_err(|e| PortalError::Parsing(format!("URL redirect tidak valid: {}", e)))?;
            if next_url.scheme() != "https"
                || (next_url.host_str() != Some(EXPECTED_LOGIN_HOST)
                    && next_url.host_str() != Some(EXPECTED_APP_HOST))
            {
                return Err(PortalError::HtmlChanged(
                    "redirect keluar dari host portal yang diizinkan".to_string(),
                ));
            }
            referer = Some(url.to_string());
            url = next_url;
            method = Method::GET;
            form = None;
            continue;
        }

        if status == StatusCode::NOT_FOUND {
            return Err(PortalError::NotFound);
        }
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(PortalError::SessionExpired);
        }
        let body = resp
            .text()
            .await
            .map_err(|e| PortalError::Network(e.to_string()))?;
        return Ok((status, url, body));
    }
    Err(PortalError::Parsing(
        "Batas redirect portal terlampaui".to_string(),
    ))
}

async fn send_manual_multipart(
    client: &Client,
    url: Url,
    content_type: String,
    body: Vec<u8>,
    referer: &str,
) -> Result<(StatusCode, Url, String), PortalError> {
    let resp = client
        .post(url.clone())
        .header(reqwest::header::CONTENT_TYPE, content_type)
        .header(reqwest::header::REFERER, referer)
        .body(body)
        .send()
        .await
        .map_err(|e| PortalError::Network(e.to_string()))?;
    let status = resp.status();

    if status.is_redirection() {
        let location = resp
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| PortalError::Parsing("Redirect tanpa header Location".to_string()))?;
        let next_url = url
            .join(location)
            .map_err(|e| PortalError::Parsing(format!("URL redirect tidak valid: {}", e)))?;
        if next_url.scheme() != "https"
            || (next_url.host_str() != Some(EXPECTED_LOGIN_HOST)
                && next_url.host_str() != Some(EXPECTED_APP_HOST))
        {
            return Err(PortalError::HtmlChanged(
                "redirect keluar dari host portal yang diizinkan".to_string(),
            ));
        }
        return send_manual_with_referer(client, Method::GET, next_url, None, Some(referer)).await;
    }

    if status == StatusCode::NOT_FOUND {
        return Err(PortalError::NotFound);
    }
    if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
        return Err(PortalError::SessionExpired);
    }
    let text = resp
        .text()
        .await
        .map_err(|e| PortalError::Network(e.to_string()))?;
    Ok((status, url, text))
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
    let week_url = build_logbook_week_url(
        nrp,
        tahun,
        semester,
        minggu,
        &format!("{sid:.9}"),
    )?;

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

/// Dipakai backend `monitoring_api`, yang menentukan periode dari konfigurasinya.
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

fn parse_form_context(doc: &Html) -> PortalFormContext {
    let mut ctx = PortalFormContext::default();
    if let Ok(sel) = Selector::parse("input[name=\"kp_daftar\"]") {
        if let Some(el) = doc.select(&sel).next() {
            ctx.kp_daftar = el.value().attr("value").unwrap_or("").trim().to_string();
        }
    }
    if let Ok(sel) = Selector::parse("input[name=\"mahasiswa\"]") {
        if let Some(el) = doc.select(&sel).next() {
            ctx.mahasiswa = el.value().attr("value").unwrap_or("").trim().to_string();
        }
    }
    if let (Ok(select_sel), Ok(opt_sel)) = (
        Selector::parse("select[name=\"matakuliah\"]"),
        Selector::parse("option"),
    ) {
        if let Some(select) = doc.select(&select_sel).next() {
            for opt in select.select(&opt_sel) {
                let id = opt.value().attr("value").unwrap_or("").trim().to_string();
                if id.is_empty() {
                    continue;
                }
                let label = normalize_whitespace(&opt.text().collect::<String>());
                if !label.is_empty() {
                    ctx.courses.push(PortalCourseOption { id, label });
                }
            }
        }
    }
    ctx
}

fn extract_js_alerts(html: &str) -> Vec<String> {
    let mut alerts = Vec::new();
    let lower = html.to_ascii_lowercase();
    let mut cursor = 0usize;
    while let Some(rel) = lower[cursor..].find("alert(") {
        let start = cursor + rel + "alert(".len();
        let rest = html[start..].trim_start();
        let consumed_ws = html[start..].len() - rest.len();
        let content_start = start + consumed_ws;
        if let Some(quote) = rest.chars().next().filter(|c| *c == '\'' || *c == '"') {
            let after_quote = &html[content_start + quote.len_utf8()..];
            if let Some(end_rel) = after_quote.find(quote) {
                let msg = normalize_whitespace(&after_quote[..end_rel]);
                if !msg.is_empty() {
                    alerts.push(msg);
                }
                cursor = content_start + quote.len_utf8() + end_rel + quote.len_utf8();
                continue;
            }
        }
        cursor = start;
    }
    alerts
}

fn build_logbook_submit_params(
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

fn build_multipart_body(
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

fn build_logbook_week_url(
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

fn parse_hapus_onclick(html: &str) -> Option<PortalDeleteParams> {
    let lower = html.to_ascii_lowercase();
    let start_rel = lower.find("hapus_data_logbook(")?;
    let args_start = start_rel + "hapus_data_logbook(".len();
    let rest = &html[args_start..];
    let args_end = rest.find(')')?;
    let args: Vec<String> = rest[..args_end]
        .split(',')
        .map(|part| {
            part.trim()
                .trim_matches('\'')
                .trim_matches('"')
                .trim()
                .to_string()
        })
        .collect();
    if args.len() < 5 || args[4].is_empty() {
        return None;
    }
    Some(PortalDeleteParams {
        nrp: args[0].clone(),
        tahun: args[1].clone(),
        semester: args[2].clone(),
        minggu: args[3].clone(),
        nokplogbook: args[4].clone(),
    })
}

fn build_logbook_delete_url(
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
    // NOTE: entry_logbook_kp1.php emits `alert('Hapus Data Gagal')` unconditionally even on normal
    // GET loads, so verify deletion by inspecting whether `nokplogbook` is absent from the returned table.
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

fn configured_logbook_term() -> LogbookTerm {
    LogbookTerm {
        tahun: LOGBOOK_PORTAL_YEAR.to_string(),
        semester: LOGBOOK_PORTAL_SEMESTER.to_string(),
    }
}

fn parse_logbook_html(doc: &Html) -> Result<Vec<PortalLogbookEntry>, PortalError> {
    let table_sel = Selector::parse("table")
        .map_err(|_| PortalError::Parsing("Selector table tidak valid".to_string()))?;
    let tr_sel = Selector::parse("tr")
        .map_err(|_| PortalError::Parsing("Selector tr tidak valid".to_string()))?;
    let cell_sel = Selector::parse("th, td")
        .map_err(|_| PortalError::Parsing("Selector sel tidak valid".to_string()))?;
    let mut entries = Vec::new();
    let mut found_logbook_table = false;

    for table in doc.select(&table_sel) {
        let mut header: Option<Vec<String>> = None;
        let mut header_row_index: Option<usize> = None;
        let mut row_index = 0usize;

        for tr in table.select(&tr_sel) {
            let cells: Vec<String> = tr
                .select(&cell_sel)
                .map(|c| normalize_whitespace(&c.text().collect::<String>()).to_ascii_lowercase())
                .collect();
            if header.is_none() {
                let joined = cells.join(" |");
                if joined.contains("tanggal")
                    && (joined.contains("kegiatan") || joined.contains("materi"))
                {
                    header = Some(cells);
                    header_row_index = Some(row_index);
                }
            }
            row_index += 1;
        }

        let Some(header) = header else {
            continue;
        };
        found_logbook_table = true;
        let find = |names: &[&str]| -> Option<usize> {
            header
                .iter()
                .position(|h| names.iter().any(|n| h.contains(n)))
        };
        let idx_tanggal = find(&["tanggal"]);
        let idx_mulai = find(&["jam mulai", "mulai"]);
        let idx_selesai = find(&["jam selesai", "selesai"]);
        let idx_kegiatan = find(&["kegiatan", "materi"]);
        let idx_sesuai = find(&["sesuai"]);
        let idx_matkul = find(&["mata kuliah", "matakuliah"]);
        let idx_file_progres = find(&["file progres"]);
        let idx_file_foto = find(&["file foto"]);
        let idx_cetak = find(&["cetak"]);
        let idx_minggu = find(&["minggu"]);
        let idx_hapus = find(&["hapus"]);

        let mut current_row = 0usize;
        for tr in table.select(&tr_sel) {
            if header_row_index.is_some_and(|h| current_row <= h) {
                current_row += 1;
                continue;
            }
            let row_cells: Vec<_> = tr.select(&cell_sel).collect();
            let cells: Vec<String> = row_cells
                .iter()
                .map(|cell| normalize_whitespace(&cell.text().collect::<String>()))
                .collect();
            if cells.is_empty() {
                current_row += 1;
                continue;
            }

            let get = |idx: Option<usize>| {
                idx.and_then(|i| cells.get(i))
                    .cloned()
                    .filter(|v| !v.is_empty())
            };
            let get_file_link = |idx: Option<usize>, require_label: bool| {
                let cell = idx.and_then(|i| row_cells.get(i))?;
                let link_selector = Selector::parse("a[href]").ok()?;
                let anchor = cell.select(&link_selector).next()?;
                if require_label {
                    let has_text = !normalize_whitespace(&anchor.text().collect::<String>()).is_empty();
                    let has_img = Selector::parse("img")
                        .ok()
                        .is_some_and(|sel| anchor.select(&sel).next().is_some());
                    if !has_text && !has_img {
                        return None;
                    }
                }
                let href = anchor.value().attr("href")?;
                safe_portal_file_url(href)
            };
            let cell_delete_info = |idx: Option<usize>| -> (bool, Option<PortalDeleteParams>) {
                let Some(cell) = idx.and_then(|i| row_cells.get(i)) else {
                    return (false, None);
                };
                let html = cell.inner_html();
                let lower = html.to_ascii_lowercase();
                let parsed = parse_hapus_onclick(&html);
                let has_control = parsed.is_some()
                    || lower.contains("hapus_data_logbook")
                    || lower.contains("hapus=1")
                    || lower.contains("del.gif")
                    || Selector::parse("a, button, input[type=\"button\"], img[onclick]")
                        .ok()
                        .is_some_and(|sel| cell.select(&sel).next().is_some());
                (has_control, parsed)
            };
            let tanggal = get(idx_tanggal);
            let kegiatan = get(idx_kegiatan);
            if tanggal.is_none() || kegiatan.is_none() {
                current_row += 1;
                continue;
            }
            let (can_delete, delete_params) = cell_delete_info(idx_hapus);
            let mut portal_id = delete_params
                .as_ref()
                .map(|p| p.nokplogbook.clone())
                .filter(|v| !v.is_empty())
                .or_else(|| tr.value().attr("data-id").map(str::to_string));
            if portal_id.is_none() {
                let link_sel = Selector::parse("a[href]").ok();
                if let Some(sel) = link_sel {
                    if let Some(link) = tr.select(&sel).next() {
                        portal_id = link.value().attr("href").and_then(|href| {
                            let lower = href.to_ascii_lowercase();
                            ["nokplogbook=", "id=", "id/", "entry="]
                                .iter()
                                .find_map(|marker| {
                                    lower
                                        .find(marker)
                                        .map(|pos| {
                                            href[pos + marker.len()..]
                                                .split('&')
                                                .next()
                                                .unwrap_or("")
                                                .to_string()
                                        })
                                        .filter(|v| !v.is_empty())
                                })
                        });
                    }
                }
            }

            entries.push(PortalLogbookEntry {
                portal_id,
                tanggal,
                jam_mulai: get(idx_mulai),
                jam_selesai: get(idx_selesai),
                kegiatan,
                sesuai_kuliah: get(idx_sesuai),
                mata_kuliah: get(idx_matkul),
                file_progres: get_file_link(idx_file_progres, false),
                file_foto: get_file_link(idx_file_foto, true),
                cetak_url: get_file_link(idx_cetak, true),
                minggu: get(idx_minggu),
                can_delete,
                delete_params,
                ..PortalLogbookEntry::default()
            });
            current_row += 1;
        }
    }

    if !found_logbook_table {
        return Err(PortalError::LogbookTableNotFound);
    }
    Ok(entries)
}

async fn send_manual_bytes(
    client: &Client,
    url: Url,
    referer: Option<&str>,
) -> Result<(StatusCode, Url, Option<String>, Vec<u8>), PortalError> {
    let mut url = url;
    let mut referer = referer.map(str::to_string);

    for _ in 0..=10 {
        let mut req = client.get(url.clone());
        if let Some(ref_val) = referer.as_deref() {
            req = req.header(reqwest::header::REFERER, ref_val);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| PortalError::Network(e.to_string()))?;
        let status = resp.status();

        if status.is_redirection() {
            let location = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| {
                    PortalError::Parsing("Redirect tanpa header Location".to_string())
                })?;
            let next_url = url
                .join(location)
                .map_err(|e| PortalError::Parsing(format!("URL redirect tidak valid: {}", e)))?;
            if next_url.scheme() != "https"
                || (next_url.host_str() != Some(EXPECTED_LOGIN_HOST)
                    && next_url.host_str() != Some(EXPECTED_APP_HOST))
            {
                return Err(PortalError::HtmlChanged(
                    "redirect keluar dari host portal yang diizinkan".to_string(),
                ));
            }
            referer = Some(url.to_string());
            url = next_url;
            continue;
        }

        if status == StatusCode::NOT_FOUND {
            return Err(PortalError::NotFound);
        }
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(PortalError::SessionExpired);
        }
        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(|v| v.split(';').next().unwrap_or(v).trim().to_ascii_lowercase());
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| PortalError::Network(e.to_string()))?
            .to_vec();
        return Ok((status, url, content_type, bytes));
    }
    Err(PortalError::Parsing(
        "Batas redirect portal terlampaui".to_string(),
    ))
}

fn ensure_portal_file_response(
    status: StatusCode,
    url: &Url,
    content_type: Option<&str>,
    bytes: &[u8],
) -> Result<(), PortalError> {
    if url.host_str() == Some(EXPECTED_LOGIN_HOST) {
        return Err(PortalError::SessionExpired);
    }
    if url.host_str() != Some(EXPECTED_APP_HOST) {
        return Err(PortalError::LoginRedirect);
    }
    if !status.is_success() {
        return Err(PortalError::HttpStatus(status));
    }
    if content_type.is_none_or(|ct| ct.contains("html")) {
        let html = String::from_utf8_lossy(bytes);
        let doc = Html::parse_document(&html);
        if has_password_input(&doc) {
            return Err(PortalError::SessionExpired);
        }
    }
    Ok(())
}

fn parse_foto_data_uri(html: &str) -> Result<PortalFoto, PortalError> {
    let doc = Html::parse_document(html);
    if has_password_input(&doc) {
        return Err(PortalError::SessionExpired);
    }
    let img_sel = Selector::parse("img[src]")
        .map_err(|_| PortalError::Parsing("Selector img tidak valid".to_string()))?;
    let src = doc
        .select(&img_sel)
        .filter_map(|el| el.value().attr("src"))
        .find(|src| src.trim_start().to_ascii_lowercase().starts_with("data:image/"))
        .ok_or_else(|| {
            PortalError::HtmlChanged("Tag <img> data URI foto tidak ditemukan".to_string())
        })?;

    let trimmed = src.trim();
    let Some((header, payload)) = trimmed.split_once(',') else {
        return Err(PortalError::Parsing(
            "Format data URI foto tidak valid".to_string(),
        ));
    };
    let meta = &header["data:".len()..];
    let Some(mime_raw) = meta.strip_suffix(";base64") else {
        return Err(PortalError::Parsing(
            "Data URI foto tidak menggunakan encoding base64".to_string(),
        ));
    };
    let mime_type = mime_raw.trim().to_ascii_lowercase();
    let compact: String = payload.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    if compact.is_empty() {
        return Err(PortalError::NotFound);
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(compact.as_bytes())
        .map_err(|e| PortalError::Parsing(format!("Gagal mendekode foto base64: {e}")))?;
    if bytes.is_empty() {
        return Err(PortalError::NotFound);
    }
    Ok(PortalFoto { mime_type, bytes })
}

pub async fn fetch_portal_foto(client: &Client, url: &str) -> Result<PortalFoto, PortalError> {
    let safe = safe_portal_file_url(url)
        .ok_or_else(|| PortalError::HtmlChanged("URL foto di luar host portal PENS".to_string()))?;
    let parsed = Url::parse(&safe).map_err(|e| PortalError::Parsing(e.to_string()))?;
    let (status, final_url, content_type, bytes) = send_manual_bytes(client, parsed, None).await?;
    ensure_portal_file_response(status, &final_url, content_type.as_deref(), &bytes)?;

    if let Some(ct) = content_type.as_deref() {
        if ct.starts_with("image/") {
            if bytes.is_empty() {
                return Err(PortalError::NotFound);
            }
            return Ok(PortalFoto {
                mime_type: ct.to_string(),
                bytes,
            });
        }
    }

    let html = String::from_utf8_lossy(&bytes);
    parse_foto_data_uri(&html)
}

fn parse_progres_iframe_src(html: &str) -> Result<Option<String>, PortalError> {
    let doc = Html::parse_document(html);
    if has_password_input(&doc) {
        return Err(PortalError::SessionExpired);
    }
    let iframe_sel = Selector::parse("iframe[src]")
        .map_err(|_| PortalError::Parsing("Selector iframe tidak valid".to_string()))?;
    Ok(doc
        .select(&iframe_sel)
        .filter_map(|el| el.value().attr("src"))
        .map(str::trim)
        .find(|src| !src.is_empty())
        .map(str::to_string))
}

fn sanitize_portal_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '.' | '_' | '-' => c,
            _ => '_',
        })
        .collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "file_progres".to_string()
    } else {
        cleaned
    }
}

pub async fn fetch_portal_progres(
    client: &Client,
    url: &str,
) -> Result<PortalProgresFile, PortalError> {
    let safe = safe_portal_file_url(url).ok_or_else(|| {
        PortalError::HtmlChanged("URL file progres di luar host portal PENS".to_string())
    })?;
    let parsed = Url::parse(&safe).map_err(|e| PortalError::Parsing(e.to_string()))?;
    let (status, wrapper_url, content_type, bytes) =
        send_manual_bytes(client, parsed, None).await?;
    ensure_portal_file_response(status, &wrapper_url, content_type.as_deref(), &bytes)?;

    if content_type
        .as_deref()
        .is_some_and(|ct| !ct.contains("html"))
    {
        if bytes.is_empty() {
            return Ok(PortalProgresFile::Empty);
        }
        let raw_name = wrapper_url
            .path_segments()
            .and_then(|mut segs| segs.next_back())
            .filter(|name| !name.is_empty())
            .unwrap_or("file_progres");
        return Ok(PortalProgresFile::File {
            file_name: sanitize_portal_filename(raw_name),
            content_type,
            bytes,
        });
    }

    let html = String::from_utf8_lossy(&bytes);
    let Some(iframe_src) = parse_progres_iframe_src(&html)? else {
        return Err(PortalError::HtmlChanged(
            "Tag <iframe> file progres tidak ditemukan".to_string(),
        ));
    };

    let target_url = wrapper_url
        .join(&iframe_src)
        .map_err(|e| PortalError::Parsing(format!("URL iframe file progres tidak valid: {e}")))?;
    if target_url.scheme() != "https" || target_url.host_str() != Some(EXPECTED_APP_HOST) {
        return Err(PortalError::HtmlChanged(
            "iframe file progres mengarah keluar host portal PENS".to_string(),
        ));
    }

    let raw_name = target_url
        .path_segments()
        .and_then(|mut segs| segs.next_back())
        .unwrap_or("")
        .to_string();
    // Empty uploads on MIS PENS produce `file_progres/<id>.` with a trailing dot.
    if raw_name.is_empty() || raw_name.ends_with('.') {
        return Ok(PortalProgresFile::Empty);
    }

    let (file_status, final_file_url, file_ct, file_bytes) =
        send_manual_bytes(client, target_url, Some(wrapper_url.as_str())).await?;
    ensure_portal_file_response(file_status, &final_file_url, file_ct.as_deref(), &file_bytes)?;
    if file_bytes.is_empty() {
        return Ok(PortalProgresFile::Empty);
    }

    Ok(PortalProgresFile::File {
        file_name: sanitize_portal_filename(&raw_name),
        content_type: file_ct,
        bytes: file_bytes,
    })
}

fn decode_html_bytes(bytes: &[u8]) -> String {
    if let Ok(utf8) = std::str::from_utf8(bytes) {
        return utf8.to_string();
    }
    // Fallback Windows-1252 untuk byte legacy (mis. kutip lengkung/en-dash dari server IIS lawas).
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        let ch = match b {
            0x80 => '\u{20AC}',
            0x82 => '\u{201A}',
            0x83 => '\u{0192}',
            0x84 => '\u{201E}',
            0x85 => '\u{2026}',
            0x86 => '\u{2020}',
            0x87 => '\u{2021}',
            0x88 => '\u{02C6}',
            0x89 => '\u{2030}',
            0x8A => '\u{0160}',
            0x8B => '\u{2039}',
            0x8C => '\u{0152}',
            0x8E => '\u{017D}',
            0x91 => '\u{2018}',
            0x92 => '\u{2019}',
            0x93 => '\u{201C}',
            0x94 => '\u{201D}',
            0x95 => '\u{2022}',
            0x96 => '\u{2013}',
            0x97 => '\u{2014}',
            0x98 => '\u{02DC}',
            0x99 => '\u{2122}',
            0x9A => '\u{0161}',
            0x9B => '\u{203A}',
            0x9C => '\u{0153}',
            0x9E => '\u{017E}',
            0x9F => '\u{0178}',
            other => other as char,
        };
        out.push(ch);
    }
    out
}

fn normalize_multiline(raw_html: &str) -> String {
    let mut normalized = raw_html.to_string();
    for tag in ["<br />", "<br/>", "<BR />", "<BR/>", "<br>", "<BR>"] {
        normalized = normalized.replace(tag, "\n");
    }
    let fragment = Html::parse_fragment(&normalized);
    let text = fragment.root_element().text().collect::<String>();
    text.lines()
        .map(normalize_whitespace)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

fn escape_html(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

fn render_safe_cetak_html(sheet: &PortalCetakSheet, logo_data_uri: Option<&str>) -> String {
    let logo_html = logo_data_uri
        .filter(|uri| uri.starts_with("data:image/"))
        .map(|uri| {
            format!(
                "<img width=\"79\" height=\"75\" alt=\"Logo PENS\" src=\"{}\" hspace=\"12\" />",
                escape_html(uri)
            )
        })
        .unwrap_or_default();
    let val = |s: &str| {
        if s.is_empty() {
            "&nbsp;".to_string()
        } else {
            escape_html(s)
        }
    };
    let sesuai = if sheet.sesuai_kuliah.is_empty() {
        "&mdash;".to_string()
    } else {
        escape_html(&sheet.sesuai_kuliah)
    };
    let ttd_date = if sheet.tempat_tanggal_ttd.is_empty() {
        String::new()
    } else {
        format!("<p class=\"center\"><em>{}</em></p>", escape_html(&sheet.tempat_tanggal_ttd))
    };

    format!(
        r#"<!DOCTYPE html>
<html lang="id">
<head>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline';">
<title>Cetak Logbook KP - FM.BIMA.KP-03.Rev.02</title>
<style>
  body {{ font-family: Verdana, Geneva, sans-serif; font-size: 12px; color: #141414; margin: 20px; }}
  .hint {{ width: 80%; margin: 0 auto 10px auto; color: #555; font-size: 11px; }}
  table.sheet {{ border-collapse: collapse; width: 80%; margin: 0 auto; border: 1px solid #333; }}
  table.sheet td {{ border: 1px solid #333; padding: 6px 8px; vertical-align: top; }}
  .center {{ text-align: center; }}
  .pre {{ white-space: pre-wrap; word-break: break-word; }}
  @media print {{ .hint {{ display: none; }} body {{ margin: 0; }} table.sheet {{ width: 100%; }} }}
</style>
</head>
<body>
<div class="hint">Dokumen cetak statis (tanpa skrip). Tekan <strong>Ctrl+P</strong> untuk mencetak atau menyimpan sebagai PDF.</div>
<table class="sheet">
  <tr>
    <td width="120" rowspan="3" class="center">{logo_html}</td>
    <td width="264" class="center">FORM KERJA PRAKTEK</td>
    <td width="110">No. Identifikasi</td>
    <td width="130">FM.BIMA.KP.03.1</td>
  </tr>
  <tr>
    <td width="264" rowspan="2" class="center"><strong>MONITORING HARIAN<br />KERJA PRAKTEK</strong></td>
    <td>No. Revisi</td>
    <td>00</td>
  </tr>
  <tr>
    <td>Tanggal Terbit</td>
    <td>Januari 2018</td>
  </tr>
  <tr>
    <td class="center"><strong>FM.BIMA.KP-03.Rev.02</strong></td>
    <td colspan="3" class="center">Form ini wajib diisi oleh mahasiswa KP setiap hari selama menjalankan KP</td>
  </tr>
  <tr><td colspan="4"><strong>A. BIODATA MAHASISWA</strong></td></tr>
  <tr><td>Nama</td><td colspan="3">: {nama}</td></tr>
  <tr><td>NRP</td><td colspan="3">: {nrp}</td></tr>
  <tr><td>Pembimbing</td><td colspan="3">: {pembimbing}</td></tr>
  <tr><td>Tempat KP</td><td colspan="3">: {tempat_kp}</td></tr>
  <tr><td>Periode KP</td><td colspan="3">: {periode_kp}</td></tr>
  <tr><td colspan="4"><strong>B. LOGBOOK KEGIATAN HARIAN</strong></td></tr>
  <tr><td>Tanggal</td><td colspan="3">: {tanggal}</td></tr>
  <tr><td>Jam Mulai</td><td colspan="3">: {jam_mulai}</td></tr>
  <tr><td>Jam Selesai</td><td colspan="3">: {jam_selesai}</td></tr>
  <tr><td>Kegiatan/Materi</td><td colspan="3" class="pre">: {kegiatan}</td></tr>
  <tr><td colspan="4">Apakah kegiatan yang dikerjakan/materi yang didapat sesuai dengan mata kuliah yang diajarkan?&nbsp;&nbsp;<strong>{sesuai}</strong></td></tr>
  <tr><td>Jika Ya, mata kuliah yang sesuai</td><td colspan="3">: {mata_kuliah}</td></tr>
  <tr>
    <td colspan="4" class="center">
      <p><em>&#9745;&nbsp;Saya menyatakan bahwa apa yang saya isikan dalam form ini adalah benar adanya.</em></p>
      {ttd_date}
      <p style="margin-top: 38px;"><em>{nama}</em><br /><em>NRP. {nrp}</em></p>
    </td>
  </tr>
</table>
</body>
</html>"#,
        nama = val(&sheet.nama),
        nrp = val(&sheet.nrp),
        pembimbing = val(&sheet.pembimbing),
        tempat_kp = val(&sheet.tempat_kp),
        periode_kp = val(&sheet.periode_kp),
        tanggal = val(&sheet.tanggal),
        jam_mulai = val(&sheet.jam_mulai),
        jam_selesai = val(&sheet.jam_selesai),
        kegiatan = val(&sheet.kegiatan),
        sesuai = sesuai,
        mata_kuliah = val(&sheet.mata_kuliah),
    )
}

fn parse_cetak_sheet(
    file_name: String,
    raw_html: &str,
    logo_png: Option<Vec<u8>>,
    logo_data_uri: Option<&str>,
) -> PortalCetakSheet {
    let mut sheet = PortalCetakSheet {
        file_name,
        logo_png,
        ..PortalCetakSheet::default()
    };
    let doc = Html::parse_document(raw_html);

    let clean_value = |raw: &str| -> String {
        let s = normalize_whitespace(raw);
        s.strip_prefix(':').unwrap_or(&s).trim().to_string()
    };

    if let (Ok(tr_sel), Ok(td_sel)) = (Selector::parse("tr"), Selector::parse("td, th")) {
        for tr in doc.select(&tr_sel) {
            let cell_els: Vec<_> = tr.select(&td_sel).collect();
            let cells: Vec<String> = cell_els
                .iter()
                .map(|c| normalize_whitespace(&c.text().collect::<String>()))
                .collect();
            if cells.len() == 2 {
                let label = cells[0].to_ascii_lowercase();
                let val = clean_value(&cells[1]);
                match label.as_str() {
                    "nama" => sheet.nama = val,
                    "nrp" => sheet.nrp = val,
                    "pembimbing" => sheet.pembimbing = val,
                    "tempat kp" => sheet.tempat_kp = val,
                    "periode kp" | "tanggal kp" => sheet.periode_kp = val,
                    "tanggal" => sheet.tanggal = val,
                    "jam mulai" => sheet.jam_mulai = val,
                    "jam selesai" => sheet.jam_selesai = val,
                    l if l.starts_with("kegiatan") => {
                        let multiline = normalize_multiline(&cell_els[1].inner_html());
                        sheet.kegiatan = multiline
                            .strip_prefix(':')
                            .unwrap_or(&multiline)
                            .trim()
                            .to_string();
                    }
                    l if l.starts_with("jika ya") => sheet.mata_kuliah = val,
                    _ => {}
                }
            } else if cells.len() == 1 {
                let text = &cells[0];
                let lower = text.to_ascii_lowercase();
                if lower.contains("apakah kegiatan yang dikerjakan") {
                    if let Some(pos) = text.rfind('?') {
                        let ans = normalize_whitespace(&text[pos + 1..]);
                        if !ans.is_empty() {
                            sheet.sesuai_kuliah = ans;
                        }
                    }
                }
                if lower.contains("surabaya,") {
                    if let Ok(p_sel) = Selector::parse("p, em") {
                        for el in tr.select(&p_sel) {
                            let t = normalize_whitespace(&el.text().collect::<String>());
                            if t.to_ascii_lowercase().starts_with("surabaya,") {
                                sheet.tempat_tanggal_ttd = t;
                                break;
                            }
                        }
                    }
                }
            }
        }
    }
    sheet.html = render_safe_cetak_html(&sheet, logo_data_uri);
    sheet
}

pub async fn fetch_portal_cetak_sheet(
    client: &Client,
    url: &str,
    portal_id: Option<&str>,
) -> Result<PortalCetakSheet, PortalError> {
    let safe = safe_portal_file_url(url)
        .ok_or_else(|| PortalError::HtmlChanged("URL cetak di luar host portal PENS".to_string()))?;
    let parsed = Url::parse(&safe).map_err(|e| PortalError::Parsing(e.to_string()))?;
    let (status, final_url, content_type, bytes) =
        send_manual_bytes(client, parsed, Some(LOGBOOK_URL)).await?;
    ensure_portal_file_response(status, &final_url, content_type.as_deref(), &bytes)?;
    let raw_html = decode_html_bytes(&bytes);

    // Embed PENS logo inline so both the in-app preview and saved HTML work offline without CAS cookies.
    let (logo_png, logo_data_uri) = if let Ok(logo_url) = final_url.join("image/logo.png") {
        match send_manual_bytes(client, logo_url, Some(final_url.as_str())).await {
            Ok((logo_status, logo_final, logo_ct, logo_bytes))
                if logo_status.is_success()
                    && logo_final.host_str() == Some(EXPECTED_APP_HOST)
                    && !logo_bytes.is_empty()
                    && logo_ct.as_deref().is_some_and(|ct| ct.starts_with("image/")) =>
            {
                let mime = logo_ct.unwrap_or_else(|| "image/png".to_string());
                let encoded = base64::engine::general_purpose::STANDARD.encode(&logo_bytes);
                (Some(logo_bytes), Some(format!("data:{mime};base64,{encoded}")))
            }
            _ => (None, None),
        }
    } else {
        (None, None)
    };

    let id_part = portal_id
        .map(sanitize_portal_filename)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "entry".to_string());
    let file_name = format!("cetak_logbook_{id_part}.html");
    Ok(parse_cetak_sheet(
        file_name,
        &raw_html,
        logo_png,
        logo_data_uri.as_deref(),
    ))
}

fn safe_portal_file_url(href: &str) -> Option<String> {
    let base = Url::parse("https://online.mis.pens.ac.id/").ok()?;
    let url = base.join(href).ok()?;
    (url.scheme() == "https" && url.host_str() == Some(EXPECTED_APP_HOST)).then(|| url.to_string())
}

pub fn normalize_portal_date(value: Option<String>) -> Option<String> {
    value
        .map(|raw| {
            let raw = normalize_whitespace(&raw);
            let parts: Vec<&str> = raw.split('-').collect();
            if parts.len() == 3 && parts[0].len() == 2 {
                let month = match parts[1].to_ascii_uppercase().as_str() {
                    "JAN" => Some("01"),
                    "FEB" => Some("02"),
                    "MAR" => Some("03"),
                    "APR" => Some("04"),
                    "MAY" => Some("05"),
                    "JUN" => Some("06"),
                    "JUL" => Some("07"),
                    "AUG" => Some("08"),
                    "SEP" => Some("09"),
                    "OCT" => Some("10"),
                    "NOV" => Some("11"),
                    "DEC" => Some("12"),
                    _ => None,
                };
                if let Some(month) = month {
                    let year = if parts[2].len() == 2 {
                        format!("20{}", parts[2])
                    } else {
                        parts[2].to_string()
                    };
                    return format!("{year}-{month}-{}", parts[0]);
                }
                if parts[1].len() == 2 && parts[2].len() == 4 {
                    return format!("{}-{}-{}", parts[2], parts[1], parts[0]);
                }
            }
            raw
        })
        .filter(|v| !v.is_empty())
}

pub fn normalize_portal_time(value: Option<String>) -> Option<String> {
    value
        .map(|raw| {
            let raw = normalize_whitespace(&raw);
            let parts: Vec<&str> = raw.split(':').collect();
            if parts.len() == 2 {
                if let (Ok(hour), Ok(minute)) = (parts[0].parse::<u32>(), parts[1].parse::<u32>()) {
                    if hour <= 23 && minute <= 59 {
                        return format!("{:02}:{:02}", hour, minute);
                    }
                }
            }
            raw
        })
        .filter(|v| !v.is_empty())
}

pub fn normalize_portal_entry(mut entry: PortalLogbookEntry) -> PortalLogbookEntry {
    entry.tanggal = normalize_portal_date(entry.tanggal);
    entry.jam_mulai = normalize_portal_time(entry.jam_mulai);
    entry.jam_selesai = normalize_portal_time(entry.jam_selesai);
    entry.kegiatan = entry
        .kegiatan
        .map(|v| normalize_whitespace(&v))
        .filter(|v| !v.is_empty());
    entry
}

pub fn deduplicate_portal_entries(
    entries: Vec<PortalLogbookEntry>,
) -> (Vec<PortalLogbookEntry>, usize, usize) {
    let mut unique = Vec::new();
    let mut skipped = 0usize;
    let mut ambiguous = 0usize;

    for entry in entries {
        let entry = normalize_portal_entry(entry);
        let mut duplicate = false;
        let mut conflict = false;

        if let Some(id) = entry.portal_id.as_deref().filter(|v| !v.is_empty()) {
            if let Some(existing) = unique
                .iter()
                .find(|e: &&PortalLogbookEntry| e.portal_id.as_deref() == Some(id))
            {
                duplicate = existing == &entry;
                conflict = !duplicate;
            }
        } else {
            let key = (
                entry.tanggal.as_deref(),
                entry.jam_mulai.as_deref(),
                entry.jam_selesai.as_deref(),
                entry.kegiatan.as_deref(),
            );
            if let Some(existing) = unique.iter().find(|e: &&PortalLogbookEntry| {
                (
                    e.tanggal.as_deref(),
                    e.jam_mulai.as_deref(),
                    e.jam_selesai.as_deref(),
                    e.kegiatan.as_deref(),
                ) == key
            }) {
                duplicate = existing == &entry;
                conflict = !duplicate;
            } else if unique.iter().any(|e: &PortalLogbookEntry| {
                e.tanggal == entry.tanggal
                    && e.jam_mulai == entry.jam_mulai
                    && e.jam_selesai == entry.jam_selesai
            }) {
                conflict = true;
            }
        }

        if duplicate {
            skipped += 1;
        } else if conflict {
            ambiguous += 1;
            unique.push(entry);
        } else {
            unique.push(entry);
        }
    }

    (unique, skipped, ambiguous)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_logbook_history_table() {
        let html = r#"
                        <table border="1">
                            <tbody>
                                <tr><td colspan="10"><b>Data Logbook Kerja Praktek</b></td></tr>
                                <tr>
                                    <td>No</td><td>Tanggal</td><td>Jam Mulai</td><td>Jam Selesai</td>
                                    <td>Kegiatan</td><td>Matakuliah sesuai kegiatan</td><td>File Progres</td>
                                    <td>File Foto</td><td>Cetak</td><td>Hapus</td>
                                </tr>
                                <tr>
                                    <td>1</td><td>28-DEC-26</td><td>08:00</td><td>17:00</td>
                                    <td>Aktivitas contoh pertama</td><td>Sistem Operasi</td>
                                    <td><a href="lihat_file_progres.php?nokplogbook=12345"></a></td>
                                    <td><a href="lihat_file_foto.php?nokplogbook=12345">Lihat</a></td>
                                    <td><a href="cetak_logbook_kp.php?nokplogbook=12345">Cetak</a></td>
                                    <td>&nbsp;</td>
                                </tr>
                                <tr>
                                    <td>2</td><td>29-DEC-26</td><td>08:00</td><td>17:00</td>
                                    <td>Aktivitas contoh kedua</td><td>Sistem Operasi</td>
                                    <td><a href="lihat_file_progres.php?nokplogbook=12346"></a></td>
                                    <td></td><td></td><td>&nbsp;</td>
                                </tr>
                                <tr>
                                    <td>3</td><td>30-DEC-26</td><td>08:00</td><td>17:00</td>
                                    <td>Aktivitas contoh ketiga</td><td>Workshop Basis Data</td>
                                    <td><a href="lihat_file_progres.php?nokplogbook=12347"></a></td>
                                    <td></td><td></td><td></td>
                                </tr>
                            </tbody>
                        </table>
                "#;

        let entries = parse_logbook_html(&Html::parse_document(html)).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].portal_id.as_deref(), Some("12345"));
        assert_eq!(entries[0].tanggal.as_deref(), Some("28-DEC-26"));
        assert_eq!(entries[0].jam_mulai.as_deref(), Some("08:00"));
        assert_eq!(entries[0].jam_selesai.as_deref(), Some("17:00"));
        assert_eq!(entries[0].mata_kuliah.as_deref(), Some("Sistem Operasi"));
        assert_eq!(
            entries[0].file_progres.as_deref(),
            Some("https://online.mis.pens.ac.id/lihat_file_progres.php?nokplogbook=12345")
        );
        assert_eq!(
            entries[0].file_foto.as_deref(),
            Some("https://online.mis.pens.ac.id/lihat_file_foto.php?nokplogbook=12345")
        );
        assert!(entries[1].file_foto.is_none());
        assert_eq!(
            entries[2].mata_kuliah.as_deref(),
            Some("Workshop Basis Data")
        );
    }

    #[test]
    fn rejects_file_links_outside_pens_portal() {
        assert!(safe_portal_file_url("https://example.com/file.pdf").is_none());
        assert!(safe_portal_file_url("javascript:alert(1)").is_none());
    }

    #[test]
    fn normalizes_cas_month_date() {
        assert_eq!(
            normalize_portal_date(Some("28-DEC-26".to_string())).as_deref(),
            Some("2026-12-28")
        );
    }

    #[test]
    fn uses_confirmed_logbook_term_configuration() {
        let term = configured_logbook_term();
        assert_eq!(term.tahun, "2026");
        assert_eq!(term.semester, "2");
        let url = build_logbook_week_url("3224600033", "2026", "2", 7, "0.123").unwrap();
        let params: std::collections::HashMap<String, String> = url
            .query_pairs()
            .map(|(key, value)| (key.into(), value.into()))
            .collect();
        assert_eq!(url.path(), "/entry_logbook_kp1.php");
        assert_eq!(
            params.get("valnrpMahasiswa").map(String::as_str),
            Some("3224600033")
        );
        assert_eq!(params.get("valTahun").map(String::as_str), Some("2026"));
        assert_eq!(params.get("valSemester").map(String::as_str), Some("2"));
        assert_eq!(params.get("valMinggu").map(String::as_str), Some("7"));
        assert_eq!(params.get("sid").map(String::as_str), Some("0.123"));
        assert_eq!(
            LOGBOOK_ACADEMIC_CONTEXT,
            "Tahun Akademik 2026/2027 • Semester 6 (Genap)"
        );
    }

    #[test]
    fn parses_inline_base64_foto_wrapper_html() {
        // Minimal 1x1 PNG encoded as base64 inside the exact MIS PENS wrapper shape.
        let payload = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
        let html = format!(
            r#"<html><head><title>File Foto Laporan</title></head><body>
            <table width="50%"><tr><td>
            <div align="center"><img src="data:image/jpeg;base64,{payload}"></div>
            </td></tr></table></body></html>"#
        );
        let foto = parse_foto_data_uri(&html).unwrap();
        assert_eq!(foto.mime_type, "image/jpeg");
        assert!(!foto.bytes.is_empty());
    }

    #[test]
    fn rejects_empty_or_missing_foto_data_uri() {
        let missing = "<html><body><div>Tidak ada foto</div></body></html>";
        assert!(matches!(
            parse_foto_data_uri(missing),
            Err(PortalError::HtmlChanged(_))
        ));

        let empty = r#"<html><body><img src="data:image/jpeg;base64,"></body></html>"#;
        assert!(matches!(
            parse_foto_data_uri(empty),
            Err(PortalError::NotFound)
        ));
    }

    #[test]
    fn parses_progres_iframe_src_for_empty_and_populated_entries() {
        let empty_html = r#"<html><head><title>File Progres Laporan</title></head><body>
            <div align="center"><iframe src="file_progres/637426." frameborder="0" width="100%" style="height: 43em"/></iframe></div>
            </body></html>"#;
        assert_eq!(
            parse_progres_iframe_src(empty_html).unwrap().as_deref(),
            Some("file_progres/637426.")
        );

        let pdf_html = r#"<html><body><iframe src="file_progres/637426.pdf"></iframe></body></html>"#;
        assert_eq!(
            parse_progres_iframe_src(pdf_html).unwrap().as_deref(),
            Some("file_progres/637426.pdf")
        );
    }

    #[test]
    fn parses_form_context_hidden_ids_and_courses() {
        let html = r#"
            <html><body>
                <input type="hidden" name="kp_daftar" value="998877">
                <input type="hidden" name="mahasiswa" value="112233">
                <select name="matakuliah" id="matakuliah">
                    <option value="" selected>Pilih Matakuliah</option>
                    <option value="210741">TK26045105 - Sistem Operasi</option>
                    <option value="201360">TK042108 - Workshop Basis Data</option>
                </select>
            </body></html>
        "#;
        let ctx = parse_form_context(&Html::parse_document(html));
        assert_eq!(ctx.kp_daftar, "998877");
        assert_eq!(ctx.mahasiswa, "112233");
        assert_eq!(ctx.courses.len(), 2);
        assert_eq!(ctx.courses[0].id, "210741");
        assert_eq!(ctx.courses[0].label, "TK26045105 - Sistem Operasi");
    }

    #[test]
    fn builds_submit_params_and_extracts_alerts() {
        let term = LogbookTerm {
            tahun: "2026".to_string(),
            semester: "2".to_string(),
        };
        let ctx = PortalFormContext {
            kp_daftar: "998877".to_string(),
            mahasiswa: "112233".to_string(),
            courses: vec![],
        };
        let sub = PortalLogbookSubmission {
            minggu: 3,
            tanggal: "2026-12-31".to_string(),
            jam_mulai: "08:00".to_string(),
            jam_selesai: "17:00".to_string(),
            kegiatan: "Integrasi API logbook".to_string(),
            sesuai_kuliah: true,
            matakuliah_id: "210741".to_string(),
            setuju: true,
        };
        let params: std::collections::HashMap<String, String> =
            build_logbook_submit_params("3224600043", &term, &ctx, &sub, "0.555")
                .into_iter()
                .collect();
        assert_eq!(params.get("Simpan").map(String::as_str), Some("1"));
        assert_eq!(params.get("sesuai_kuliah").map(String::as_str), Some("1"));
        assert_eq!(params.get("matakuliah").map(String::as_str), Some("210741"));
        assert_eq!(params.get("Setuju").map(String::as_str), Some("1"));
        assert_eq!(params.get("kp_daftar").map(String::as_str), Some("998877"));

        let alerts = extract_js_alerts(
            "<script>alert('Hapus Data Gagal')</script><script>alert(\"Simpan Data Berhasil\")</script>",
        );
        assert_eq!(alerts, vec!["Hapus Data Gagal", "Simpan Data Berhasil"]);
    }

    #[test]
    fn builds_multipart_body_and_validates_uploads() {
        let body = build_multipart_body(
            "TESTBOUNDARY",
            &[("kirimfile2", "1"), ("kp_daftar", "998877")],
            "fileupload2",
            "foto kegiatan.jpg",
            "image/jpeg",
            b"JPEGDATA",
        );
        let text = String::from_utf8_lossy(&body);
        assert!(text.contains("--TESTBOUNDARY\r\n"));
        assert!(text.contains("name=\"kirimfile2\"\r\n\r\n1\r\n"));
        assert!(text.contains("name=\"fileupload2\"; filename=\"foto_kegiatan.jpg\""));
        assert!(text.contains("Content-Type: image/jpeg\r\n\r\nJPEGDATA\r\n--TESTBOUNDARY--\r\n"));

        assert!(validate_portal_upload(PortalUploadKind::ProgresPdf, "lap.pdf", 1024).is_ok());
        assert!(validate_portal_upload(PortalUploadKind::ProgresPdf, "lap.docx", 1024).is_err());
        assert!(validate_portal_upload(PortalUploadKind::FotoJpg, "foto.jpeg", 2048).is_ok());
        assert!(validate_portal_upload(PortalUploadKind::FotoJpg, "foto.png", 2048).is_err());
        assert!(validate_portal_upload(PortalUploadKind::FotoJpg, "foto.jpg", 600_000).is_err());
    }

    #[test]
    fn detects_deletable_rows_and_builds_delete_url() {
        let html = r##"
            <table>
                <tr>
                    <td>No</td><td>Tanggal</td><td>Jam Mulai</td><td>Jam Selesai</td>
                    <td>Kegiatan</td><td>Matakuliah sesuai kegiatan</td><td>File Progres</td>
                    <td>File Foto</td><td>Cetak</td><td>Hapus</td>
                </tr>
                <tr>
                    <td>1</td><td>30-DEC-26</td><td>08:00</td><td>17:00</td>
                    <td>Entri lama terkunci</td><td>Sistem Operasi</td>
                    <td></td><td><a href="lihat_file_foto.php?nokplogbook=638" target="_blank"></a></td>
                    <td><a href="cetak_logbook_kp.php?nokplogbook=638" target="_blank"><img src="images/print-icon.png" /></a></td>
                    <td>&nbsp;</td>
                </tr>
                <tr>
                    <td>2</td><td>31-DEC-26</td><td>08:00</td><td>17:00</td>
                    <td>Entri hari ini bisa dihapus</td><td>Sistem Operasi</td>
                    <td></td><td><a href="lihat_file_foto.php?nokplogbook=777">Lihat</a></td>
                    <td><a href="cetak_logbook_kp.php?nokplogbook=777" target="_blank"><img src="images/print-icon.png" /></a></td>
                    <td><img src="/images/del.gif" height="12px" width="12px" onClick="hapus_data_logbook('3224600043',2026,2,1,777)"></td>
                </tr>
            </table>
        "##;
        let entries = parse_logbook_html(&Html::parse_document(html)).unwrap();
        assert_eq!(entries.len(), 2);
        assert!(!entries[0].can_delete);
        assert!(entries[0].file_foto.is_none());
        assert_eq!(
            entries[0].cetak_url.as_deref(),
            Some("https://online.mis.pens.ac.id/cetak_logbook_kp.php?nokplogbook=638")
        );
        assert!(entries[1].can_delete);
        assert!(entries[1].file_foto.is_some());
        assert_eq!(entries[1].portal_id.as_deref(), Some("777"));
        let del = entries[1].delete_params.as_ref().unwrap();
        assert_eq!(del.nrp, "3224600043");
        assert_eq!(del.tahun, "2026");
        assert_eq!(del.semester, "2");
        assert_eq!(del.minggu, "1");
        assert_eq!(del.nokplogbook, "777");

        let decoded_cp1252 = decode_html_bytes(&[b'a', b' ', 0x96, b' ', b'b', 0x92]);
        assert_eq!(decoded_cp1252, "a – b’");

        let sheet = parse_cetak_sheet(
            "cetak_logbook_777.html".to_string(),
            r#"<table>
                <tr><td>Nama</td><td>: Budi &lt;Test&gt;</td></tr>
                <tr><td>Kegiatan/Materi</td><td>: Baris 1<br />Baris 2 &amp; &lt;script&gt;alert(1)&lt;/script&gt;</td></tr>
            </table><script>Cetakan()</script>"#,
            None,
            Some("data:image/png;base64,AAA="),
        );
        assert_eq!(sheet.kegiatan, "Baris 1\nBaris 2 & <script>alert(1)</script>");
        assert!(sheet.html.contains("Content-Security-Policy"));
        assert!(!sheet.html.contains("<script>"));
        assert!(sheet.html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(sheet.html.contains("src=\"data:image/png;base64,AAA=\""));

        let url = build_logbook_delete_url("3224600043", "2026", "2", "1", "777", "0.123").unwrap();
        let params: std::collections::HashMap<String, String> = url
            .query_pairs()
            .map(|(k, v)| (k.into(), v.into()))
            .collect();
        assert_eq!(url.path(), "/entry_logbook_kp1.php");
        assert_eq!(params.get("nokplogbook").map(String::as_str), Some("777"));
        assert_eq!(params.get("Hapus").map(String::as_str), Some("1"));
        assert_eq!(params.get("valMinggu").map(String::as_str), Some("1"));
    }
}
