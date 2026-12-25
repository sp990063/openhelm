pub mod gantt_pdf;

use openhelm_core::CoreError;
use rust_xlsxwriter::{Format, Workbook};

#[derive(Debug, Clone)]
pub enum ExportCell {
    Text(String),
    Integer(i64),
    Number(f64),
    Bool(bool),
    Empty,
}

impl ExportCell {
    pub fn to_csv_string(&self) -> String {
        match self {
            Self::Text(s) => neutralize_csv_cell(s),
            Self::Integer(i) => i.to_string(),
            Self::Number(n) => {
                if n.is_finite() {
                    format_clean_float(*n)
                } else {
                    String::new()
                }
            }
            Self::Bool(b) => {
                if *b {
                    "true".to_string()
                } else {
                    "false".to_string()
                }
            }
            Self::Empty => String::new(),
        }
    }
}

pub fn format_clean_float(val: f64) -> String {
    if !val.is_finite() {
        return String::new();
    }
    if (val - val.trunc()).abs() < 1e-9 && val.abs() < 1e15 {
        format!("{}", val.trunc() as i64)
    } else {
        let s = format!("{val:.4}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// Neutralize spreadsheet formula injection in CSV cells.
/// Prepends a single quote `'` whenever the raw or left-trimmed value starts with
/// `=`, `+`, `-`, `@`, `\t`, or `\r`.
pub fn neutralize_csv_cell(raw: &str) -> String {
    if raw.is_empty() {
        return String::new();
    }
    let dangerous_leading = |s: &str| {
        s.starts_with(['=', '+', '-', '@', '\t', '\r'])
    };
    if dangerous_leading(raw) || dangerous_leading(raw.trim_start()) {
        format!("'{raw}")
    } else {
        raw.to_string()
    }
}

#[derive(Debug, Clone)]
pub struct ExportTable {
    pub sheet_name: String,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<ExportCell>>,
}

pub fn render_csv(table: &ExportTable) -> Result<Vec<u8>, CoreError> {
    let mut buf = Vec::with_capacity(4096);
    // UTF-8 BOM
    buf.extend_from_slice(&[0xEF, 0xBB, 0xBF]);

    {
        let mut wtr = csv::WriterBuilder::new()
            .has_headers(false)
            .from_writer(&mut buf);

        let safe_headers: Vec<String> = table
            .headers
            .iter()
            .map(|h| neutralize_csv_cell(h))
            .collect();
        wtr.write_record(&safe_headers)
            .map_err(|e| CoreError::Internal(format!("CSV header write failed: {e}")))?;

        for row in &table.rows {
            let record: Vec<String> = row.iter().map(ExportCell::to_csv_string).collect();
            wtr.write_record(&record)
                .map_err(|e| CoreError::Internal(format!("CSV row write failed: {e}")))?;
        }
        wtr.flush()
            .map_err(|e| CoreError::Internal(format!("CSV flush failed: {e}")))?;
    }

    Ok(buf)
}

pub fn render_xlsx(
    table: &ExportTable,
    summary_rows: Option<&[(&str, String)]>,
) -> Result<Vec<u8>, CoreError> {
    if table.headers.len() > 16_384 || table.rows.iter().any(|r| r.len() > 16_384) {
        return Err(CoreError::validation(
            "XLSX export exceeds Excel maximum of 16,384 columns",
        ));
    }
    let mut workbook = Workbook::new();
    let worksheet = workbook.add_worksheet();
    let safe_sheet = sanitize_sheet_name(&table.sheet_name);
    worksheet
        .set_name(&safe_sheet)
        .map_err(|e| CoreError::Internal(format!("XLSX worksheet name error: {e}")))?;

    let header_format = Format::new().set_bold();

    for (col_idx, header) in table.headers.iter().enumerate() {
        worksheet
            .write_string_with_format(0, col_idx as u16, header, &header_format)
            .map_err(|e| CoreError::Internal(format!("XLSX header write error: {e}")))?;
    }

    for (row_idx, row) in table.rows.iter().enumerate() {
        let excel_row = (row_idx + 1) as u32;
        for (col_idx, cell) in row.iter().enumerate() {
            let col = col_idx as u16;
            match cell {
                ExportCell::Text(s) => {
                    // Always write_string so strings beginning with '=' are never evaluated as formulas.
                    worksheet
                        .write_string(excel_row, col, s)
                        .map_err(|e| CoreError::Internal(format!("XLSX string error: {e}")))?;
                }
                ExportCell::Integer(i) => {
                    worksheet
                        .write_number(excel_row, col, *i as f64)
                        .map_err(|e| CoreError::Internal(format!("XLSX int error: {e}")))?;
                }
                ExportCell::Number(n) => {
                    if n.is_finite() {
                        worksheet
                            .write_number(excel_row, col, *n)
                            .map_err(|e| CoreError::Internal(format!("XLSX number error: {e}")))?;
                    } else {
                        worksheet
                            .write_string(excel_row, col, "")
                            .map_err(|e| CoreError::Internal(format!("XLSX blank error: {e}")))?;
                    }
                }
                ExportCell::Bool(b) => {
                    worksheet
                        .write_boolean(excel_row, col, *b)
                        .map_err(|e| CoreError::Internal(format!("XLSX bool error: {e}")))?;
                }
                ExportCell::Empty => {
                    worksheet
                        .write_string(excel_row, col, "")
                        .map_err(|e| CoreError::Internal(format!("XLSX empty error: {e}")))?;
                }
            }
        }
    }

    if let Some(summary) = summary_rows {
        let sum_sheet = workbook.add_worksheet();
        sum_sheet
            .set_name("Summary")
            .map_err(|e| CoreError::Internal(format!("XLSX summary sheet error: {e}")))?;
        sum_sheet
            .write_string_with_format(0, 0, "Metric", &header_format)
            .map_err(|e| CoreError::Internal(format!("XLSX summary header error: {e}")))?;
        sum_sheet
            .write_string_with_format(0, 1, "Value", &header_format)
            .map_err(|e| CoreError::Internal(format!("XLSX summary header error: {e}")))?;
        for (idx, (metric, val)) in summary.iter().enumerate() {
            let r = (idx + 1) as u32;
            sum_sheet
                .write_string(r, 0, *metric)
                .map_err(|e| CoreError::Internal(format!("XLSX summary metric error: {e}")))?;
            sum_sheet
                .write_string(r, 1, val)
                .map_err(|e| CoreError::Internal(format!("XLSX summary val error: {e}")))?;
        }
    }

    workbook
        .save_to_buffer()
        .map_err(|e| CoreError::Internal(format!("XLSX save error: {e}")))
}

fn sanitize_sheet_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| !matches!(c, '[' | ']' | ':' | '*' | '?' | '/' | '\\'))
        .take(31)
        .collect();
    if cleaned.trim().is_empty() {
        "Export".to_string()
    } else {
        cleaned
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_neutralizes_formula_injection_and_adds_bom() {
        assert_eq!(neutralize_csv_cell("=CMD()"), "'=CMD()");
        assert_eq!(neutralize_csv_cell("+1+1"), "'+1+1");
        assert_eq!(neutralize_csv_cell("-2+3"), "'-2+3");
        assert_eq!(neutralize_csv_cell("@SUM(A1)"), "'@SUM(A1)");
        assert_eq!(neutralize_csv_cell("  =HYPERLINK()"), "'  =HYPERLINK()");
        assert_eq!(neutralize_csv_cell("\t=1"), "'\t=1");
        assert_eq!(neutralize_csv_cell("Normal text"), "Normal text");

        let table = ExportTable {
            sheet_name: "Test".to_string(),
            headers: vec!["id".into(), "subject".into()],
            rows: vec![vec![
                ExportCell::Integer(1),
                ExportCell::Text("=CMD(\"calc\")".into()),
            ]],
        };
        let bytes = render_csv(&table).unwrap();
        assert_eq!(&bytes[..3], &[0xEF, 0xBB, 0xBF]);
        let body = std::str::from_utf8(&bytes[3..]).unwrap();
        assert!(body.contains("1,\"'=CMD(\"\"calc\"\")\""));
    }

    #[test]
    fn xlsx_produces_zip_header_even_when_empty() {
        let table = ExportTable {
            sheet_name: "Work Packages".to_string(),
            headers: vec!["id".into(), "subject".into()],
            rows: vec![],
        };
        let bytes = render_xlsx(&table, None).unwrap();
        assert!(bytes.starts_with(b"PK\x03\x04"));
    }
}
