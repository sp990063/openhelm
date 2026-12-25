use chrono::{Datelike, Duration, NaiveDate};
use flate2::write::ZlibEncoder;
use flate2::Compression;
use openhelm_core::CoreError;
use openhelm_db::{WorkPackageHydratedRow, WorkPackageRelationRow, WpBaselineSnapshot};
use pdf_writer::types::{CidFontType, FontFlags, SystemInfo, UnicodeCmap};
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref, Str};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;
use std::sync::OnceLock;
use subsetter::{subset, GlyphRemapper};
use ttf_parser::{Face, GlyphId};

static EMBEDDED_FONT_BYTES: &[u8] =
    include_bytes!("../../assets/fonts/NotoSansHK-Regular.ttf");
static OVERRIDE_FONT_BYTES: OnceLock<Option<Vec<u8>>> = OnceLock::new();

fn load_font_bytes() -> &'static [u8] {
    let custom = OVERRIDE_FONT_BYTES.get_or_init(|| {
        std::env::var("OPENHELM_PDF_FONT_PATH")
            .ok()
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .and_then(|p| std::fs::read(p).ok())
    });
    custom.as_deref().unwrap_or(EMBEDDED_FONT_BYTES)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GanttZoomMode {
    Day,
    Week,
    Month,
    Quarter,
}

impl GanttZoomMode {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "day" => Some(Self::Day),
            "week" => Some(Self::Week),
            "month" => Some(Self::Month),
            "quarter" => Some(Self::Quarter),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Day => "Day",
            Self::Week => "Week",
            Self::Month => "Month",
            Self::Quarter => "Quarter",
        }
    }
}

pub struct GanttPdfInput<'a> {
    pub title: &'a str,
    pub mode: GanttZoomMode,
    pub page_width_pt: f32,
    pub show_baselines: bool,
    pub items: &'a [WorkPackageHydratedRow],
    pub relations: &'a [WorkPackageRelationRow],
    pub baselines_by_wp: &'a HashMap<i64, Vec<WpBaselineSnapshot>>,
    pub milestone_type_ids: &'a HashSet<i64>,
    pub range_from: Option<NaiveDate>,
    pub range_to: Option<NaiveDate>,
}

struct TaskRenderRow<'a> {
    wp: &'a WorkPackageHydratedRow,
    start: NaiveDate,
    due: NaiveDate,
    depth: i32,
    is_milestone: bool,
    baseline_dates: Option<(NaiveDate, NaiveDate)>,
    id_label: String,
    subject_label: String,
    date_label: String,
}

struct FontSubsetContext {
    subset_ttf: Vec<u8>,
    cmap_bytes: Vec<u8>,
    widths_1000: Vec<f32>,
    char_to_remapped: HashMap<char, u16>,
    ascent_1000: f32,
    descent_1000: f32,
    cap_height_1000: f32,
    bbox_1000: Rect,
}

pub fn render_gantt_pdf(input: &GanttPdfInput<'_>) -> Result<Vec<u8>, CoreError> {
    if input.items.is_empty() {
        return Err(CoreError::validation(
            "No dated work packages found in the specified range for Gantt PDF export",
        ));
    }

    let mut rows = Vec::with_capacity(input.items.len());
    let mut min_date: Option<NaiveDate> = input.range_from;
    let mut max_date: Option<NaiveDate> = input.range_to;

    for wp in input.items {
        let Some((s, d)) = effective_wp_dates(wp) else {
            continue;
        };
        let baseline_dates = if input.show_baselines {
            input
                .baselines_by_wp
                .get(&wp.id)
                .and_then(|snaps| snaps.first())
                .and_then(|snap| {
                    if !snap.existed {
                        return None;
                    }
                    match (snap.start_date, snap.due_date) {
                        (Some(bs), Some(bd)) => Some((bs.min(bd), bs.max(bd))),
                        (Some(bs), None) => Some((bs, bs)),
                        (None, Some(bd)) => Some((bd, bd)),
                        (None, None) => None,
                    }
                })
        } else {
            None
        };

        min_date = Some(min_date.map_or(s, |m| m.min(s)));
        max_date = Some(max_date.map_or(d, |m| m.max(d)));
        if let Some((bs, bd)) = baseline_dates {
            min_date = Some(min_date.map_or(bs, |m| m.min(bs)));
            max_date = Some(max_date.map_or(bd, |m| m.max(bd)));
        }

        let is_milestone = input.milestone_type_ids.contains(&wp.type_id);
        let date_label = if s == d {
            s.format("%Y-%m-%d").to_string()
        } else {
            format!("{}..{}", s.format("%m-%d"), d.format("%m-%d"))
        };

        rows.push(TaskRenderRow {
            wp,
            start: s,
            due: d,
            depth: wp.depth.max(0),
            is_milestone,
            baseline_dates,
            id_label: format!("#{}", wp.id),
            subject_label: wp.subject.clone(),
            date_label,
        });
    }

    if rows.is_empty() {
        return Err(CoreError::validation(
            "No dated work packages found in the specified range for Gantt PDF export",
        ));
    }

    let raw_min = min_date.unwrap_or_else(|| rows[0].start);
    let raw_max = max_date.unwrap_or_else(|| rows[0].due);
    let (chart_start, chart_end) = expand_chart_bounds(raw_min, raw_max, input.mode);
    let total_days = ((chart_end - chart_start).num_days() + 1).max(1) as f32;

    let page_w = input.page_width_pt.clamp(640.0, 4000.0);
    let page_h = 595.0_f32;
    let margin = 24.0_f32;
    let usable_w = page_w - margin * 2.0;
    let header_h = 40.0_f32;
    let tl_header_h = 30.0_f32;
    let footer_h = 18.0_f32;
    let row_h = 22.0_f32;

    let body_h = page_h - margin * 2.0 - header_h - tl_header_h - footer_h;
    let rows_per_page = (body_h / row_h).floor().max(1.0) as usize;
    let page_count = rows.len().div_ceil(rows_per_page).max(1);

    let left_w = (usable_w * 0.36).clamp(240.0, 340.0);
    let id_col_w = 38.0_f32;
    let date_col_w = 78.0_f32;
    let subject_col_w = (left_w - id_col_w - date_col_w - 8.0).max(100.0);
    let right_x = margin + left_w;
    let right_w = usable_w - left_w;

    let ticks = build_timeline_ticks(chart_start, chart_end, input.mode);
    let header_subtitle = format!(
        "Scale: {} | Range: {} .. {} | Tasks: {}{}",
        input.mode.label(),
        chart_start.format("%Y-%m-%d"),
        chart_end.format("%Y-%m-%d"),
        rows.len(),
        if input.show_baselines {
            " | Baseline: On"
        } else {
            ""
        }
    );

    // Collect every character rendered into the PDF for exact font subsetting + ToUnicode CMap
    let mut all_text_chars = String::with_capacity(2048);
    all_text_chars.push_str(input.title);
    all_text_chars.push_str(&header_subtitle);
    all_text_chars.push_str("ID Subject Dates Task Milestone Baseline ...");
    for tick in &ticks {
        all_text_chars.push_str(&tick.tier1_label);
        all_text_chars.push_str(&tick.tier2_label);
    }
    for r in &rows {
        all_text_chars.push_str(&r.id_label);
        all_text_chars.push_str(&r.subject_label);
        all_text_chars.push_str(&r.date_label);
    }
    for p in 1..=page_count {
        all_text_chars.push_str(&format!("Page {p} / {page_count}"));
    }

    let font_ctx = build_font_subset(&all_text_chars)?;

    let mut pdf = Pdf::new();
    let catalog_id = Ref::new(1);
    let pages_id = Ref::new(2);
    let type0_id = Ref::new(3);
    let cid_id = Ref::new(4);
    let desc_id = Ref::new(5);
    let font_stream_id = Ref::new(6);
    let cmap_id = Ref::new(7);

    let mut next_ref = 8_i32;
    let mut page_ids = Vec::with_capacity(page_count);
    let mut page_contents: Vec<(Ref, Ref, Vec<u8>)> = Vec::with_capacity(page_count);

    // Map wp_id -> (global_row_index, start, due, is_milestone)
    let mut wp_row_lookup: HashMap<i64, (usize, &TaskRenderRow<'_>)> = HashMap::new();
    for (idx, r) in rows.iter().enumerate() {
        wp_row_lookup.insert(r.wp.id, (idx, r));
    }

    for page_idx in 0..page_count {
        let page_id = Ref::new(next_ref);
        next_ref += 1;
        let content_id = Ref::new(next_ref);
        next_ref += 1;
        page_ids.push(page_id);

        let start_row = page_idx * rows_per_page;
        let end_row = (start_row + rows_per_page).min(rows.len());
        let page_rows = &rows[start_row..end_row];

        let mut gfx = Content::new();
        let mut text_ops = Vec::<u8>::with_capacity(4096);

        let top_y = page_h - margin;
        let tl_top_y = top_y - header_h;
        let grid_top_y = tl_top_y - tl_header_h;
        let grid_bottom_y = grid_top_y - (page_rows.len() as f32) * row_h;

        // 1. Header background & title
        gfx.save_state();
        gfx.set_fill_rgb(0.102, 0.404, 0.639); // #1A67A3 OpenHelm primary
        gfx.rect(margin, top_y - 4.0, usable_w, 3.0);
        gfx.fill_nonzero();
        gfx.restore_state();

        append_cid_text(
            &mut text_ops,
            13.0,
            margin,
            top_y - 18.0,
            (0.06, 0.09, 0.16),
            input.title,
            &font_ctx.char_to_remapped,
        );
        append_cid_text(
            &mut text_ops,
            8.0,
            margin,
            top_y - 31.0,
            (0.35, 0.42, 0.50),
            &header_subtitle,
            &font_ctx.char_to_remapped,
        );

        // Legend in top-right
        let legend_x = page_w - margin - 210.0;
        let legend_y = top_y - 26.0;
        gfx.save_state();
        gfx.set_fill_rgb(0.102, 0.404, 0.639);
        gfx.rect(legend_x, legend_y, 10.0, 6.0);
        gfx.fill_nonzero();
        append_cid_text(
            &mut text_ops,
            7.0,
            legend_x + 13.0,
            legend_y + 0.5,
            (0.25, 0.30, 0.38),
            "Task",
            &font_ctx.char_to_remapped,
        );
        // Milestone diamond
        let mx = legend_x + 48.0;
        let my = legend_y + 3.0;
        gfx.set_fill_rgb(0.85, 0.47, 0.02);
        gfx.move_to(mx, my + 4.0);
        gfx.line_to(mx + 4.0, my);
        gfx.line_to(mx, my - 4.0);
        gfx.line_to(mx - 4.0, my);
        gfx.close_path();
        gfx.fill_nonzero();
        append_cid_text(
            &mut text_ops,
            7.0,
            mx + 7.0,
            legend_y + 0.5,
            (0.25, 0.30, 0.38),
            "Milestone",
            &font_ctx.char_to_remapped,
        );
        if input.show_baselines {
            gfx.set_fill_rgb(0.60, 0.65, 0.72);
            gfx.rect(legend_x + 115.0, legend_y + 1.0, 10.0, 4.0);
            gfx.fill_nonzero();
            append_cid_text(
                &mut text_ops,
                7.0,
                legend_x + 128.0,
                legend_y + 0.5,
                (0.25, 0.30, 0.38),
                "Baseline",
                &font_ctx.char_to_remapped,
            );
        }
        gfx.restore_state();

        // 2. Table & Timeline Headers
        gfx.save_state();
        gfx.set_fill_rgb(0.95, 0.96, 0.98);
        gfx.rect(margin, grid_top_y, usable_w, tl_header_h);
        gfx.fill_nonzero();
        gfx.set_stroke_rgb(0.80, 0.84, 0.88);
        gfx.set_line_width(0.75);
        gfx.rect(margin, grid_bottom_y, usable_w, tl_header_h + (page_rows.len() as f32) * row_h);
        gfx.stroke();
        // Divider between left table and right timeline
        gfx.move_to(right_x, tl_top_y);
        gfx.line_to(right_x, grid_bottom_y);
        gfx.stroke();
        // Horizontal separator below header
        gfx.move_to(margin, grid_top_y);
        gfx.line_to(margin + usable_w, grid_top_y);
        gfx.stroke();
        // Horizontal separator between timeline tier1 & tier2
        gfx.move_to(right_x, grid_top_y + tl_header_h * 0.5);
        gfx.line_to(margin + usable_w, grid_top_y + tl_header_h * 0.5);
        gfx.stroke();
        gfx.restore_state();

        // Left column headers
        let col_hdr_y = grid_top_y + 10.0;
        append_cid_text(
            &mut text_ops,
            7.5,
            margin + 4.0,
            col_hdr_y,
            (0.25, 0.30, 0.38),
            "ID",
            &font_ctx.char_to_remapped,
        );
        append_cid_text(
            &mut text_ops,
            7.5,
            margin + id_col_w + 4.0,
            col_hdr_y,
            (0.25, 0.30, 0.38),
            "Subject",
            &font_ctx.char_to_remapped,
        );
        append_cid_text(
            &mut text_ops,
            7.5,
            right_x - date_col_w + 4.0,
            col_hdr_y,
            (0.25, 0.30, 0.38),
            "Dates",
            &font_ctx.char_to_remapped,
        );

        // 3. Timeline vertical gridlines & labels
        let day_to_x = |d: NaiveDate| -> f32 {
            let offset = (d - chart_start).num_days() as f32;
            right_x + (offset / total_days) * right_w
        };

        let mut last_tier1_x = -1000.0_f32;
        let mut last_tier2_x = -1000.0_f32;
        gfx.save_state();
        gfx.set_line_width(0.4);
        for tick in &ticks {
            let tx = day_to_x(tick.date);
            if tx < right_x - 0.5 || tx > right_x + right_w + 0.5 {
                continue;
            }
            gfx.set_stroke_rgb(0.89, 0.91, 0.94);
            gfx.move_to(tx, grid_top_y + tl_header_h * 0.5);
            gfx.line_to(tx, grid_bottom_y);
            gfx.stroke();

            if !tick.tier1_label.is_empty() && tx - last_tier1_x >= 38.0 && tx + 28.0 < right_x + right_w {
                append_cid_text(
                    &mut text_ops,
                    7.0,
                    tx + 2.0,
                    grid_top_y + tl_header_h * 0.5 + 4.0,
                    (0.20, 0.25, 0.33),
                    &tick.tier1_label,
                    &font_ctx.char_to_remapped,
                );
                last_tier1_x = tx;
            }
            if !tick.tier2_label.is_empty() && tx - last_tier2_x >= 16.0 && tx + 10.0 < right_x + right_w {
                append_cid_text(
                    &mut text_ops,
                    6.5,
                    tx + 2.0,
                    grid_top_y + 4.0,
                    (0.35, 0.42, 0.50),
                    &tick.tier2_label,
                    &font_ctx.char_to_remapped,
                );
                last_tier2_x = tx;
            }
        }
        gfx.restore_state();

        // 4. Rows + Task Bars + Baselines
        for (local_idx, r) in page_rows.iter().enumerate() {
            let row_top = grid_top_y - (local_idx as f32) * row_h;
            let row_bot = row_top - row_h;

            gfx.save_state();
            if local_idx % 2 == 1 {
                gfx.set_fill_rgb(0.98, 0.99, 1.0);
                gfx.rect(margin + 0.5, row_bot + 0.5, usable_w - 1.0, row_h - 0.5);
                gfx.fill_nonzero();
            }
            gfx.set_stroke_rgb(0.92, 0.94, 0.96);
            gfx.set_line_width(0.4);
            gfx.move_to(margin, row_bot);
            gfx.line_to(margin + usable_w, row_bot);
            gfx.stroke();
            gfx.restore_state();

            let text_y = row_bot + 7.5;
            append_cid_text(
                &mut text_ops,
                7.0,
                margin + 4.0,
                text_y,
                (0.40, 0.46, 0.55),
                &r.id_label,
                &font_ctx.char_to_remapped,
            );

            let indent = (r.depth.min(6) as f32) * 8.0;
            let avail_subj_w = (subject_col_w - indent).max(60.0);
            let (subj_font_size, fitted_subject) = fit_and_truncate_text(
                &r.subject_label,
                7.5,
                4.5,
                avail_subj_w,
                &font_ctx,
            );
            append_cid_text(
                &mut text_ops,
                subj_font_size,
                margin + id_col_w + 4.0 + indent,
                text_y,
                (0.08, 0.12, 0.18),
                &fitted_subject,
                &font_ctx.char_to_remapped,
            );

            append_cid_text(
                &mut text_ops,
                6.5,
                right_x - date_col_w + 4.0,
                text_y,
                (0.35, 0.42, 0.50),
                &r.date_label,
                &font_ctx.char_to_remapped,
            );

            // Baseline shadow bar (when enabled)
            if let Some((bs, bd)) = r.baseline_dates {
                let bx0 = day_to_x(bs).max(right_x);
                let bx1 = day_to_x(bd + Duration::days(1)).min(right_x + right_w);
                let bw = (bx1 - bx0).max(3.0);
                gfx.save_state();
                gfx.set_fill_rgb(0.62, 0.67, 0.74);
                gfx.rect(bx0, row_bot + 2.5, bw, 4.0);
                gfx.fill_nonzero();
                gfx.restore_state();
            }

            // Current task bar or milestone diamond
            let x0 = day_to_x(r.start).clamp(right_x, right_x + right_w - 2.0);
            let x1 = day_to_x(r.due + Duration::days(1)).clamp(x0 + 4.0, right_x + right_w);
            let (cr, cg, cb) = parse_hex_color(&r.wp.type_color);

            if r.is_milestone {
                let cx = ((x0 + x1) * 0.5).clamp(right_x + 5.0, right_x + right_w - 5.0);
                let cy = row_bot + row_h * 0.54;
                let half = 5.0_f32;
                gfx.save_state();
                gfx.set_fill_rgb(0.85, 0.47, 0.02);
                gfx.move_to(cx, cy + half);
                gfx.line_to(cx + half, cy);
                gfx.line_to(cx, cy - half);
                gfx.line_to(cx - half, cy);
                gfx.close_path();
                gfx.fill_nonzero();
                gfx.restore_state();
            } else {
                let bar_w = (x1 - x0).max(4.0);
                let bar_y = if r.baseline_dates.is_some() {
                    row_bot + 8.5
                } else {
                    row_bot + 6.0
                };
                let bar_h = if r.baseline_dates.is_some() {
                    9.0
                } else {
                    10.5
                };
                gfx.save_state();
                gfx.set_fill_rgb(cr, cg, cb);
                gfx.rect(x0, bar_y, bar_w, bar_h);
                gfx.fill_nonzero();

                // Progress overlay
                let done_pct = (r.wp.done_ratio.clamp(0, 100) as f32) / 100.0;
                if done_pct > 0.0 {
                    gfx.set_fill_rgb(cr * 0.72, cg * 0.72, cb * 0.72);
                    gfx.rect(x0, bar_y, (bar_w * done_pct).max(1.5), bar_h);
                    gfx.fill_nonzero();
                }
                gfx.restore_state();
            }
        }

        // 5. Dependency arrows (same-page arrows + cross-page outgoing/incoming connectors)
        gfx.save_state();
        gfx.set_stroke_rgb(0.38, 0.44, 0.52);
        gfx.set_fill_rgb(0.38, 0.44, 0.52);
        gfx.set_line_width(0.8);
        for rel in input.relations {
            let (pred_id, succ_id) = match rel.relation_type.as_str() {
                "precedes" | "blocks" => (rel.from_id, rel.to_id),
                "follows" => (rel.to_id, rel.from_id),
                _ => continue,
            };
            let Some(&(pred_idx, pred_row)) = wp_row_lookup.get(&pred_id) else {
                continue;
            };
            let Some(&(succ_idx, succ_row)) = wp_row_lookup.get(&succ_id) else {
                continue;
            };

            let pred_on_page = pred_idx >= start_row && pred_idx < end_row;
            let succ_on_page = succ_idx >= start_row && succ_idx < end_row;

            if pred_on_page && succ_on_page {
                let pred_local = pred_idx - start_row;
                let succ_local = succ_idx - start_row;

                let px = day_to_x(pred_row.due + Duration::days(1)).clamp(right_x, right_x + right_w);
                let py = grid_top_y - (pred_local as f32) * row_h - row_h * 0.5;
                let sx = day_to_x(succ_row.start).clamp(right_x, right_x + right_w);
                let sy = grid_top_y - (succ_local as f32) * row_h - row_h * 0.5;

                let elbow_x = (px + 6.0).min(right_x + right_w - 2.0);
                gfx.move_to(px, py);
                gfx.line_to(elbow_x, py);
                gfx.line_to(elbow_x, sy);
                gfx.line_to(sx, sy);
                gfx.stroke();

                // Arrowhead pointing right into successor start
                gfx.move_to(sx, sy);
                gfx.line_to((sx - 4.0).max(right_x), sy + 2.5);
                gfx.line_to((sx - 4.0).max(right_x), sy - 2.5);
                gfx.close_path();
                gfx.fill_nonzero();
            } else if pred_on_page {
                let pred_local = pred_idx - start_row;
                let px = day_to_x(pred_row.due + Duration::days(1)).clamp(right_x, right_x + right_w);
                let py = grid_top_y - (pred_local as f32) * row_h - row_h * 0.5;
                let elbow_x = (px + 6.0).min(right_x + right_w - 2.0);
                let going_down = succ_idx >= end_row;
                let edge_y = if going_down {
                    (py - row_h * 0.45).max(grid_bottom_y + 2.0)
                } else {
                    (py + row_h * 0.45).min(grid_top_y - 2.0)
                };
                gfx.move_to(px, py);
                gfx.line_to(elbow_x, py);
                gfx.line_to(elbow_x, edge_y);
                gfx.stroke();

                // Vertical arrowhead indicating continuation onto adjacent page
                let tip_dir = if going_down { 3.0 } else { -3.0 };
                gfx.move_to(elbow_x, edge_y);
                gfx.line_to((elbow_x - 2.5).max(right_x), edge_y + tip_dir);
                gfx.line_to((elbow_x + 2.5).min(right_x + right_w), edge_y + tip_dir);
                gfx.close_path();
                gfx.fill_nonzero();
            } else if succ_on_page {
                let succ_local = succ_idx - start_row;
                let sx = day_to_x(succ_row.start).clamp(right_x, right_x + right_w);
                let sy = grid_top_y - (succ_local as f32) * row_h - row_h * 0.5;
                let entry_x = (sx - 8.0).max(right_x + 2.0);
                let from_above = pred_idx < start_row;
                let entry_y = if from_above {
                    (sy + row_h * 0.45).min(grid_top_y - 2.0)
                } else {
                    (sy - row_h * 0.45).max(grid_bottom_y + 2.0)
                };
                gfx.move_to(entry_x, entry_y);
                gfx.line_to(entry_x, sy);
                gfx.line_to(sx, sy);
                gfx.stroke();

                // Arrowhead pointing right into successor start
                gfx.move_to(sx, sy);
                gfx.line_to((sx - 4.0).max(right_x), sy + 2.5);
                gfx.line_to((sx - 4.0).max(right_x), sy - 2.5);
                gfx.close_path();
                gfx.fill_nonzero();
            }
        }
        gfx.restore_state();

        // 6. Footer
        append_cid_text(
            &mut text_ops,
            7.0,
            page_w - margin - 65.0,
            margin - 12.0,
            (0.45, 0.50, 0.58),
            &format!("Page {} / {}", page_idx + 1, page_count),
            &font_ctx.char_to_remapped,
        );

        let mut combined_stream = gfx.finish().into_vec();
        if !combined_stream.is_empty() && !combined_stream.ends_with(b"\n") {
            combined_stream.push(b'\n');
        }
        combined_stream.extend_from_slice(&text_ops);

        let compressed_stream = zlib_compress(&combined_stream)?;
        page_contents.push((page_id, content_id, compressed_stream));
    }

    // Write PDF Catalog & Pages
    pdf.catalog(catalog_id).pages(pages_id);
    pdf.pages(pages_id)
        .kids(page_ids.iter().copied())
        .count(page_ids.len() as i32);

    // Write Font Objects
    let subset_name = Name(b"OHSUB+NotoSansHK-Regular");
    let sys_info = SystemInfo {
        registry: Str(b"Adobe"),
        ordering: Str(b"Identity"),
        supplement: 0,
    };

    pdf.type0_font(type0_id)
        .base_font(subset_name)
        .encoding_predefined(Name(b"Identity-H"))
        .descendant_font(cid_id)
        .to_unicode(cmap_id);

    let mut cid_font = pdf.cid_font(cid_id);
    cid_font
        .subtype(CidFontType::Type2)
        .base_font(subset_name)
        .system_info(sys_info)
        .font_descriptor(desc_id)
        .default_width(1000.0)
        .cid_to_gid_map_predefined(Name(b"Identity"));
    cid_font
        .widths()
        .consecutive(0, font_ctx.widths_1000.iter().copied());
    cid_font.finish();

    pdf.font_descriptor(desc_id)
        .name(subset_name)
        .flags(FontFlags::SYMBOLIC)
        .bbox(font_ctx.bbox_1000)
        .italic_angle(0.0)
        .ascent(font_ctx.ascent_1000)
        .descent(font_ctx.descent_1000)
        .cap_height(font_ctx.cap_height_1000)
        .stem_v(80.0)
        .font_file2(font_stream_id);

    let compressed_ttf = zlib_compress(&font_ctx.subset_ttf)?;
    let mut font_stream = pdf.stream(font_stream_id, &compressed_ttf);
    font_stream.pair(Name(b"Length1"), font_ctx.subset_ttf.len() as i32);
    font_stream.filter(Filter::FlateDecode);
    font_stream.finish();

    let compressed_cmap = zlib_compress(&font_ctx.cmap_bytes)?;
    let mut cmap_stream = pdf.stream(cmap_id, &compressed_cmap);
    cmap_stream.filter(Filter::FlateDecode);
    cmap_stream.finish();

    // Write Pages and Content Streams
    for (page_id, content_id, compressed) in page_contents {
        let mut page = pdf.page(page_id);
        page.parent(pages_id);
        page.media_box(Rect::new(0.0, 0.0, page_w, page_h));
        page.contents(content_id);
        page.resources().fonts().pair(Name(b"F1"), type0_id);
        page.finish();

        let mut content_stream = pdf.stream(content_id, &compressed);
        content_stream.filter(Filter::FlateDecode);
        content_stream.finish();
    }

    Ok(pdf.finish())
}

fn build_font_subset(all_chars: &str) -> Result<FontSubsetContext, CoreError> {
    let font_bytes = load_font_bytes();
    let face = Face::parse(font_bytes, 0)
        .map_err(|e| CoreError::Internal(format!("Failed to parse PDF font: {e}")))?;

    let units_per_em = f32::from(face.units_per_em()).max(1.0);
    let scale = 1000.0 / units_per_em;

    let mut remapper = GlyphRemapper::new();
    let mut char_to_remapped: HashMap<char, u16> = HashMap::new();
    let mut remapped_to_char: BTreeMap<u16, char> = BTreeMap::new();

    for ch in all_chars.chars() {
        if char_to_remapped.contains_key(&ch) {
            continue;
        }
        let old_gid = face
            .glyph_index(ch)
            .or_else(|| face.glyph_index('?'))
            .unwrap_or(GlyphId(0));
        let new_gid = remapper.remap(old_gid.0);
        char_to_remapped.insert(ch, new_gid);
        remapped_to_char.entry(new_gid).or_insert(ch);
    }

    let subset_ttf = subset(font_bytes, 0, &remapper)
        .map_err(|e| CoreError::Internal(format!("PDF font subsetting failed: {e}")))?;

    let widths_1000: Vec<f32> = remapper
        .remapped_gids()
        .map(|old_gid| {
            let adv = face
                .glyph_hor_advance(GlyphId(old_gid))
                .unwrap_or(face.units_per_em());
            (f32::from(adv) * scale).round()
        })
        .collect();

    let mut cmap = UnicodeCmap::<u16>::new(
        Name(b"OpenHelm-UTF16"),
        SystemInfo {
            registry: Str(b"Adobe"),
            ordering: Str(b"Identity"),
            supplement: 0,
        },
    );
    for (new_gid, ch) in &remapped_to_char {
        if *new_gid != 0 {
            cmap.pair(*new_gid, *ch);
        }
    }
    let cmap_bytes = cmap.finish().into_vec();

    let global_bbox = face.global_bounding_box();
    let bbox_1000 = Rect::new(
        f32::from(global_bbox.x_min) * scale,
        f32::from(global_bbox.y_min) * scale,
        f32::from(global_bbox.x_max) * scale,
        f32::from(global_bbox.y_max) * scale,
    );
    let ascent_1000 = f32::from(face.ascender()) * scale;
    let descent_1000 = f32::from(face.descender()) * scale;
    let cap_height_1000 = face
        .capital_height()
        .map(|h| f32::from(h) * scale)
        .unwrap_or(ascent_1000 * 0.8);

    Ok(FontSubsetContext {
        subset_ttf,
        cmap_bytes,
        widths_1000,
        char_to_remapped,
        ascent_1000,
        descent_1000,
        cap_height_1000,
        bbox_1000,
    })
}

fn append_cid_text(
    out: &mut Vec<u8>,
    font_size: f32,
    x: f32,
    y: f32,
    rgb: (f32, f32, f32),
    text: &str,
    char_to_gid: &HashMap<char, u16>,
) {
    if text.is_empty() {
        return;
    }
    use std::fmt::Write as _;
    let mut s = String::with_capacity(64 + text.len() * 4);
    let _ = writeln!(s, "BT");
    let _ = writeln!(s, "{:.3} {:.3} {:.3} rg", rgb.0, rgb.1, rgb.2);
    let _ = writeln!(s, "/F1 {:.2} Tf", font_size);
    let _ = writeln!(s, "1 0 0 1 {:.2} {:.2} Tm", x, y);
    s.push('<');
    for ch in text.chars() {
        let gid = char_to_gid.get(&ch).copied().unwrap_or(0);
        let _ = write!(s, "{:04X}", gid);
    }
    s.push_str("> Tj\nET\n");
    out.extend_from_slice(s.as_bytes());
}

fn text_width_pt(text: &str, font_size: f32, font_ctx: &FontSubsetContext) -> f32 {
    let width_at_1000: f32 = text
        .chars()
        .map(|ch| {
            let gid = font_ctx.char_to_remapped.get(&ch).copied().unwrap_or(0) as usize;
            font_ctx.widths_1000.get(gid).copied().unwrap_or(500.0)
        })
        .sum();
    (width_at_1000 / 1000.0) * font_size
}

fn fit_font_size(
    text: &str,
    preferred: f32,
    min_size: f32,
    max_width_pt: f32,
    font_ctx: &FontSubsetContext,
) -> f32 {
    let width_at_preferred = text_width_pt(text, preferred, font_ctx);
    if width_at_preferred <= 0.0 || width_at_preferred <= max_width_pt {
        preferred
    } else {
        let scaled = preferred * (max_width_pt / width_at_preferred);
        scaled.clamp(min_size, preferred)
    }
}

fn fit_and_truncate_text(
    text: &str,
    preferred: f32,
    min_size: f32,
    max_width_pt: f32,
    font_ctx: &FontSubsetContext,
) -> (f32, String) {
    let font_size = fit_font_size(text, preferred, min_size, max_width_pt, font_ctx);
    if text_width_pt(text, font_size, font_ctx) <= max_width_pt {
        return (font_size, text.to_string());
    }
    let ellipsis = "...";
    let ellipsis_w = text_width_pt(ellipsis, font_size, font_ctx);
    if ellipsis_w >= max_width_pt {
        return (font_size, ellipsis.to_string());
    }
    let mut out = String::new();
    let mut cur_w = 0.0_f32;
    for ch in text.chars() {
        let gid = font_ctx.char_to_remapped.get(&ch).copied().unwrap_or(0) as usize;
        let ch_w = (font_ctx.widths_1000.get(gid).copied().unwrap_or(500.0) / 1000.0) * font_size;
        if cur_w + ch_w + ellipsis_w > max_width_pt {
            break;
        }
        cur_w += ch_w;
        out.push(ch);
    }
    out.push_str(ellipsis);
    (font_size, out)
}

fn zlib_compress(data: &[u8]) -> Result<Vec<u8>, CoreError> {
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    enc.write_all(data)
        .map_err(|e| CoreError::Internal(format!("PDF zlib compression error: {e}")))?;
    enc.finish()
        .map_err(|e| CoreError::Internal(format!("PDF zlib finish error: {e}")))
}

pub fn effective_wp_dates(wp: &WorkPackageHydratedRow) -> Option<(NaiveDate, NaiveDate)> {
    match (wp.start_date, wp.due_date) {
        (Some(s), Some(d)) => Some((s.min(d), s.max(d))),
        (Some(s), None) => Some((s, s)),
        (None, Some(d)) => Some((d, d)),
        (None, None) => None,
    }
}

fn expand_chart_bounds(
    min_d: NaiveDate,
    max_d: NaiveDate,
    mode: GanttZoomMode,
) -> (NaiveDate, NaiveDate) {
    let pad = match mode {
        GanttZoomMode::Day => 2,
        GanttZoomMode::Week => 7,
        GanttZoomMode::Month => 15,
        GanttZoomMode::Quarter => 30,
    };
    (min_d - Duration::days(pad), max_d + Duration::days(pad))
}

struct TimelineTick {
    date: NaiveDate,
    tier1_label: String,
    tier2_label: String,
}

fn build_timeline_ticks(
    start: NaiveDate,
    end: NaiveDate,
    mode: GanttZoomMode,
) -> Vec<TimelineTick> {
    let mut ticks = Vec::new();
    let mut cur = start;

    match mode {
        GanttZoomMode::Day => {
            while cur <= end {
                let tier1 = if cur.day() == 1 || cur == start {
                    cur.format("%Y-%m").to_string()
                } else {
                    String::new()
                };
                let tier2 = format!("{:02}", cur.day());
                ticks.push(TimelineTick {
                    date: cur,
                    tier1_label: tier1,
                    tier2_label: tier2,
                });
                cur += Duration::days(1);
            }
        }
        GanttZoomMode::Week => {
            // Advance to Monday boundaries (plus initial start)
            while cur <= end {
                let iso = cur.iso_week();
                let is_monday = cur.weekday() == chrono::Weekday::Mon;
                if is_monday || cur == start {
                    let tier1 = if cur == start || cur.day() <= 7 {
                        cur.format("%Y-%m").to_string()
                    } else {
                        String::new()
                    };
                    ticks.push(TimelineTick {
                        date: cur,
                        tier1_label: tier1,
                        tier2_label: format!("W{:02}", iso.week()),
                    });
                }
                cur += Duration::days(1);
            }
        }
        GanttZoomMode::Month => {
            while cur <= end {
                if cur.day() == 1 || cur == start {
                    let tier1 = if cur.month() == 1 || cur == start {
                        cur.format("%Y").to_string()
                    } else {
                        String::new()
                    };
                    ticks.push(TimelineTick {
                        date: cur,
                        tier1_label: tier1,
                        tier2_label: cur.format("%b").to_string(),
                    });
                }
                cur += Duration::days(1);
            }
        }
        GanttZoomMode::Quarter => {
            while cur <= end {
                let is_q_start = cur.day() == 1 && matches!(cur.month(), 1 | 4 | 7 | 10);
                if is_q_start || cur == start {
                    let q = (cur.month() - 1) / 3 + 1;
                    let tier1 = if cur.month() == 1 || cur == start {
                        cur.format("%Y").to_string()
                    } else {
                        String::new()
                    };
                    ticks.push(TimelineTick {
                        date: cur,
                        tier1_label: tier1,
                        tier2_label: format!("Q{q}"),
                    });
                }
                cur += Duration::days(1);
            }
        }
    }

    ticks
}

fn parse_hex_color(hex: &str) -> (f32, f32, f32) {
    let trimmed = hex.trim().trim_start_matches('#');
    if trimmed.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&trimmed[0..2], 16),
            u8::from_str_radix(&trimmed[2..4], 16),
            u8::from_str_radix(&trimmed[4..6], 16),
        ) {
            return (
                f32::from(r) / 255.0,
                f32::from(g) / 255.0,
                f32::from(b) / 255.0,
            );
        }
    }
    (0.102, 0.404, 0.639)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use flate2::read::ZlibDecoder;
    use std::io::Read;

    fn sample_wp(id: i64, subject: &str, start: &str, due: &str, parent_id: Option<i64>) -> WorkPackageHydratedRow {
        let now = Utc::now();
        WorkPackageHydratedRow {
            id,
            org_id: 1,
            project_id: 1,
            project_identifier: "demo".into(),
            project_name: "Demo".into(),
            type_id: 1,
            type_name: "Task".into(),
            type_color: "#1A67A3".into(),
            status_id: 1,
            status_name: "New".into(),
            status_color: "#1A67A3".into(),
            status_is_closed: false,
            status_is_readonly: false,
            priority_id: None,
            priority_name: None,
            priority_color: None,
            category_id: None,
            category_name: None,
            version_id: None,
            version_name: None,
            author_id: 1,
            author_login: "admin".into(),
            author_name: "Admin".into(),
            assigned_to_id: None,
            assigned_to_login: None,
            assigned_to_name: None,
            responsible_id: None,
            parent_id,
            hierarchy_path: parent_id.map(|p| format!("{p}.{id}")).unwrap_or_else(|| id.to_string()),
            depth: if parent_id.is_some() { 1 } else { 0 },
            subject: subject.into(),
            description: None,
            start_date: Some(NaiveDate::parse_from_str(start, "%Y-%m-%d").unwrap()),
            due_date: Some(NaiveDate::parse_from_str(due, "%Y-%m-%d").unwrap()),
            duration: Some(5),
            done_ratio: 50,
            derived_done_ratio: None,
            estimated_hours: None,
            derived_estimated_hours: None,
            remaining_hours: None,
            schedule_manually: false,
            ignore_non_working_days: false,
            story_points: None,
            sprint_id: None,
            backlog_bucket_id: None,
            position: 0,
            lock_version: 1,
            custom_data: serde_json::json!({}),
            created_at: now,
            updated_at: now,
        }
    }

    #[test]
    fn gantt_pdf_embeds_cjk_subset_and_decodes_mixed_text() {
        let subj = "系統架構設計里程碑_香港_Alpha123";
        let wp1 = sample_wp(1, subj, "2026-12-01", "2026-12-10", None);
        let wp2 = sample_wp(2, "Follow-up Task", "2026-12-11", "2026-12-15", Some(1));
        let rel = WorkPackageRelationRow {
            id: 1,
            org_id: 1,
            from_id: 1,
            to_id: 2,
            relation_type: "precedes".into(),
            lag: Some(0),
            description: None,
            created_at: Utc::now(),
        };
        let mut baselines = HashMap::new();
        baselines.insert(
            1,
            vec![WpBaselineSnapshot {
                timestamp: Utc::now(),
                existed: true,
                status_id: Some(1),
                type_id: Some(1),
                priority_id: None,
                assigned_to_id: None,
                subject: Some(subj.into()),
                start_date: Some(NaiveDate::from_ymd_opt(2026, 11, 28).unwrap()),
                due_date: Some(NaiveDate::from_ymd_opt(2026, 12, 8).unwrap()),
                duration: Some(5),
                schedule_manually: Some(false),
                done_ratio: Some(0),
                estimated_hours: None,
                remaining_hours: None,
                story_points: None,
                sprint_id: None,
                custom_data: None,
            }],
        );

        let pdf_bytes = render_gantt_pdf(&GanttPdfInput {
            title: "OpenHelm 甘特圖",
            mode: GanttZoomMode::Week,
            page_width_pt: 960.0,
            show_baselines: true,
            items: &[wp1, wp2],
            relations: &[rel],
            baselines_by_wp: &baselines,
            milestone_type_ids: &HashSet::new(),
            range_from: None,
            range_to: None,
        })
        .expect("render pdf");

        let raw = String::from_utf8_lossy(&pdf_bytes);
        assert!(raw.starts_with("%PDF-"));
        assert!(raw.contains("%%EOF"));
        assert!(raw.contains("/Type0"));
        assert!(raw.contains("/Identity-H"));
        assert!(raw.contains("/CIDFontType2"));
        assert!(raw.contains("/ToUnicode"));

        // Decompress all Flate streams using raw byte offsets
        let mut streams = Vec::new();
        let mut pos = 0;
        let marker = b"stream\n";
        let end_marker = b"\nendstream";
        while let Some(idx) = pdf_bytes[pos..].windows(marker.len()).position(|w| w == marker) {
            let start = pos + idx + marker.len();
            if let Some(end_rel) = pdf_bytes[start..].windows(end_marker.len()).position(|w| w == end_marker) {
                let slice = &pdf_bytes[start..start + end_rel];
                let mut dec = ZlibDecoder::new(slice);
                let mut out = Vec::new();
                if dec.read_to_end(&mut out).is_ok() {
                    streams.push(String::from_utf8_lossy(&out).to_string());
                }
                pos = start + end_rel + end_marker.len();
            } else {
                break;
            }
        }

        let cmap_stream = streams
            .iter()
            .find(|s| s.contains("begincmap"))
            .expect("ToUnicode cmap stream");
        let mut gid_to_char: HashMap<String, char> = HashMap::new();
        for line in cmap_stream.lines() {
            let t = line.trim();
            if t.starts_with('<') && t.ends_with('>') {
                if let Some((lhs, rhs)) = t.split_once("> <") {
                    let k = lhs.trim_start_matches('<').to_ascii_uppercase();
                    let v_hex = rhs.trim_end_matches('>');
                    let code = u16::from_str_radix(v_hex, 16).unwrap();
                    if let Some(ch) = char::from_u32(u32::from(code)) {
                        gid_to_char.insert(k, ch);
                    }
                }
            }
        }

        let content_stream = streams
            .iter()
            .find(|s| s.contains("Tj") && s.contains("BT"))
            .expect("content stream");
        let mut decoded_all = String::new();
        let mut scan = content_stream.as_str();
        while let Some(open) = scan.find('<') {
            if let Some(close) = scan[open + 1..].find('>') {
                let hex = &scan[open + 1..open + 1 + close];
                for chunk in hex.as_bytes().chunks(4) {
                    if chunk.len() == 4 {
                        let key = std::str::from_utf8(chunk).unwrap().to_ascii_uppercase();
                        if let Some(&ch) = gid_to_char.get(&key) {
                            decoded_all.push(ch);
                        }
                    }
                }
                decoded_all.push(' ');
                scan = &scan[open + 1 + close + 1..];
            } else {
                break;
            }
        }
        assert!(
            decoded_all.contains(subj),
            "Decoded PDF text `{decoded_all}` missing `{subj}`"
        );
    }

    fn decompress_pdf_streams(pdf_bytes: &[u8]) -> Vec<String> {
        let mut streams = Vec::new();
        let mut pos = 0;
        let marker = b"stream\n";
        let end_marker = b"\nendstream";
        while let Some(idx) = pdf_bytes[pos..]
            .windows(marker.len())
            .position(|w| w == marker)
        {
            let start = pos + idx + marker.len();
            if let Some(end_rel) = pdf_bytes[start..]
                .windows(end_marker.len())
                .position(|w| w == end_marker)
            {
                let slice = &pdf_bytes[start..start + end_rel];
                let mut dec = ZlibDecoder::new(slice);
                let mut out = Vec::new();
                if dec.read_to_end(&mut out).is_ok() {
                    streams.push(String::from_utf8_lossy(&out).to_string());
                }
                pos = start + end_rel + end_marker.len();
            } else {
                break;
            }
        }
        streams
    }

    #[test]
    fn t5_pdf_01_one_day_normal_task_renders_as_type_color_bar_not_milestone() {
        let mut wp = sample_wp(1, "One-day normal task", "2026-12-01", "2026-12-01", None);
        wp.type_id = 1;
        wp.type_color = "#123456".into();
        wp.done_ratio = 0;

        let pdf_bytes = render_gantt_pdf(&GanttPdfInput {
            title: "OneDayTest",
            mode: GanttZoomMode::Day,
            page_width_pt: 960.0,
            show_baselines: false,
            items: &[wp],
            relations: &[],
            baselines_by_wp: &HashMap::new(),
            milestone_type_ids: &HashSet::new(),
            range_from: None,
            range_to: None,
        })
        .expect("render 1-day normal task");

        let streams = decompress_pdf_streams(&pdf_bytes);
        let content = streams
            .iter()
            .find(|s| s.contains("Tj") && s.contains("BT"))
            .expect("content stream");
        // #123456 = (18/255, 52/255, 86/255) ~= (0.07058824, 0.20392157, 0.3372549) rg
        let has_custom_color = content.lines().any(|line| {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() == 4 && parts[3] == "rg" {
                if let (Ok(r), Ok(g), Ok(b)) = (
                    parts[0].parse::<f32>(),
                    parts[1].parse::<f32>(),
                    parts[2].parse::<f32>(),
                ) {
                    return (r - 18.0 / 255.0).abs() < 0.002
                        && (g - 52.0 / 255.0).abs() < 0.002
                        && (b - 86.0 / 255.0).abs() < 0.002;
                }
            }
            false
        });
        assert!(
            has_custom_color,
            "Expected custom type color bar (#123456) in PDF stream, got:\n{content}"
        );
        // Orange milestone RGB (0.85 0.47 0.02) appears ONLY ONCE (in the legend), NOT on the task row
        let orange_hits = content.matches("0.850 0.470 0.020 rg").count()
            + content.matches("0.85 0.47 0.02 rg").count();
        assert_eq!(
            orange_hits, 1,
            "1-day normal task must not render a second orange milestone diamond: {content}"
        );
    }

    #[test]
    fn t5_pdf_03_cross_page_dependency_arrows_and_subject_ellipsis() {
        let mut items = Vec::new();
        for i in 1..=30_i64 {
            let subj = if i == 1 {
                "Very Long Subject Label That Definitely Exceeds Minimum Font Width On Page One Zero Two Three Four Five Six Seven Eight Nine".to_string()
            } else {
                format!("Task #{i}")
            };
            let start = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap() + Duration::days(i - 1);
            let due = start + Duration::days(2);
            let mut wp = sample_wp(i, &subj, "2026-12-01", "2026-12-03", None);
            wp.start_date = Some(start);
            wp.due_date = Some(due);
            items.push(wp);
        }
        let rel = WorkPackageRelationRow {
            id: 99,
            org_id: 1,
            from_id: 1,
            to_id: 30,
            relation_type: "precedes".into(),
            lag: Some(0),
            description: None,
            created_at: Utc::now(),
        };

        let pdf_bytes = render_gantt_pdf(&GanttPdfInput {
            title: "CrossPageGantt",
            mode: GanttZoomMode::Week,
            page_width_pt: 700.0,
            show_baselines: false,
            items: &items,
            relations: &[rel],
            baselines_by_wp: &HashMap::new(),
            milestone_type_ids: &HashSet::new(),
            range_from: None,
            range_to: None,
        })
        .expect("render multi-page gantt");

        let streams = decompress_pdf_streams(&pdf_bytes);
        let page_streams: Vec<&String> = streams
            .iter()
            .filter(|s| s.contains("Tj") && s.contains("BT"))
            .collect();
        assert_eq!(page_streams.len(), 2, "Expected 2 pages for 30 rows");
        for (idx, ps) in page_streams.iter().enumerate() {
            assert!(
                ps.contains("0.380 0.440 0.520 RG") || ps.contains("0.38 0.44 0.52 RG"),
                "Page {} missing cross-page dependency connector stroke",
                idx + 1
            );
        }

        // Verify overflowing subject was truncated with '...' instead of overflowing column
        let cmap_stream = streams
            .iter()
            .find(|s| s.contains("begincmap"))
            .expect("ToUnicode cmap");
        let mut gid_to_char: HashMap<String, char> = HashMap::new();
        for line in cmap_stream.lines() {
            let t = line.trim();
            if t.starts_with('<') && t.ends_with('>') {
                if let Some((lhs, rhs)) = t.split_once("> <") {
                    let k = lhs.trim_start_matches('<').to_ascii_uppercase();
                    let v_hex = rhs.trim_end_matches('>');
                    if let Ok(code) = u16::from_str_radix(v_hex, 16) {
                        if let Some(ch) = char::from_u32(u32::from(code)) {
                            gid_to_char.insert(k, ch);
                        }
                    }
                }
            }
        }
        let mut decoded_p1 = String::new();
        let mut scan = page_streams[0].as_str();
        while let Some(open) = scan.find('<') {
            if let Some(close) = scan[open + 1..].find('>') {
                let hex = &scan[open + 1..open + 1 + close];
                for chunk in hex.as_bytes().chunks(4) {
                    if chunk.len() == 4 {
                        let key = std::str::from_utf8(chunk).unwrap().to_ascii_uppercase();
                        if let Some(&ch) = gid_to_char.get(&key) {
                            decoded_p1.push(ch);
                        }
                    }
                }
                decoded_p1.push(' ');
                scan = &scan[open + 1 + close + 1..];
            } else {
                break;
            }
        }
        assert!(
            decoded_p1.contains("..."),
            "Overflowing subject label must be ellipsized: {decoded_p1}"
        );
    }
}
