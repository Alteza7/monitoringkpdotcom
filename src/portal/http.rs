use crate::portal::types::{EXPECTED_APP_HOST, EXPECTED_LOGIN_HOST, LOGIN_URL, PortalError};
use reqwest::{Client, Method, StatusCode, Url, redirect::Policy};
use scraper::{Html, Selector};
use std::time::Duration;

pub(crate) fn has_password_input(doc: &Html) -> bool {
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

pub(crate) async fn send_manual(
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

pub(crate) fn ensure_portal_response(
    status: StatusCode,
    url: &Url,
    html: &str,
) -> Result<Html, PortalError> {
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

pub(crate) async fn send_manual_with_referer(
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

pub(crate) async fn send_manual_multipart(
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

pub(crate) async fn send_manual_bytes(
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

pub(crate) fn ensure_portal_file_response(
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
