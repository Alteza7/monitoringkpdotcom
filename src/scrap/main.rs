use reqwest::{Client, Method, StatusCode, Url, redirect::Policy};
use scraper::{Html, Selector};
use std::env;
use std::process::ExitCode;
use std::time::Duration;

const LOGIN_URL: &str = "https://login.pens.ac.id/cas/login?service=https%3A%2F%2Fonline.mis.pens.ac.id%2Findex.php%3FLogin%3D1%26halAwal%3D1";
const LOGBOOK_URL: &str = "https://online.mis.pens.ac.id/mEntry_Logbook_KP1.php";
const ENTRY_LOGBOOK_URL: &str = "https://online.mis.pens.ac.id/entry_logbook_kp1.php";
const EXPECTED_LOGIN_HOST: &str = "login.pens.ac.id";
const EXPECTED_APP_HOST: &str = "online.mis.pens.ac.id";
const MAX_REDIRECTS: usize = 10;

fn sanitize_url(url: &Url) -> String {
    let host = url.host_str().unwrap_or("<unknown>");
    let mut path = url.path().to_string();
    // Redact servlet session id path parameters such as ;jsessionid=...
    if let Some(pos) = path.to_ascii_lowercase().find(";jsessionid=") {
        let rest_start = path[pos..].find('/').map(|i| pos + i);
        match rest_start {
            Some(end) => path.replace_range(pos..end, ";jsessionid=<REDACTED>"),
            None => path.replace_range(pos.., ";jsessionid=<REDACTED>"),
        }
    }
    let query_keys: Vec<String> = url
        .query_pairs()
        .map(|(k, _)| format!("{}=<REDACTED>", k))
        .collect();
    if query_keys.is_empty() {
        format!("{}://{}{}", url.scheme(), host, path)
    } else {
        format!(
            "{}://{}{}?{}",
            url.scheme(),
            host,
            path,
            query_keys.join("&")
        )
    }
}

fn detect_captcha_or_otp(doc: &Html) -> Option<String> {
    let widget_checks: &[(&str, &str)] = &[
        (".g-recaptcha", "reCAPTCHA widget (.g-recaptcha)"),
        (".h-captcha", "hCaptcha widget (.h-captcha)"),
        (".cf-turnstile", "Cloudflare Turnstile (.cf-turnstile)"),
        ("iframe[src*=\"recaptcha\"]", "reCAPTCHA iframe"),
        ("iframe[src*=\"hcaptcha\"]", "hCaptcha iframe"),
        ("iframe[src*=\"turnstile\"]", "Turnstile iframe"),
        ("input[name*=\"captcha\" i]", "input CAPTCHA"),
        ("img[src*=\"captcha\" i]", "gambar CAPTCHA"),
        ("input[name*=\"otp\" i]", "input OTP"),
        ("input[name*=\"totp\" i]", "input TOTP"),
        (
            "input[autocomplete=\"one-time-code\"]",
            "input OTP (one-time-code)",
        ),
    ];
    for (css, label) in widget_checks {
        if let Ok(sel) = Selector::parse(css) {
            if doc.select(&sel).next().is_some() {
                return Some((*label).to_string());
            }
        }
    }
    None
}

fn find_passive_captcha_mentions(html: &str) -> Vec<&'static str> {
    let lower = html.to_ascii_lowercase();
    let mut found = Vec::new();
    for needle in [
        "recaptcha",
        "hcaptcha",
        "turnstile",
        "captcha",
        "one-time-password",
        "totp",
    ] {
        if lower.contains(needle) {
            found.push(needle);
        }
    }
    found
}

fn extract_title(doc: &Html) -> String {
    let sel = Selector::parse("title").expect("valid selector");
    doc.select(&sel)
        .next()
        .map(|el| el.text().collect::<String>().trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "<tanpa judul>".to_string())
}

fn has_password_input(doc: &Html) -> bool {
    let sel = Selector::parse("input[type=\"password\"]").expect("valid selector");
    doc.select(&sel).next().is_some()
}

fn has_logout_indicator(doc: &Html) -> bool {
    let a_sel = Selector::parse("a").expect("valid selector");
    for el in doc.select(&a_sel) {
        let href = el.value().attr("href").unwrap_or("").to_ascii_lowercase();
        let text = el.text().collect::<String>().to_ascii_lowercase();
        if href.contains("logout")
            || href.contains("keluar")
            || text.contains("logout")
            || text.contains("log out")
            || text.contains("keluar")
            || text.contains("sign out")
        {
            return true;
        }
    }
    false
}

fn extract_cas_error(doc: &Html) -> Option<String> {
    for selector_str in ["#msg.errors", ".errors", "#status.errors", ".alert-danger"] {
        if let Ok(sel) = Selector::parse(selector_str) {
            if let Some(el) = doc.select(&sel).next() {
                let text = el
                    .text()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                if !text.is_empty() {
                    return Some(text);
                }
            }
        }
    }
    None
}

async fn send_and_follow(
    client: &Client,
    initial_method: Method,
    initial_url: Url,
    initial_form: Option<Vec<(String, String)>>,
    step_label: &str,
) -> Result<(StatusCode, Url, String, Vec<String>), String> {
    let mut method = initial_method;
    let mut url = initial_url;
    let mut form_body = initial_form;
    let mut trail = Vec::new();

    for hop in 0..=MAX_REDIRECTS {
        let mut req = client.request(method.clone(), url.clone());
        if let Some(ref params) = form_body {
            req = req.form(params);
        }

        let resp = req.send().await.map_err(|e| {
            format!(
                "[{}] Gagal mengirim request ke {}: {}",
                step_label,
                sanitize_url(&url),
                e
            )
        })?;

        let status = resp.status();
        trail.push(format!("{} -> {}", status.as_u16(), sanitize_url(&url)));

        if status.is_redirection() {
            if hop == MAX_REDIRECTS {
                return Err(format!(
                    "[{}] Melebihi batas maksimum {} redirect.",
                    step_label, MAX_REDIRECTS
                ));
            }
            let location = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .ok_or_else(|| {
                    format!(
                        "[{}] Redirect {} tanpa header Location.",
                        step_label, status
                    )
                })?
                .to_str()
                .map_err(|_| format!("[{}] Header Location tidak valid.", step_label))?;

            let next_url = url
                .join(location)
                .map_err(|e| format!("[{}] Gagal mem-parsing URL redirect: {}", step_label, e))?;

            match status {
                StatusCode::MOVED_PERMANENTLY | StatusCode::FOUND | StatusCode::SEE_OTHER => {
                    method = Method::GET;
                    form_body = None;
                }
                StatusCode::TEMPORARY_REDIRECT | StatusCode::PERMANENT_REDIRECT => {}
                _ => {
                    method = Method::GET;
                    form_body = None;
                }
            }
            url = next_url;
            continue;
        }

        let body = resp
            .text()
            .await
            .map_err(|e| format!("[{}] Gagal membaca body respons: {}", step_label, e))?;
        return Ok((status, url, body, trail));
    }

    Err(format!("[{}] Alur redirect tidak selesai.", step_label))
}

async fn run() -> Result<(), String> {
    dotenvy::dotenv().ok();

    let email = env::var("PENS_EMAIL")
        .map_err(|_| "Variabel PENS_EMAIL tidak ditemukan di .env / environment.".to_string())?
        .trim()
        .to_string();
    let password = env::var("PENS_PASSWORD")
        .map_err(|_| "Variabel PENS_PASSWORD tidak ditemukan di .env / environment.".to_string())?
        .trim()
        .to_string();

    if email.is_empty() || password.is_empty() {
        return Err("PENS_EMAIL atau PENS_PASSWORD kosong di .env.".to_string());
    }

    let start_url = Url::parse(LOGIN_URL).map_err(|e| format!("URL login tidak valid: {}", e))?;
    if start_url.host_str() != Some(EXPECTED_LOGIN_HOST) {
        return Err(format!(
            "Berhenti: domain awal bukan {}, melainkan {:?}.",
            EXPECTED_LOGIN_HOST,
            start_url.host_str()
        ));
    }

    let client = Client::builder()
        .cookie_store(true)
        .redirect(Policy::none())
        .timeout(Duration::from_secs(30))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .build()
        .map_err(|e| format!("Gagal membangun HTTP client: {}", e))?;

    println!("1) Mengambil halaman login CAS...");
    let (get_status, login_page_url, login_html, get_trail) =
        send_and_follow(&client, Method::GET, start_url, None, "GET login").await?;

    for line in &get_trail {
        println!("   [GET]  {}", line);
    }

    if login_page_url.host_str() != Some(EXPECTED_LOGIN_HOST) {
        return Err(format!(
            "Berhenti: halaman login mengarah ke domain tak terduga: {:?}.",
            login_page_url.host_str()
        ));
    }
    if !get_status.is_success() {
        return Err(format!(
            "Berhenti: halaman login mengembalikan status HTTP {}.",
            get_status
        ));
    }

    let login_doc = Html::parse_document(&login_html);
    if let Some(challenge) = detect_captcha_or_otp(&login_doc) {
        return Err(format!(
            "Berhenti: terdeteksi {} pada halaman login. Silakan selesaikan secara manual.",
            challenge
        ));
    }

    let (action_url, method_str, form_fields, hidden_names) = {
        let doc = &login_doc;
        let form_sel = Selector::parse("form#fm1").expect("valid selector");
        let form = doc
            .select(&form_sel)
            .next()
            .ok_or_else(|| "Form login `form#fm1` tidak ditemukan di halaman CAS.".to_string())?;

        let method_str = form
            .value()
            .attr("method")
            .unwrap_or("get")
            .to_ascii_uppercase();
        if method_str != "POST" {
            return Err(format!(
                "Method form tak terduga: {} (diharapkan POST).",
                method_str
            ));
        }

        let action_attr = form
            .value()
            .attr("action")
            .ok_or_else(|| "Atribut `action` tidak ditemukan pada `form#fm1`.".to_string())?;
        let action_url = login_page_url
            .join(action_attr)
            .map_err(|e| format!("Gagal membentuk URL action form: {}", e))?;

        if action_url.host_str() != Some(EXPECTED_LOGIN_HOST) {
            return Err(format!(
                "Berhenti: action form mengarah ke domain tak terduga: {:?}.",
                action_url.host_str()
            ));
        }

        let hidden_sel = Selector::parse("input[type=\"hidden\"]").expect("valid selector");
        let mut fields: Vec<(String, String)> = Vec::new();
        let mut hidden_names: Vec<String> = Vec::new();

        fields.push(("username".to_string(), email));
        fields.push(("password".to_string(), password));

        for hidden in form.select(&hidden_sel) {
            if let Some(name) = hidden.value().attr("name") {
                let value = hidden.value().attr("value").unwrap_or("").to_string();
                hidden_names.push(name.to_string());
                fields.push((name.to_string(), value));
            }
        }

        let submit_sel = Selector::parse("input[type=\"submit\"][name]").expect("valid selector");
        if let Some(submit) = form.select(&submit_sel).next() {
            if let Some(name) = submit.value().attr("name") {
                let value = submit.value().attr("value").unwrap_or("").to_string();
                fields.push((name.to_string(), value));
            }
        }

        (action_url, method_str, fields, hidden_names)
    };

    println!(
        "2) Form terdeteksi: form#fm1 | method={} | action={}",
        method_str,
        sanitize_url(&action_url)
    );
    println!("   Field tersembunyi diambil ulang: {:?}", hidden_names);
    println!("3) Mengirim form login (maksimal 1 percobaan)...");

    let (post_status, final_url, final_html, post_trail) = send_and_follow(
        &client,
        Method::POST,
        action_url,
        Some(form_fields),
        "POST login",
    )
    .await?;

    println!("   Urutan redirect (disanitasi):");
    for line in &post_trail {
        println!("   [FLOW] {}", line);
    }

    let final_doc = Html::parse_document(&final_html);
    if let Some(challenge) = detect_captcha_or_otp(&final_doc) {
        return Err(format!(
            "Berhenti: terdeteksi {} setelah mengirim form login. Silakan lanjutkan secara manual.",
            challenge
        ));
    }
    let passive_mentions = find_passive_captcha_mentions(&final_html);
    if !passive_mentions.is_empty() {
        println!(
            "   [INFO] Kata kunci terdeteksi pasif di HTML (tanpa widget/input challenge aktif): {:?}",
            passive_mentions
        );
    }

    let final_title = extract_title(&final_doc);
    let final_host = final_url.host_str().unwrap_or("<unknown>");
    let still_has_password = has_password_input(&final_doc);
    let has_logout = has_logout_indicator(&final_doc);

    if final_host == EXPECTED_LOGIN_HOST || still_has_password {
        let cas_error = extract_cas_error(&final_doc)
            .unwrap_or_else(|| "Kredensial ditolak atau sesi login tidak diterima.".to_string());
        return Err(format!(
            "Login GAGAL setelah 1 percobaan (status {}, host {}). Pesan server: {}",
            post_status, final_host, cas_error
        ));
    }

    if final_host != EXPECTED_APP_HOST {
        return Err(format!(
            "Status login tidak pasti: berakhir di host tak terduga {} (status {}, judul: {}).",
            final_host, post_status, final_title
        ));
    }

    if !post_status.is_success() {
        return Err(format!(
            "Berakhir di {} tetapi status HTTP tidak sukses: {}.",
            final_host, post_status
        ));
    }

    println!("4) Login BERHASIL terverifikasi!");
    println!("   Status akhir   : {}", post_status);
    println!("   URL akhir      : {}", sanitize_url(&final_url));
    println!("   Judul halaman  : {}", final_title);
    println!(
        "   Indikator logout: {}",
        if has_logout {
            "ada"
        } else {
            "tidak terdeteksi"
        }
    );

    // Pengecekan GET read-only ke halaman Logbook KP1 (tanpa mengirim form atau mengubah data)
    println!("\n5) Membuka halaman Logbook KP1 (GET read-only)...");
    let logbook_url =
        Url::parse(LOGBOOK_URL).map_err(|e| format!("URL logbook tidak valid: {}", e))?;
    let (lb_status, lb_final_url, lb_html, lb_trail) =
        send_and_follow(&client, Method::GET, logbook_url, None, "GET logbook").await?;

    for line in &lb_trail {
        println!("   [GET]  {}", line);
    }

    let lb_host = lb_final_url.host_str().unwrap_or("<unknown>");
    let lb_doc = Html::parse_document(&lb_html);
    let lb_title = extract_title(&lb_doc);

    if lb_host == EXPECTED_LOGIN_HOST || has_password_input(&lb_doc) {
        return Err(format!(
            "Sesi tidak berlaku di halaman logbook: diarahkan ke {} (status {}).",
            lb_host, lb_status
        ));
    }

    println!("   Status akhir   : {}", lb_status);
    println!("   URL akhir      : {}", sanitize_url(&lb_final_url));
    println!("   Judul halaman  : {}", lb_title);
    println!("   Ukuran HTML    : {} bytes", lb_html.len());

    let lb_link_sel = Selector::parse("a[href]").expect("valid selector");
    let mut lb_links = Vec::new();
    for link in lb_doc.select(&lb_link_sel) {
        let text = link
            .text()
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let href = link.value().attr("href").unwrap_or("");
        let lower = format!("{} {}", text, href).to_ascii_lowercase();
        if lower.contains("logbook") || lower.contains("kp1") {
            lb_links.push(format!("{} -> {}", text, href));
        }
    }
    println!("   [LINK] Referensi logbook di halaman:");
    if lb_links.is_empty() {
        println!("     (tidak ada link dengan kata logbook/KP1)");
    } else {
        for link in lb_links.iter().take(20) {
            println!("     - {}", link);
        }
    }

    println!("\n   [ALT] Membuka endpoint entry_logbook_kp1.php secara read-only...");
    let entry_url = Url::parse(ENTRY_LOGBOOK_URL)
        .map_err(|e| format!("URL entry logbook tidak valid: {}", e))?;
    let (entry_status, entry_final_url, entry_html, entry_trail) =
        send_and_follow(&client, Method::GET, entry_url, None, "GET entry logbook").await?;
    for line in &entry_trail {
        println!("     [GET] {}", line);
    }
    let entry_doc = Html::parse_document(&entry_html);
    let entry_title = extract_title(&entry_doc);
    let entry_host = entry_final_url.host_str().unwrap_or("<unknown>");
    println!("     Status akhir: {}", entry_status);
    println!("     URL akhir: {}", sanitize_url(&entry_final_url));
    println!("     Judul halaman: {}", entry_title);
    println!("     Ukuran HTML: {} bytes", entry_html.len());
    if entry_host == EXPECTED_LOGIN_HOST || has_password_input(&entry_doc) {
        println!("     [SESSION] Endpoint mengarah ke halaman login CAS.");
    } else {
        let entry_tr_count = entry_doc
            .select(&Selector::parse("tr").expect("valid selector"))
            .count();
        let entry_table_count = entry_doc
            .select(&Selector::parse("table").expect("valid selector"))
            .count();
        println!(
            "     [STRUCTURE] table={} tr={} form={}",
            entry_table_count,
            entry_tr_count,
            entry_doc
                .select(&Selector::parse("form").expect("valid selector"))
                .count()
        );

        let entry_cell_sel = Selector::parse("th, td").expect("valid selector");
        let entry_tr_sel = Selector::parse("tr").expect("valid selector");
        let mut entry_row_count = 0usize;
        for tr in entry_doc.select(&entry_tr_sel) {
            let cells: Vec<String> = tr
                .select(&entry_cell_sel)
                .map(|c| {
                    c.text()
                        .collect::<String>()
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .filter(|t| !t.is_empty())
                .collect();
            if !cells.is_empty() {
                entry_row_count += 1;
                if entry_row_count <= 30 {
                    let line = cells.join(" | ");
                    let truncated: String = line.chars().take(220).collect();
                    println!("     TR{:02}: {}", entry_row_count, truncated);
                }
            }
        }

        let entry_control_sel =
            Selector::parse("input, select, textarea, button").expect("valid selector");
        let mut control_count = 0usize;
        println!("     [CONTROLS]");
        for el in entry_doc.select(&entry_control_sel) {
            control_count += 1;
            let tag = el.value().name();
            let type_attr = el.value().attr("type").unwrap_or("-");
            let name = el.value().attr("name").unwrap_or("");
            let id = el.value().attr("id").unwrap_or("");
            let value = el.value().attr("value").unwrap_or("");
            if type_attr.eq_ignore_ascii_case("hidden") {
                println!("       - <{}> type=hidden name={:?} id={:?}", tag, name, id);
            } else if control_count <= 40 {
                println!(
                    "       - <{}> type={} name={:?} id={:?} value={:?}",
                    tag, type_attr, name, id, value
                );
            }
        }
        println!("       Total controls: {}", control_count);

        if let Some(body) = entry_doc
            .select(&Selector::parse("body").expect("valid selector"))
            .next()
        {
            let text = body
                .text()
                .collect::<String>()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let preview: String = text.chars().take(1000).collect();
            println!("     [BODY TEXT]: {}", preview);
        }
    }

    println!("\n7) Pengecekan singkat di halaman dashboard (index.php):");
    let dash_link_sel = Selector::parse("a[href]").expect("valid selector");
    let mut dash_links = Vec::new();
    for link in final_doc.select(&dash_link_sel) {
        let text = link
            .text()
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let href = link.value().attr("href").unwrap_or("");
        if !text.is_empty() || !href.is_empty() {
            dash_links.push(format!("{} -> {}", text, href));
        }
    }
    println!("   [LINK] Jumlah link dashboard={}", dash_links.len());
    for link in dash_links.iter().take(40) {
        println!("     - {}", link);
    }

    Ok(())
}

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("ERROR: {}", err);
            ExitCode::FAILURE
        }
    }
}
