use crate::AppState;
use crate::sync::{fnv1a_64, run_sync_once};
use monitoringkpdotcom::core::monitoring_types::{
    ApiErrorBody, ApiErrorResponse, MonitoringAnnouncementsResponse,
};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;

const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 64 * 1024;

pub struct HttpRequest {
    pub method: String,
    pub path: String,
    pub query: BTreeMap<String, String>,
    pub headers: BTreeMap<String, String>,
}

pub struct HttpResponse {
    pub status: u16,
    pub reason: &'static str,
    pub content_type: &'static str,
    pub etag: Option<String>,
    pub allow: Option<&'static str>,
    pub body: Vec<u8>,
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

    fn json_error(
        status: u16,
        reason: &'static str,
        code: &str,
        message: &str,
        retryable: bool,
    ) -> Self {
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

    fn binary(body: Vec<u8>) -> Self {
        Self {
            status: 200,
            reason: "OK",
            content_type: "application/octet-stream",
            etag: None,
            allow: None,
            body,
        }
    }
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

pub fn parse_http_request(raw: &[u8]) -> Option<HttpRequest> {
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

fn get_logbook_attachment(
    state: &AppState,
    nrp: &str,
    logbook_id: i64,
    kind: &str,
) -> HttpResponse {
    let attachment = match state.db.logbook_attachment(nrp, logbook_id, kind) {
        Ok(Some(attachment)) => attachment,
        Ok(None) => {
            return HttpResponse::json_error(
                404,
                "Not Found",
                "ATTACHMENT_NOT_FOUND",
                "Lampiran belum tersedia di database terpusat. Jalankan sinkronisasi ulang di server untuk memperbarui data.",
                false,
            );
        }
        Err(err) => {
            eprintln!("[API] Lampiran logbook error: {err}");
            return HttpResponse::json_error(
                500,
                "Internal Server Error",
                "INTERNAL",
                "Gagal membaca data lampiran logbook.",
                true,
            );
        }
    };
    let (url, account_index) = attachment;
    let Some(account) = state
        .config
        .accounts
        .iter()
        .find(|account| account.index == account_index)
    else {
        return HttpResponse::json_error(
            503,
            "Service Unavailable",
            "ACCOUNT_UNAVAILABLE",
            "Akun sinkronisasi untuk mahasiswa ini tidak tersedia di server.",
            true,
        );
    };
    let email = account.email.clone();
    let password = account.password.clone();
    let result = (|| {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| format!("Runtime jaringan gagal dibuat: {err}"))?;
        runtime.block_on(async move {
            let client = monitoringkpdotcom::portal::authenticate_pens(&email, &password)
                .await
                .map_err(|err| {
                    format!("Gagal membuka sesi PENS untuk mengambil lampiran: {err}")
                })?;
            match kind {
                "buku-kp" => {
                    match monitoringkpdotcom::portal::fetch_portal_progres(&client, &url)
                        .await
                        .map_err(|err| format!("Gagal mengambil file Buku KP: {err}"))?
                    {
                        monitoringkpdotcom::portal::PortalProgresFile::Empty => {
                            Err("File Buku KP belum tersedia.".to_string())
                        }
                        monitoringkpdotcom::portal::PortalProgresFile::File { bytes, .. } => {
                            Ok(bytes)
                        }
                    }
                }
                "foto" => monitoringkpdotcom::portal::fetch_portal_foto(&client, &url)
                    .await
                    .map(|foto| foto.bytes)
                    .map_err(|err| format!("Gagal mengambil foto logbook: {err}")),
                _ => Err("Jenis lampiran tidak valid.".to_string()),
            }
        })
    })();

    match result {
        Ok(bytes) => HttpResponse::binary(bytes),
        Err(err) => {
            eprintln!("[API] Pengambilan lampiran NRP {nrp} gagal: {err}");
            HttpResponse::json_error(502, "Bad Gateway", "ATTACHMENT_FETCH_FAILED", &err, true)
        }
    }
}

pub fn handle_request(state: &AppState, req: &HttpRequest) -> HttpResponse {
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
                Ok(overview) => {
                    apply_etag(req, HttpResponse::json_stable_etag(200, "OK", &overview))
                }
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
        ("GET", p)
            if p.starts_with("/api/v1/monitoring/students/") && p.ends_with("/attachments") =>
        {
            let parts: Vec<&str> = p.split('/').collect();
            if parts.len() != 9
                || parts[1..4] != ["api", "v1", "monitoring"]
                || parts[4] != "students"
                || parts[6] != "logbooks"
                || parts[8] != "attachments"
            {
                HttpResponse::json_error(
                    404,
                    "Not Found",
                    "NOT_FOUND",
                    "Endpoint lampiran tidak ditemukan.",
                    false,
                )
            } else {
                let nrp = parts[5];
                let id = parts[7].parse::<i64>().ok();
                let kind = req.query.get("kind").map(String::as_str).unwrap_or("");
                if !is_valid_nrp(nrp) || id.is_none() || id.is_some_and(|id| id <= 0) {
                    HttpResponse::json_error(
                        400,
                        "Bad Request",
                        "INVALID_ATTACHMENT",
                        "Parameter lampiran tidak valid.",
                        false,
                    )
                } else if !matches!(kind, "buku-kp" | "foto") {
                    HttpResponse::json_error(
                        400,
                        "Bad Request",
                        "INVALID_ATTACHMENT_KIND",
                        "Jenis lampiran harus buku-kp atau foto.",
                        false,
                    )
                } else {
                    get_logbook_attachment(state, nrp, id.unwrap(), kind)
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

pub fn handle_client(state: &AppState, mut stream: TcpStream) {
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
