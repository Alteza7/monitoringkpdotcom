use crate::portal::types::{
    EXPECTED_APP_HOST, LOGBOOK_PORTAL_SEMESTER, LOGBOOK_PORTAL_YEAR, LogbookTerm,
    PortalCourseOption, PortalDeleteParams, PortalError, PortalFormContext, PortalLogbookEntry,PortalCatatan
};
use reqwest::Url;
use scraper::{Html, Selector};

pub fn normalize_whitespace(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn configured_logbook_term() -> LogbookTerm {
    LogbookTerm {
        tahun: LOGBOOK_PORTAL_YEAR.to_string(),
        semester: LOGBOOK_PORTAL_SEMESTER.to_string(),
    }
}

pub(crate) fn parse_form_context(doc: &Html) -> PortalFormContext {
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
    ctx.catatan = parse_catatan(doc);
    ctx
}

fn parse_catatan(doc: &Html) -> Vec<PortalCatatan> {
    let (Ok(table_sel), Ok(tr_sel), Ok(cell_sel)) = (
        Selector::parse("table"),
        Selector::parse("tr"),
        Selector::parse("th, td"),
    ) else {
        return Vec::new();
    };

    doc.select(&table_sel)
        // lewati tabel pembungkus layout
        .filter(|table| table.select(&table_sel).all(|t| t.id() == table.id()))
        .filter_map(|table| {
            let mut rows = table.select(&tr_sel).map(|tr| {
                tr.select(&cell_sel)
                    .map(|c| normalize_whitespace(&c.text().collect::<String>()))
                    .filter(|t| !t.is_empty())
                    .collect::<Vec<_>>()
            });
            let judul = rows.next()?.join(" ");
            if !judul.to_lowercase().starts_with("catatan") {
                return None;
            }
            Some(PortalCatatan {
                judul,
                baris: rows.filter(|r| !r.is_empty()).collect(),
            })
        })
        .collect()
}

pub(crate) fn extract_js_alerts(html: &str) -> Vec<String> {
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

pub(crate) fn parse_hapus_onclick(html: &str) -> Option<PortalDeleteParams> {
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

pub(crate) fn parse_logbook_html(doc: &Html) -> Result<Vec<PortalLogbookEntry>, PortalError> {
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
                    let has_text =
                        !normalize_whitespace(&anchor.text().collect::<String>()).is_empty();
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

pub(crate) fn sanitize_portal_filename(name: &str) -> String {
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

pub(crate) fn decode_html_bytes(bytes: &[u8]) -> String {
    if let Ok(utf8) = std::str::from_utf8(bytes) {
        return utf8.to_string();
    }
    // Windows-1252 fallback for legacy IIS pages.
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

pub(crate) fn normalize_multiline(raw_html: &str) -> String {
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

pub(crate) fn safe_portal_file_url(href: &str) -> Option<String> {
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
    use crate::portal::files::{parse_cetak_sheet, parse_foto_data_uri, parse_progres_iframe_src};
    use crate::portal::logbook::{
        build_logbook_delete_url, build_logbook_submit_params, build_logbook_week_url,
        build_multipart_body, validate_portal_upload,
    };
    use crate::portal::types::{
        LOGBOOK_ACADEMIC_CONTEXT, PortalLogbookSubmission, PortalUploadKind,
    };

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
            catatan: vec![],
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
