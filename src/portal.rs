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
    pub minggu: Option<String>,
    pub tahun_akademik: Option<String>,
    pub semester: Option<String>,
    pub status: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LogbookTerm {
    tahun: String,
    semester: String,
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
        .timeout(Duration::from_secs(30))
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

pub async fn fetch_logbook_entries(
    client: &Client,
    identity: &StudentIdentity,
    minggu: u32,
) -> Result<Vec<PortalLogbookEntry>, PortalError> {
    let term = configured_logbook_term();
    fetch_logbook_entries_for_term(client, identity, minggu, &term.tahun, &term.semester).await
}

pub async fn fetch_logbook_entries_for_term(
    client: &Client,
    identity: &StudentIdentity,
    minggu: u32,
    tahun: &str,
    semester: &str,
) -> Result<Vec<PortalLogbookEntry>, PortalError> {
    if !(1..=24).contains(&minggu) {
        return Err(PortalError::Parsing(
            "Minggu logbook harus berada pada rentang 1–24".to_string(),
        ));
    }

    let tahun = tahun.trim();
    let semester = semester.trim();
    if tahun.is_empty() || semester.is_empty() {
        return Err(PortalError::Parsing(
            "Tahun dan semester logbook wajib diisi".to_string(),
        ));
    }

    let nrp = identity
        .nrp
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| PortalError::HtmlChanged("NRP akun PENS tidak ditemukan".to_string()))?;
    let sid = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64();
    let week_url = build_logbook_week_url(nrp, tahun, semester, minggu, &format!("{sid:.9}"))?;

    let (status, final_url, html) = send_manual(client, Method::GET, week_url, None).await?;
    let week_doc = ensure_portal_response(status, &final_url, &html)?;
    let mut entries = parse_logbook_html(&week_doc)?;
    for entry in &mut entries {
        entry.minggu = Some(minggu.to_string());
        entry.nrp = Some(nrp.to_string());
        entry.tahun_akademik = Some(tahun.to_string());
        entry.semester = Some(semester.to_string());
    }
    Ok(entries)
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
        let idx_minggu = find(&["minggu"]);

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
            let get_file_link = |idx: Option<usize>| {
                let cell = idx.and_then(|i| row_cells.get(i))?;
                let link_selector = Selector::parse("a[href]").ok()?;
                let href = cell.select(&link_selector).next()?.value().attr("href")?;
                safe_portal_file_url(href)
            };
            let tanggal = get(idx_tanggal);
            let kegiatan = get(idx_kegiatan);
            if tanggal.is_none() || kegiatan.is_none() {
                current_row += 1;
                continue;
            }
            let mut portal_id = tr.value().attr("data-id").map(str::to_string);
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
                file_progres: get_file_link(idx_file_progres),
                file_foto: get_file_link(idx_file_foto),
                minggu: get(idx_minggu),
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
}
