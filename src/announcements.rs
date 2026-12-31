use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pengumuman {
    pub isi: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row: Option<usize>,
}

#[derive(Debug)]
pub enum MutationOutcome {
    Applied(Vec<Pengumuman>),
    AppliedWithoutRefresh(String),
    Rejected(String),
}

#[derive(Debug)]
pub enum SheetResponse {
    Snapshot(std::result::Result<Vec<Pengumuman>, String>),
    Created {
        isi: String,
        outcome: MutationOutcome,
    },
    Deleted {
        index: usize,
        row: usize,
        item: Pengumuman,
        outcome: MutationOutcome,
    },
    Restored {
        index: usize,
        row: usize,
        item: Pengumuman,
        outcome: MutationOutcome,
    },
}

fn endpoint_url() -> Result<reqwest::Url> {
    let _ = dotenvy::dotenv();
    let value = std::env::var("PENGUMUMAN_SHEET_URL")
        .context("Environment variable PENGUMUMAN_SHEET_URL belum diatur")?;
    let url = reqwest::Url::parse(&value).context("PENGUMUMAN_SHEET_URL bukan URL yang valid")?;
    if url.scheme() != "https" {
        bail!("PENGUMUMAN_SHEET_URL harus menggunakan HTTPS");
    }
    Ok(url)
}

fn http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::limited(10))
        .timeout(Duration::from_secs(20))
        .build()
        .context("Gagal membuat HTTP client pengumuman")
}

async fn get_from_url(url: reqwest::Url) -> Result<Vec<Pengumuman>> {
    let response = http_client()?
        .get(url)
        .send()
        .await
        .context("Gagal mengambil pengumuman dari Google Sheets")?
        .error_for_status()
        .context("Google Sheets mengembalikan HTTP error saat membaca pengumuman")?;

    response
        .json()
        .await
        .context("Respons Google Sheets bukan daftar pengumuman JSON yang valid")
}

async fn post_action_to_url(
    url: reqwest::Url,
    payload: serde_json::Value,
    expected_status: &str,
) -> Result<()> {
    let response = http_client()?
        .post(url)
        .json(&payload)
        .send()
        .await
        .context("Gagal mengirim pengumuman ke Google Sheets")?
        .error_for_status()
        .context("Google Sheets mengembalikan HTTP error saat menyimpan pengumuman")?;
    let body: serde_json::Value = response
        .json()
        .await
        .context("Respons Google Sheets bukan JSON yang valid")?;

    match body.get("status").and_then(serde_json::Value::as_str) {
        Some(status) if status == expected_status => Ok(()),
        Some("error") => bail!(
            "Google Sheets menolak pengumuman: {}",
            body.get("message")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("kesalahan tidak dijelaskan")
        ),
        Some(status) => bail!("Status respons Google Sheets tidak dikenal: {status}"),
        None => bail!("Respons Google Sheets tidak memiliki status"),
    }
}

async fn post_to_url(url: reqwest::Url, isi: &str) -> Result<()> {
    post_action_to_url(url, serde_json::json!({ "isi": isi }), "created").await
}

pub async fn get_pengumuman() -> Result<Vec<Pengumuman>> {
    get_from_url(endpoint_url()?).await
}

pub async fn tambah_pengumuman(isi: &str) -> Result<()> {
    if isi.trim().is_empty() {
        bail!("Isi pengumuman tidak boleh kosong");
    }
    post_to_url(endpoint_url()?, isi).await
}

pub async fn hapus_pengumuman(row: usize) -> Result<()> {
    if row < 2 {
        bail!("Nomor baris pengumuman tidak valid");
    }
    post_action_to_url(
        endpoint_url()?,
        serde_json::json!({ "action": "delete", "row": row }),
        "deleted",
    )
    .await
}

pub async fn pulihkan_pengumuman(row: usize, isi: &str) -> Result<()> {
    if row < 2 {
        bail!("Nomor baris pengumuman tidak valid");
    }
    if isi.trim().is_empty() {
        bail!("Isi pengumuman tidak boleh kosong");
    }
    post_action_to_url(
        endpoint_url()?,
        serde_json::json!({ "action": "restore", "row": row, "isi": isi }),
        "restored",
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::thread;

    fn read_request(stream: &mut TcpStream) -> Vec<u8> {
        let mut request = Vec::new();
        let mut chunk = [0; 1024];
        loop {
            let count = stream.read(&mut chunk).unwrap();
            if count == 0 {
                break;
            }
            request.extend_from_slice(&chunk[..count]);
            let text = String::from_utf8_lossy(&request);
            let Some(header_end) = text.find("\r\n\r\n") else {
                continue;
            };
            let content_length = text[..header_end]
                .lines()
                .find_map(|line| {
                    line.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .and_then(|length| length.trim().parse::<usize>().ok())
                })
                .unwrap_or(0);
            if request.len() >= header_end + 4 + content_length {
                break;
            }
        }
        request
    }

    fn serve_once(body: &'static str) -> (reqwest::Url, thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let request = read_request(&mut stream);
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream.write_all(response.as_bytes()).unwrap();
            String::from_utf8(request).unwrap()
        });
        (
            reqwest::Url::parse(&format!("http://{address}/")).unwrap(),
            handle,
        )
    }

    fn serve_redirect(body: &'static str) -> (reqwest::Url, thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let (mut first, _) = listener.accept().unwrap();
            let first_request = read_request(&mut first);
            write!(
                first,
                "HTTP/1.1 302 Found\r\nLocation: http://{address}/redirected\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap();

            let (mut second, _) = listener.accept().unwrap();
            let second_request = read_request(&mut second);
            write!(
                second,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            )
            .unwrap();
            vec![
                String::from_utf8(first_request).unwrap(),
                String::from_utf8(second_request).unwrap(),
            ]
        });
        (
            reqwest::Url::parse(&format!("http://{address}/")).unwrap(),
            handle,
        )
    }

    #[tokio::test]
    async fn get_deserializes_pengumuman() {
        let (url, server) =
            serve_once(r#"[{"isi":"rapat","row":2},{"isi":"jadwal","row":3}]"#);

        let items = get_from_url(url).await.unwrap();

        assert_eq!(
            items,
            vec![
                Pengumuman {
                    isi: "rapat".into(),
                    row: Some(2),
                },
                Pengumuman {
                    isi: "jadwal".into(),
                    row: Some(3),
                }
            ]
        );
        server.join().unwrap();
    }

    #[tokio::test]
    async fn post_sends_isi_as_json() {
        let (url, server) = serve_once(r#"{"status":"created"}"#);

        post_to_url(url, "pengumuman baru").await.unwrap();

        let request = server.join().unwrap();
        let body = request.split("\r\n\r\n").nth(1).unwrap();
        let payload: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(payload, serde_json::json!({ "isi": "pengumuman baru" }));
    }

    #[tokio::test]
    async fn post_follows_redirects() {
        let (url, server) = serve_redirect(r#"{"status":"created"}"#);

        post_to_url(url, "pesan").await.unwrap();

        let requests = server.join().unwrap();
        assert!(requests[0].starts_with("POST / "));
        assert!(requests[1].starts_with("GET /redirected "));
    }

    #[tokio::test]
    async fn post_surfaces_apps_script_error_response() {
        let (url, server) = serve_once(r#"{"status":"error","message":"invalid"}"#);

        let error = post_to_url(url, "pesan").await.unwrap_err();

        assert!(error.to_string().contains("invalid"));
        server.join().unwrap();
    }

    #[tokio::test]
    async fn delete_and_restore_send_row_actions() {
        let (delete_url, delete_server) = serve_once(r#"{"status":"deleted"}"#);
        post_action_to_url(
            delete_url,
            serde_json::json!({ "action": "delete", "row": 4 }),
            "deleted",
        )
        .await
        .unwrap();
        let delete_request = delete_server.join().unwrap();
        let delete_body = delete_request.split("\r\n\r\n").nth(1).unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(delete_body).unwrap(),
            serde_json::json!({ "action": "delete", "row": 4 })
        );

        let (restore_url, restore_server) = serve_once(r#"{"status":"restored"}"#);
        post_action_to_url(
            restore_url,
            serde_json::json!({ "action": "restore", "row": 4, "isi": "pesan" }),
            "restored",
        )
        .await
        .unwrap();
        let restore_request = restore_server.join().unwrap();
        let restore_body = restore_request.split("\r\n\r\n").nth(1).unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(restore_body).unwrap(),
            serde_json::json!({ "action": "restore", "row": 4, "isi": "pesan" })
        );
    }
}
