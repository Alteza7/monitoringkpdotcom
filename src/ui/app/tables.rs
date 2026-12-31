use super::{PortalTableAction, today};
use crate::ui::theme;
use eframe::egui::{self, Color32, RichText, Stroke, Vec2};
use monitoringkpdotcom::portal;

pub(crate) fn render_bordered_kv_table(
    ui: &mut egui::Ui,
    title: &str,
    rows: &[(&str, &str)],
    label_width: f32,
    text_color: Color32,
    header_color: Color32,
    bg_color: Color32,
    header_bg: Color32,
    border_color: Color32,
) {
    let total_width = ui.available_width().max(label_width + 180.0);
    let border = Stroke::new(1.0, border_color);
    let pad_x = 12.0;
    let pad_y = 8.0;
    let label_col_w = label_width.min((total_width * 0.38).max(110.0));
    let colon_w = 14.0;
    let value_col_w = (total_width - label_col_w).max(120.0);
    let text_wrap_w = (value_col_w - pad_x * 2.0 - colon_w).max(40.0);
    let label_wrap_w = (label_col_w - pad_x * 2.0).max(40.0);
    let body_font = egui::FontId::proportional(12.5);
    let hdr_font = egui::FontId::proportional(13.0);

    let (hdr_h, row_layouts): (
        f32,
        Vec<(std::sync::Arc<egui::Galley>, std::sync::Arc<egui::Galley>, f32)>,
    ) = ui.fonts_mut(|fonts| {
        let hdr_galley = fonts.layout(
            title.to_string(),
            hdr_font.clone(),
            header_color,
            (total_width - pad_x * 2.0).max(60.0),
        );
        let hdr_h = hdr_galley.size().y + pad_y * 2.0;

        let rows_out = rows
            .iter()
            .map(|(k, raw_v)| {
                let v = if raw_v.trim().is_empty() {
                    "—"
                } else {
                    raw_v.trim()
                };
                let kg = fonts.layout((*k).to_string(), body_font.clone(), text_color, label_wrap_w);
                let vg = fonts.layout(v.to_string(), body_font.clone(), text_color, text_wrap_w);
                let h = kg.size().y.max(vg.size().y) + pad_y * 2.0;
                (kg, vg, h)
            })
            .collect();
        (hdr_h, rows_out)
    });

    let total_height = hdr_h + row_layouts.iter().map(|(_, _, h)| *h).sum::<f32>();
    let (table_rect, _) =
        ui.allocate_exact_size(Vec2::new(total_width, total_height), egui::Sense::hover());
    let painter = ui.painter_at(table_rect);

    painter.rect_filled(table_rect, egui::CornerRadius::same(2), bg_color);

    let hdr_rect = egui::Rect::from_min_size(table_rect.min, Vec2::new(total_width, hdr_h));
    painter.rect_filled(hdr_rect, egui::CornerRadius::same(0), header_bg);
    {
        let mut hdr_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(hdr_rect.shrink2(Vec2::new(pad_x, pad_y)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        hdr_ui.set_clip_rect(hdr_rect.intersect(ui.clip_rect()));
        hdr_ui.label(RichText::new(title).size(13.0).strong().color(header_color));
    }
    painter.hline(hdr_rect.x_range(), hdr_rect.bottom(), border);

    let div_x = table_rect.left() + label_col_w;
    let mut y = hdr_rect.bottom();
    for (idx, (kg, vg, row_h)) in row_layouts.into_iter().enumerate() {
        let row_rect = egui::Rect::from_min_size(
            egui::pos2(table_rect.left(), y),
            Vec2::new(total_width, row_h),
        );
        painter.galley(
            egui::pos2(row_rect.left() + pad_x, row_rect.top() + pad_y),
            kg,
            text_color,
        );
        painter.text(
            egui::pos2(div_x + pad_x, row_rect.top() + pad_y),
            egui::Align2::LEFT_TOP,
            ":",
            body_font.clone(),
            text_color,
        );
        painter.galley(
            egui::pos2(div_x + pad_x + colon_w, row_rect.top() + pad_y),
            vg,
            text_color,
        );
        painter.vline(div_x, row_rect.y_range(), border);
        if idx + 1 < rows.len() {
            painter.hline(row_rect.x_range(), row_rect.bottom(), border);
        }
        y += row_h;
    }

    painter.rect_stroke(
        table_rect,
        egui::CornerRadius::same(2),
        border,
        egui::StrokeKind::Inside,
    );
}

fn durasi_menit(mulai: &str, selesai: &str) -> Option<u32> {
    let menit = |s: &str| {
        let (h, m) = s.trim().split_once(':')?;
        Some(h.parse::<u32>().ok()? * 60 + m.get(..2)?.parse::<u32>().ok()?)
    };
    menit(selesai)?.checked_sub(menit(mulai)?)
}

pub(super) fn render_ringkasan(
    ui: &mut egui::Ui,
    entries: Option<&[portal::PortalLogbookEntry]>,
    week: u32,
) {
    let (hari_ini, jumlah, jam) = match entries {
        None => ("…".to_string(), "…".to_string(), "…".to_string()),
        Some(entries) => {
            let now = today();
            let sudah = entries.iter().any(|e| {
                portal::normalize_portal_date(e.tanggal.clone()).as_deref() == Some(now.as_str())
            });
            let menit: u32 = entries
                .iter()
                .filter_map(|e| durasi_menit(e.jam_mulai.as_deref()?, e.jam_selesai.as_deref()?))
                .sum();
            (
                if sudah { "Sudah diisi" } else { "Belum ada" }.to_string(),
                entries.len().to_string(),
                format!("{:.1}", f64::from(menit) / 60.0),
            )
        }
    };
    let judul_entri = format!("Entri minggu {week}");
    ui.columns(3, |cols| {
        for (col, (judul, nilai)) in cols.iter_mut().zip([
            ("Logbook hari ini", hari_ini),
            (judul_entri.as_str(), jumlah),
            ("Total jam", jam),
        ]) {
            theme::window_card(col, judul, None, |ui| {
                ui.label(RichText::new(nilai).size(22.0).strong().color(theme::text()));
            });
        }
    });
}

fn compute_column_spans(total_width: f32, specs: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let fixed_sum: f32 = specs.iter().map(|(f, _)| *f).sum();
    let flex_sum: f32 = specs.iter().map(|(_, w)| *w).sum();
    let leftover = (total_width - fixed_sum).max(0.0);
    let mut x = 0.0;
    specs
        .iter()
        .map(|(fixed, weight)| {
            let w = if *fixed > 0.0 {
                *fixed
            } else if flex_sum > 0.0 {
                leftover * (*weight / flex_sum)
            } else {
                0.0
            };
            let span = (x, w);
            x += w;
            span
        })
        .collect()
}

pub(super) fn render_portal_logbook_table(
    ui: &mut egui::Ui,
    entries: &[portal::PortalLogbookEntry],
    progres_loading_url: Option<&str>,
    action_busy: bool,
) -> Option<PortalTableAction> {
    if entries.is_empty() {
        ui.label(
            RichText::new("Tidak ada entry logbook PENS yang cocok.")
                .size(13.0)
                .color(theme::dim()),
        );
        return None;
    }

    let mut action = None;
    let min_table_width = 860.0_f32;
    let available = ui.available_width();
    let table_width = available.max(min_table_width);
    let need_scroll = available + 1.0 < min_table_width;

    let col_specs: [(f32, f32); 9] = [
        (44.0, 0.0),
        (102.0, 0.0),
        (108.0, 0.0),
        (0.0, 3.0),
        (0.0, 1.15),
        (82.0, 0.0),
        (82.0, 0.0),
        (82.0, 0.0),
        (82.0, 0.0),
    ];
    let headers = [
        ("No", egui::Align::Center),
        ("Tanggal", egui::Align::Center),
        ("Jam", egui::Align::Center),
        ("Kegiatan", egui::Align::LEFT),
        ("Mata kuliah", egui::Align::LEFT),
        ("Progres", egui::Align::Center),
        ("Foto", egui::Align::Center),
        ("Cetak", egui::Align::Center),
        ("Hapus", egui::Align::Center),
    ];

    let cell_pad_x = 10.0;
    let row_pad_y = 12.0;
    let header_h = 38.0;
    let min_row_h = 48.0;
    let btn_size = Vec2::new(62.0, 26.0);
    let border = Stroke::new(1.0, theme::border());
    let divider = Stroke::new(0.75, theme::border());
    let body_font = egui::FontId::proportional(12.5);
    let meta_font = egui::FontId::proportional(12.0);
    let hdr_font = egui::FontId::proportional(11.5);

    let mut draw_table = |ui: &mut egui::Ui| {
        let spans = compute_column_spans(table_width, &col_specs);
        let kegiatan_wrap_w = (spans[3].1 - cell_pad_x * 2.0).max(60.0);
        let matkul_wrap_w = (spans[4].1 - cell_pad_x * 2.0).max(60.0);

        struct MeasuredRow {
            jam: String,
            title: String,
            kegiatan_g: std::sync::Arc<egui::Galley>,
            matkul_g: std::sync::Arc<egui::Galley>,
            height: f32,
        }

        let measured: Vec<MeasuredRow> = ui.fonts_mut(|fonts| {
            entries
                .iter()
                .map(|entry| {
                    let jam = match (entry.jam_mulai.as_deref(), entry.jam_selesai.as_deref()) {
                        (Some(start), Some(end)) => format!("{start}–{end}"),
                        (Some(start), None) => start.to_string(),
                        (None, Some(end)) => end.to_string(),
                        (None, None) => "—".to_string(),
                    };
                    let title = format!(
                        "{} • {}",
                        entry.tanggal.as_deref().unwrap_or("Logbook"),
                        truncate_chars(entry.kegiatan.as_deref().unwrap_or("Entri"), 44)
                    );
                    let kegiatan_text = entry.kegiatan.as_deref().unwrap_or("—").to_string();
                    let matkul_text = entry
                        .mata_kuliah
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or("—")
                        .to_string();
                    let kegiatan_g =
                        fonts.layout(kegiatan_text, body_font.clone(), theme::text(), kegiatan_wrap_w);
                    let matkul_g =
                        fonts.layout(matkul_text, meta_font.clone(), theme::muted(), matkul_wrap_w);
                    let content_h = kegiatan_g.size().y.max(matkul_g.size().y).max(btn_size.y);
                    let height = (content_h + row_pad_y * 2.0).max(min_row_h);
                    MeasuredRow {
                        jam,
                        title,
                        kegiatan_g,
                        matkul_g,
                        height,
                    }
                })
                .collect()
        });

        let total_h = header_h + measured.iter().map(|r| r.height).sum::<f32>();
        let (table_rect, _) =
            ui.allocate_exact_size(Vec2::new(table_width, total_h), egui::Sense::hover());
        let painter = ui.painter_at(table_rect);
        let radius = egui::CornerRadius::same(6);
        painter.rect_filled(table_rect, radius, theme::surface_top());

        let hdr_rect = egui::Rect::from_min_size(table_rect.min, Vec2::new(table_width, header_h));
        painter.rect_filled(
            hdr_rect,
            egui::CornerRadius {
                nw: 6,
                ne: 6,
                sw: 0,
                se: 0,
            },
            theme::surface_bottom(),
        );
        for (idx, (header, align)) in headers.into_iter().enumerate() {
            let (dx, w) = spans[idx];
            let x = match align {
                egui::Align::Center => table_rect.left() + dx + w * 0.5,
                egui::Align::Max => table_rect.left() + dx + w - cell_pad_x,
                _ => table_rect.left() + dx + cell_pad_x,
            };
            let anchor = match align {
                egui::Align::Center => egui::Align2::CENTER_CENTER,
                egui::Align::Max => egui::Align2::RIGHT_CENTER,
                _ => egui::Align2::LEFT_CENTER,
            };
            painter.text(
                egui::pos2(x, hdr_rect.center().y),
                anchor,
                header,
                hdr_font.clone(),
                theme::muted(),
            );
        }
        painter.hline(hdr_rect.x_range(), hdr_rect.bottom(), border);

        let mut y = hdr_rect.bottom();
        for (index, (entry, row)) in entries.iter().zip(measured.into_iter()).enumerate() {
            let row_rect = egui::Rect::from_min_size(
                egui::pos2(table_rect.left(), y),
                Vec2::new(table_width, row.height),
            );
            let row_bg = if index % 2 == 1 {
                theme::surface_bottom()
            } else {
                theme::surface_top()
            };
            let row_radius = if index + 1 == entries.len() {
                egui::CornerRadius {
                    nw: 0,
                    ne: 0,
                    sw: 6,
                    se: 6,
                }
            } else {
                egui::CornerRadius::ZERO
            };
            painter.rect_filled(row_rect, row_radius, row_bg);

            painter.text(
                egui::pos2(table_rect.left() + spans[0].0 + spans[0].1 * 0.5, row_rect.center().y),
                egui::Align2::CENTER_CENTER,
                format!("{}", index + 1),
                meta_font.clone(),
                theme::dim(),
            );
            painter.text(
                egui::pos2(table_rect.left() + spans[1].0 + spans[1].1 * 0.5, row_rect.center().y),
                egui::Align2::CENTER_CENTER,
                entry.tanggal.as_deref().unwrap_or("—"),
                meta_font.clone(),
                theme::text(),
            );
            painter.text(
                egui::pos2(table_rect.left() + spans[2].0 + spans[2].1 * 0.5, row_rect.center().y),
                egui::Align2::CENTER_CENTER,
                row.jam,
                meta_font.clone(),
                theme::muted(),
            );
            let k_y = row_rect.center().y - row.kegiatan_g.size().y * 0.5;
            painter.galley(
                egui::pos2(table_rect.left() + spans[3].0 + cell_pad_x, k_y),
                row.kegiatan_g,
                theme::text(),
            );
            let m_y = row_rect.center().y - row.matkul_g.size().y * 0.5;
            painter.galley(
                egui::pos2(table_rect.left() + spans[4].0 + cell_pad_x, m_y),
                row.matkul_g,
                theme::muted(),
            );

            let action_cell = |col_idx: usize,
                               ui: &mut egui::Ui,
                               render: &mut dyn FnMut(&mut egui::Ui)| {
                let (dx, w) = spans[col_idx];
                let cell_rect = egui::Rect::from_center_size(
                    egui::pos2(table_rect.left() + dx + w * 0.5, row_rect.center().y),
                    Vec2::new(btn_size.x, btn_size.y),
                );
                let mut cell_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(cell_rect)
                        .layout(egui::Layout::centered_and_justified(
                            egui::Direction::LeftToRight,
                        )),
                );
                cell_ui.set_clip_rect(row_rect.intersect(ui.clip_rect()));
                render(&mut cell_ui);
            };

            if let Some(url) = entry.file_progres.as_deref() {
                let is_loading = progres_loading_url == Some(url);
                let label = if is_loading { "…" } else { "Ambil" };
                let title = row.title.clone();
                let mut draw_btn = |ui: &mut egui::Ui| {
                    if ui
                        .add_enabled(
                            !is_loading,
                            egui::Button::new(RichText::new(label).size(11.5)).min_size(btn_size),
                        )
                        .on_hover_text("Ambil file progres lewat sesi CAS tanpa membuka browser")
                        .clicked()
                    {
                        action = Some(PortalTableAction::OpenProgres {
                            url: url.to_string(),
                            title: title.clone(),
                        });
                    }
                };
                action_cell(5, ui, &mut draw_btn);
            } else {
                painter.text(
                    egui::pos2(table_rect.left() + spans[5].0 + spans[5].1 * 0.5, row_rect.center().y),
                    egui::Align2::CENTER_CENTER,
                    "—",
                    meta_font.clone(),
                    theme::dim(),
                );
            }

            if let Some(url) = entry.file_foto.as_deref() {
                let title = row.title.clone();
                let mut draw_btn = |ui: &mut egui::Ui| {
                    if ui
                        .add(egui::Button::new(RichText::new("Lihat").size(11.5)).min_size(btn_size))
                        .on_hover_text("Buka foto langsung di dalam aplikasi")
                        .clicked()
                    {
                        action = Some(PortalTableAction::OpenFoto {
                            url: url.to_string(),
                            title: title.clone(),
                        });
                    }
                };
                action_cell(6, ui, &mut draw_btn);
            } else {
                painter.text(
                    egui::pos2(table_rect.left() + spans[6].0 + spans[6].1 * 0.5, row_rect.center().y),
                    egui::Align2::CENTER_CENTER,
                    "—",
                    meta_font.clone(),
                    theme::dim(),
                );
            }

            if let Some(url) = entry.cetak_url.as_deref() {
                let is_loading = progres_loading_url == Some(url);
                let label = if is_loading { "…" } else { "Cetak" };
                let portal_id = entry.portal_id.clone();
                let title = row.title.clone();
                let mut draw_btn = |ui: &mut egui::Ui| {
                    if ui
                        .add_enabled(
                            !is_loading && !action_busy,
                            egui::Button::new(RichText::new(label).size(11.5)).min_size(btn_size),
                        )
                        .on_hover_text(
                            "Simpan lembar cetak FM.BIMA.KP-03 HTML mandiri (logo inline)",
                        )
                        .clicked()
                    {
                        action = Some(PortalTableAction::OpenCetak {
                            url: url.to_string(),
                            portal_id: portal_id.clone(),
                            title: title.clone(),
                        });
                    }
                };
                action_cell(7, ui, &mut draw_btn);
            } else {
                painter.text(
                    egui::pos2(table_rect.left() + spans[7].0 + spans[7].1 * 0.5, row_rect.center().y),
                    egui::Align2::CENTER_CENTER,
                    "—",
                    meta_font.clone(),
                    theme::dim(),
                );
            }

            if let (true, Some(portal_id)) = (entry.can_delete, entry.portal_id.as_deref()) {
                let del_params = entry.delete_params.clone();
                let title = row.title.clone();
                let mut draw_btn = |ui: &mut egui::Ui| {
                    if ui
                        .add_enabled(
                            !action_busy,
                            egui::Button::new(RichText::new("Hapus").size(11.5)).min_size(btn_size),
                        )
                        .on_hover_text("Hapus entri logbook ini dari MIS PENS")
                        .clicked()
                    {
                        action = Some(PortalTableAction::DeleteEntry {
                            portal_id: portal_id.to_string(),
                            delete_params: del_params.clone(),
                            title: title.clone(),
                        });
                    }
                };
                action_cell(8, ui, &mut draw_btn);
            } else {
                painter.text(
                    egui::pos2(table_rect.left() + spans[8].0 + spans[8].1 * 0.5, row_rect.center().y),
                    egui::Align2::CENTER_CENTER,
                    "—",
                    meta_font.clone(),
                    theme::dim(),
                );
            }

            if index + 1 < entries.len() {
                painter.hline(row_rect.x_range(), row_rect.bottom(), divider);
            }
            y += row.height;
        }

        for (dx, _) in spans.iter().skip(1) {
            painter.vline(
                table_rect.left() + *dx,
                table_rect.y_range(),
                Stroke::new(0.5, theme::border()),
            );
        }

        painter.rect_stroke(table_rect, radius, border, egui::StrokeKind::Inside);
    };

    if need_scroll {
        egui::ScrollArea::horizontal()
            .id_salt("portal_logbook_scroll")
            .auto_shrink([false, true])
            .show(ui, |ui| draw_table(ui));
    } else {
        draw_table(ui);
    }

    action
}

pub(crate) fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}...")
    } else {
        collected
    }
}
