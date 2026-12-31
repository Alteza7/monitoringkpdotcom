use crate::portal::http::{ensure_portal_file_response, has_password_input, send_manual_bytes};
use crate::portal::parser::{
    decode_html_bytes, normalize_multiline, normalize_whitespace, safe_portal_file_url,
    sanitize_portal_filename,
};
use crate::portal::types::{
    EXPECTED_APP_HOST, LOGBOOK_URL, PortalCetakSheet, PortalError, PortalFoto, PortalProgresFile,
};
use base64::Engine as _;
use reqwest::{Client, Url};
use scraper::{Html, Selector};

pub(crate) fn parse_foto_data_uri(html: &str) -> Result<PortalFoto, PortalError> {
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

pub(crate) fn parse_progres_iframe_src(html: &str) -> Result<Option<String>, PortalError> {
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
        format!(
            "<p class=\"center\"><em>{}</em></p>",
            escape_html(&sheet.tempat_tanggal_ttd)
        )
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

pub(crate) fn parse_cetak_sheet(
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
