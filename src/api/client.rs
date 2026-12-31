use crate::core::monitoring_types::{
    ApiErrorResponse, MonitoringAttachmentKind, MonitoringOverviewResponse,
    MonitoringStudentLogbooksResponse,
};
use reqwest::{Client, StatusCode, Url};
use std::time::Duration;

pub const DEFAULT_API_BASE_URL: &str = "http://127.0.0.1:8787";

pub enum FetchOutcome<T> {
    Updated { data: T, etag: Option<String> },
    NotModified,
}

pub struct MonitoringAttachment {
    pub content_type: Option<String>,
    pub bytes: Vec<u8>,
}

/// Membaca alamat publik Monitoring API (bukan kredensial rahasia).
pub fn configured_base_url() -> String {
    std::env::var("MONITORING_API_URL")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| {
            Url::parse(s)
                .is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some())
        })
        .unwrap_or_else(|| DEFAULT_API_BASE_URL.to_string())
}

fn build_client() -> Result<Client, String> {
    Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent("monitoringkpdotcom/0.1")
        .build()
        .map_err(|err| format!("Gagal membuat klien HTTP Monitoring API: {err}"))
}

fn parse_error_message(status: StatusCode, body: &str) -> String {
    if let Ok(parsed) = serde_json::from_str::<ApiErrorResponse>(body) {
        if !parsed.error.message.trim().is_empty() {
            return parsed.error.message;
        }
    }
    format!("Monitoring API mengembalikan HTTP {}.", status.as_u16())
}

fn format_network_error(base_url: &str, err: reqwest::Error) -> String {
    if err.is_connect() {
        format!(
            "Monitoring API di {base_url} belum dapat dijangkau. Pastikan server `monitoring_api` sedang berjalan."
        )
    } else if err.is_timeout() {
        "Permintaan ke Monitoring API melebihi batas waktu.".to_string()
    } else {
        format!("Gagal menghubungi Monitoring API: {err}")
    }
}

pub async fn fetch_overview(
    base_url: &str,
    etag: Option<&str>,
) -> Result<FetchOutcome<MonitoringOverviewResponse>, String> {
    let url = Url::parse(&format!("{base_url}/api/v1/monitoring/overview"))
        .map_err(|err| format!("URL Monitoring API tidak valid: {err}"))?;
    let client = build_client()?;
    let mut req = client.get(url);
    if let Some(tag) = etag {
        req = req.header(reqwest::header::IF_NONE_MATCH, tag);
    }
    let resp = req
        .send()
        .await
        .map_err(|err| format_network_error(base_url, err))?;
    let status = resp.status();
    if status == StatusCode::NOT_MODIFIED {
        return Ok(FetchOutcome::NotModified);
    }
    let new_etag = resp
        .headers()
        .get(reqwest::header::ETAG)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let body = resp
        .text()
        .await
        .map_err(|err| format!("Gagal membaca respons Monitoring API: {err}"))?;
    if !status.is_success() {
        return Err(parse_error_message(status, &body));
    }
    let data: MonitoringOverviewResponse = serde_json::from_str(&body)
        .map_err(|err| format!("Format respons Monitoring API tidak sesuai: {err}"))?;
    Ok(FetchOutcome::Updated {
        data,
        etag: new_etag,
    })
}

pub async fn fetch_student_logbooks(
    base_url: &str,
    nrp: &str,
    minggu: Option<u32>,
    query: &str,
    limit: usize,
) -> Result<MonitoringStudentLogbooksResponse, String> {
    if nrp.trim().is_empty() || !nrp.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("NRP mahasiswa tidak valid.".to_string());
    }
    let mut url = Url::parse(&format!(
        "{base_url}/api/v1/monitoring/students/{nrp}/logbooks"
    ))
    .map_err(|err| format!("URL endpoint logbook tidak valid: {err}"))?;
    {
        let mut qp = url.query_pairs_mut();
        qp.append_pair("sort", "desc");
        qp.append_pair("page", "1");
        qp.append_pair("limit", &limit.clamp(1, 200).to_string());
        if let Some(week) = minggu {
            qp.append_pair("minggu", &week.to_string());
        }
        let q = query.trim();
        if !q.is_empty() {
            qp.append_pair("q", q);
        }
    }
    let client = build_client()?;
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|err| format_network_error(base_url, err))?;
    let status = resp.status();
    let body = resp
        .text()
        .await
        .map_err(|err| format!("Gagal membaca respons logbook: {err}"))?;
    if !status.is_success() {
        return Err(parse_error_message(status, &body));
    }
    serde_json::from_str(&body).map_err(|err| format!("Format respons logbook tidak sesuai: {err}"))
}

pub async fn fetch_logbook_attachment(
    base_url: &str,
    nrp: &str,
    logbook_id: i64,
    kind: MonitoringAttachmentKind,
) -> Result<MonitoringAttachment, String> {
    if nrp.trim().is_empty() || !nrp.bytes().all(|b| b.is_ascii_alphanumeric()) || logbook_id <= 0 {
        return Err("Parameter lampiran logbook tidak valid.".to_string());
    }
    let kind = match kind {
        MonitoringAttachmentKind::BukuKp => "buku-kp",
        MonitoringAttachmentKind::Foto => "foto",
    };
    let mut url = Url::parse(&format!(
        "{base_url}/api/v1/monitoring/students/{nrp}/logbooks/{logbook_id}/attachments"
    ))
    .map_err(|err| format!("URL endpoint lampiran tidak valid: {err}"))?;
    url.query_pairs_mut().append_pair("kind", kind);
    let client = build_client()?;
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|err| format_network_error(base_url, err))?;
    let status = resp.status();
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let bytes = resp
        .bytes()
        .await
        .map_err(|err| format!("Gagal membaca lampiran logbook: {err}"))?
        .to_vec();
    if !status.is_success() {
        return Err(parse_error_message(
            status,
            std::str::from_utf8(&bytes).unwrap_or(""),
        ));
    }
    Ok(MonitoringAttachment {
        content_type,
        bytes,
    })
}
