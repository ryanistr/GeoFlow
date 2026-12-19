use std::collections::HashMap;
use std::fs::File;
use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::LazyLock;

use quick_xml::Reader;
use quick_xml::events::Event;
use regex::Regex;
use serde::{Deserialize, Serialize};
use zip::ZipArchive;

static RE_FDT_CODE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|[^A-Z0-9])([A-Z]{2,4}-[A-Z0-9]{2,4}-[DF]\d{2}(?:-[A-Z0-9]+)*)(?:[^A-Z0-9]|$)")
        .unwrap()
});

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetadataEntry {
    pub fdt: String,
    pub po: String,
    pub vendor: String,
}

#[derive(Debug, Clone, Default)]
pub struct MetadataTable {
    pub source_path: String,
    pub source_name: String,
    pub sheet_name: String,
    pub by_fdt: HashMap<String, MetadataEntry>,
}

impl MetadataTable {
    pub fn lookup(&self, fdt_code: &str) -> Option<&MetadataEntry> {
        let key = normalize_fdt_key(fdt_code);
        if key.is_empty() {
            return None;
        }
        if let Some(e) = self.by_fdt.get(&key) {
            return Some(e);
        }
        // Fallback: try base 3-segment FDT prefix (e.g. TST-AAA-F06-V09-A01 -> TST-AAA-F06)
        let parts: Vec<&str> = key.split('-').collect();
        if parts.len() > 3 {
            let short_key = parts[..3].join("-");
            if let Some(e) = self.by_fdt.get(&short_key) {
                return Some(e);
            }
        }
        None
    }

    pub fn len(&self) -> usize {
        self.by_fdt.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_fdt.is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetadataPreview {
    pub path: String,
    pub filename: String,
    pub sheets: Vec<String>,
    pub selected_sheet: String,
    pub header_row_index: usize,
    pub headers: Vec<String>,
    pub sample_rows: Vec<Vec<String>>,
    pub total_data_rows: usize,
    pub detected_fdt_col: i32,
    pub detected_po_col: i32,
    pub detected_vendor_col: i32,
}

pub fn normalize_fdt_key(raw: &str) -> String {
    raw.trim().to_ascii_uppercase()
}

pub fn clean_po_value(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    if let Some(rest) = s
        .strip_prefix("PO ")
        .or_else(|| s.strip_prefix("po "))
        .or_else(|| s.strip_prefix("PO_"))
        .or_else(|| s.strip_prefix("po_"))
    {
        s = rest.trim().to_string();
    }
    // Strip trailing ".0" from Excel numeric strings (e.g. "100002.0" -> "100002").
    if let Some(stripped) = s.strip_suffix(".0")
        && !stripped.is_empty()
        && stripped.chars().all(|c| c.is_ascii_digit())
    {
        return stripped.to_string();
    }
    s
}

pub fn inspect_metadata_file(
    path: &Path,
    requested_sheet: Option<&str>,
) -> Result<MetadataPreview, String> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let filename = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("metadata")
        .to_string();

    let (sheets, selected_sheet, rows) = if ext == "xlsx" {
        read_xlsx_sheet(path, requested_sheet)?
    } else if ext == "csv" || ext == "tsv" || ext == "txt" {
        let rows = read_csv_rows(path)?;
        (vec!["CSV".to_string()], "CSV".to_string(), rows)
    } else {
        return Err(format!("Unsupported metadata file format: .{ext} (use .xlsx or .csv)"));
    };

    if rows.is_empty() {
        return Err("Metadata file is empty.".to_string());
    }

    let header_row_index = detect_header_row(&rows);
    let raw_headers = &rows[header_row_index];
    let col_count = rows
        .iter()
        .skip(header_row_index)
        .take(30)
        .map(|r| r.len())
        .max()
        .unwrap_or(raw_headers.len())
        .max(1);

    let mut headers = Vec::with_capacity(col_count);
    for c in 0..col_count {
        let h = raw_headers
            .get(c)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("Column {}", col_index_to_letters(c)));
        headers.push(h);
    }

    let data_rows: Vec<&Vec<String>> = rows
        .iter()
        .skip(header_row_index + 1)
        .filter(|r| r.iter().any(|c| !c.trim().is_empty()))
        .collect();

    let (fdt_col, po_col, vendor_col) = auto_detect_columns(&headers, &data_rows);

    let sample_rows: Vec<Vec<String>> = data_rows
        .iter()
        .take(5)
        .map(|r| {
            (0..col_count)
                .map(|c| r.get(c).map(|s| s.trim().to_string()).unwrap_or_default())
                .collect()
        })
        .collect();

    Ok(MetadataPreview {
        path: path.to_string_lossy().into_owned(),
        filename,
        sheets,
        selected_sheet,
        header_row_index,
        headers,
        sample_rows,
        total_data_rows: data_rows.len(),
        detected_fdt_col: fdt_col.map(|i| i as i32).unwrap_or(-1),
        detected_po_col: po_col.map(|i| i as i32).unwrap_or(-1),
        detected_vendor_col: vendor_col.map(|i| i as i32).unwrap_or(-1),
    })
}

pub fn load_metadata_table(
    path: &Path,
    sheet_name: Option<&str>,
    fdt_col: usize,
    po_col: Option<usize>,
    vendor_col: Option<usize>,
) -> Result<MetadataTable, String> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let source_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("metadata")
        .to_string();

    let (_sheets, selected_sheet, rows) = if ext == "xlsx" {
        read_xlsx_sheet(path, sheet_name)?
    } else {
        let rows = read_csv_rows(path)?;
        (vec!["CSV".to_string()], "CSV".to_string(), rows)
    };

    if rows.is_empty() {
        return Err("Metadata file is empty.".to_string());
    }

    let header_row_index = detect_header_row(&rows);
    let mut by_fdt = HashMap::new();

    for row in rows.iter().skip(header_row_index + 1) {
        let raw_fdt = row.get(fdt_col).map(|s| s.trim()).unwrap_or("");
        if raw_fdt.is_empty() {
            continue;
        }
        let po = po_col
            .and_then(|c| row.get(c))
            .map(|s| clean_po_value(s))
            .unwrap_or_default();
        let vendor = vendor_col
            .and_then(|c| row.get(c))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        if po.is_empty() && vendor.is_empty() {
            continue;
        }

        let entry = MetadataEntry {
            fdt: raw_fdt.to_string(),
            po,
            vendor,
        };
        let key = normalize_fdt_key(raw_fdt);
        by_fdt.entry(key).or_insert_with(|| entry.clone());

        // Also index any embedded FDT codes inside the cell if it contains multiple/notes.
        for cap in RE_FDT_CODE.captures_iter(raw_fdt) {
            if let Some(m) = cap.get(1) {
                let k = normalize_fdt_key(m.as_str());
                by_fdt.entry(k).or_insert_with(|| entry.clone());
            }
        }
    }

    Ok(MetadataTable {
        source_path: path.to_string_lossy().into_owned(),
        source_name,
        sheet_name: selected_sheet,
        by_fdt,
    })
}

fn col_index_to_letters(mut idx: usize) -> String {
    let mut chars = Vec::new();
    loop {
        chars.push((b'A' + (idx % 26) as u8) as char);
        if idx < 26 {
            break;
        }
        idx = idx / 26 - 1;
    }
    chars.into_iter().rev().collect()
}

fn col_letters_to_index(cell_ref: &str) -> Option<usize> {
    let mut col = 0usize;
    let mut any = false;
    for b in cell_ref.bytes() {
        if b.is_ascii_alphabetic() {
            any = true;
            col = col * 26 + (b.to_ascii_uppercase() - b'A') as usize + 1;
        } else {
            break;
        }
    }
    if any { Some(col - 1) } else { None }
}

fn detect_header_row(rows: &[Vec<String>]) -> usize {
    let limit = rows.len().min(10);
    let mut best_row = 0usize;
    let mut best_score = -1i32;

    for (idx, row) in rows.iter().take(limit).enumerate() {
        let non_empty: Vec<&str> = row
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect();
        if non_empty.len() < 2 {
            continue;
        }
        let mut score = non_empty.len() as i32;
        for cell in &non_empty {
            let u = cell.to_ascii_uppercase();
            if u == "FDT"
                || u.contains("FDT")
                || u.contains("PO NUMBER")
                || u.contains("PO_NUMBER")
                || u == "PO"
                || u.contains("VENDOR")
                || u.contains("MITRA")
            {
                score += 12;
            }
        }
        if score > best_score {
            best_score = score;
            best_row = idx;
        }
    }
    best_row
}

fn auto_detect_columns(
    headers: &[String],
    data_rows: &[&Vec<String>],
) -> (Option<usize>, Option<usize>, Option<usize>) {
    let n = headers.len();
    let sample_n = data_rows.len().min(60);

    let mut fdt_scores = vec![0i32; n];
    let mut po_scores = vec![0i32; n];
    let mut vendor_scores = vec![0i32; n];

    for (i, h) in headers.iter().enumerate() {
        let u = h.trim().to_ascii_uppercase().replace(['_', '-', '/'], " ");
        let compact = u.split_whitespace().collect::<Vec<_>>().join(" ");

        // Header scoring for FDT
        if compact == "FDT" || compact == "FDT CODE" || compact == "FDT NAME" || compact == "KODE FDT" {
            fdt_scores[i] += 100;
        } else if compact.contains("FDT") && !compact.contains("FEEDER") && !compact.contains("FAT") {
            fdt_scores[i] += 70;
        } else if compact.contains("SITE ID") || compact.contains("PROJECT CODE") || compact.contains("CLUSTER CODE") {
            fdt_scores[i] += 35;
        }

        // Header scoring for PO NUMBER
        if compact == "PO NUMBER" || compact == "NO PO" || compact == "PO NO" || compact == "PO" {
            po_scores[i] += 100;
        } else if compact.contains("PO NUMBER") || compact.contains("NOMOR PO") || compact.contains("PROJECT PO") {
            po_scores[i] += 80;
        } else if compact.split_whitespace().any(|w| w == "PO") {
            po_scores[i] += 60;
        }

        // Header scoring for VENDOR NAME
        if compact == "VENDOR NAME" || compact == "NAMA VENDOR" || compact == "VENDOR" {
            vendor_scores[i] += 100;
        } else if compact.contains("VENDOR") || compact.contains("MITRA") || compact.contains("CONTRACTOR") || compact.contains("PARTNER") {
            vendor_scores[i] += 75;
        }
    }

    // Content-based scoring over sample rows for non-standard / renamed headers
    for row in data_rows.iter().take(sample_n) {
        for i in 0..n {
            let val = row.get(i).map(|s| s.trim()).unwrap_or("");
            if val.is_empty() {
                continue;
            }
            let u = val.to_ascii_uppercase();
            if RE_FDT_CODE.is_match(val) {
                // Distinguish pure FDT codes (e.g. TST-AAB-D06) from feeder/fat codes (TST-AAC-F15-144)
                let segs = val.split('-').count();
                if segs == 3 {
                    fdt_scores[i] += 4;
                } else {
                    fdt_scores[i] += 1;
                }
            }
            let cleaned_po = clean_po_value(val);
            if (cleaned_po.len() >= 5 && cleaned_po.len() <= 24)
                && cleaned_po.chars().take(5).all(|c| c.is_ascii_digit())
            {
                po_scores[i] += 3;
            }
            if u.contains("PT ")
                || u.ends_with(", PT")
                || u.ends_with(" PT")
                || u.contains("PT.")
                || u.contains("CV ")
                || u.contains("CV.")
                || u.contains("INDONESIA")
                || u.contains("TELEKOMUNIKASI")
                || u.contains("SINERGI")
                || u.contains("TEKNOLOGI")
            {
                vendor_scores[i] += 4;
            }
        }
    }

    let best = |scores: &[i32], exclude: &[usize]| -> Option<usize> {
        scores
            .iter()
            .enumerate()
            .filter(|(i, s)| **s > 0 && !exclude.contains(i))
            .max_by_key(|(_, s)| **s)
            .map(|(i, _)| i)
    };

    let fdt = best(&fdt_scores, &[]);
    let mut used = Vec::new();
    if let Some(i) = fdt {
        used.push(i);
    }
    let po = best(&po_scores, &used);
    if let Some(i) = po {
        used.push(i);
    }
    let vendor = best(&vendor_scores, &used);

    (fdt, po, vendor)
}

fn read_csv_rows(path: &Path) -> Result<Vec<Vec<String>>, String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("Failed to read CSV {}: {e}", path.display()))?;
    let text = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
    let first_line = text.lines().next().unwrap_or("");
    let sep = if first_line.matches(';').count() > first_line.matches(',').count() {
        b';'
    } else if first_line.matches('\t').count() > first_line.matches(',').count() {
        b'\t'
    } else {
        b','
    };

    let mut rows = Vec::new();
    let mut cur_row = Vec::new();
    let mut cur_cell = String::new();
    let mut in_quotes = false;
    let bytes = text.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        let b = bytes[i];
        if in_quotes {
            if b == b'"' {
                if i + 1 < bytes.len() && bytes[i + 1] == b'"' {
                    cur_cell.push('"');
                    i += 2;
                    continue;
                }
                in_quotes = false;
            } else {
                let ch = text[i..].chars().next().unwrap();
                cur_cell.push(ch);
                i += ch.len_utf8();
                continue;
            }
        } else if b == b'"' && cur_cell.is_empty() {
            in_quotes = true;
        } else if b == sep {
            cur_row.push(std::mem::take(&mut cur_cell));
        } else if b == b'\r' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                i += 1;
            }
            cur_row.push(std::mem::take(&mut cur_cell));
            rows.push(std::mem::take(&mut cur_row));
        } else if b == b'\n' {
            cur_row.push(std::mem::take(&mut cur_cell));
            rows.push(std::mem::take(&mut cur_row));
        } else {
            let ch = text[i..].chars().next().unwrap();
            cur_cell.push(ch);
            i += ch.len_utf8();
            continue;
        }
        i += 1;
    }
    if !cur_cell.is_empty() || !cur_row.is_empty() {
        cur_row.push(cur_cell);
        rows.push(cur_row);
    }
    Ok(rows)
}

fn read_zip_text(archive: &mut ZipArchive<File>, entry: &str) -> Result<String, String> {
    let mut f = archive
        .by_name(entry)
        .map_err(|e| format!("XLSX missing {entry}: {e}"))?;
    let mut s = String::new();
    f.read_to_string(&mut s)
        .map_err(|e| format!("Failed reading {entry}: {e}"))?;
    Ok(s)
}

fn parse_workbook_sheets(
    wb_xml: &str,
    rels_xml: &str,
) -> Vec<(String, String)> {
    let mut rel_map: HashMap<String, String> = HashMap::new();
    let mut r = Reader::from_reader(Cursor::new(rels_xml.as_bytes()));
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match r.read_event_into(&mut buf) {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                let tag = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                if tag == "Relationship" {
                    let mut id = String::new();
                    let mut target = String::new();
                    for a in e.attributes().flatten() {
                        let k = String::from_utf8_lossy(a.key.as_ref());
                        let v = a
                            .unescape_value()
                            .map(|c| c.into_owned())
                            .unwrap_or_default();
                        if k == "Id" {
                            id = v;
                        } else if k == "Target" {
                            target = v;
                        }
                    }
                    if !id.is_empty() && !target.is_empty() {
                        let normalized = if target.starts_with('/') {
                            target.trim_start_matches('/').to_string()
                        } else if target.starts_with("xl/") {
                            target
                        } else {
                            format!("xl/{target}")
                        };
                        rel_map.insert(id, normalized);
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    let mut sheets = Vec::new();
    let mut r = Reader::from_reader(Cursor::new(wb_xml.as_bytes()));
    loop {
        buf.clear();
        match r.read_event_into(&mut buf) {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                let tag = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                if tag == "sheet" {
                    let mut name = String::new();
                    let mut rid = String::new();
                    for a in e.attributes().flatten() {
                        let k = String::from_utf8_lossy(a.key.as_ref());
                        let v = a
                            .unescape_value()
                            .map(|c| c.into_owned())
                            .unwrap_or_default();
                        if k == "name" {
                            name = v;
                        } else if k.ends_with(":id") || k == "id" {
                            rid = v;
                        }
                    }
                    if !name.is_empty()
                        && let Some(target) = rel_map.get(&rid)
                    {
                        sheets.push((name, target.clone()));
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    sheets
}

fn parse_shared_strings(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut r = Reader::from_reader(Cursor::new(xml.as_bytes()));
    r.config_mut().trim_text(false);
    let mut buf = Vec::new();
    let mut in_si = false;
    let mut in_t = false;
    let mut cur = String::new();
    loop {
        buf.clear();
        match r.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let tag = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                if tag == "si" {
                    in_si = true;
                    cur.clear();
                } else if in_si && tag == "t" {
                    in_t = true;
                }
            }
            Ok(Event::End(e)) => {
                let tag = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                if tag == "t" {
                    in_t = false;
                } else if tag == "si" {
                    in_si = false;
                    out.push(std::mem::take(&mut cur));
                }
            }
            Ok(Event::Text(t)) if in_si && in_t => {
                if let Ok(decoded) = t.decode() {
                    cur.push_str(&decoded);
                }
            }
            Ok(Event::CData(c)) if in_si && in_t => {
                cur.push_str(&String::from_utf8_lossy(&c));
            }
            Ok(Event::GeneralRef(g)) if in_si && in_t => {
                let s = String::from_utf8_lossy(&g);
                match s.as_ref() {
                    "amp" => cur.push('&'),
                    "lt" => cur.push('<'),
                    "gt" => cur.push('>'),
                    "quot" => cur.push('"'),
                    "apos" => cur.push('\''),
                    _ => {}
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    out
}

fn parse_worksheet_rows(xml: &str, shared: &[String]) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut r = Reader::from_reader(Cursor::new(xml.as_bytes()));
    r.config_mut().trim_text(false);
    let mut buf = Vec::new();

    let mut cur_row: Vec<String> = Vec::new();
    let mut in_row = false;
    let mut cur_col = 0usize;
    let mut cell_type = String::new();
    let mut in_val = false;
    let mut in_inline_t = false;
    let mut cur_val = String::new();

    loop {
        buf.clear();
        match r.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let tag = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                match tag.as_str() {
                    "row" => {
                        in_row = true;
                        cur_row.clear();
                        cur_col = 0;
                    }
                    "c" if in_row => {
                        cell_type.clear();
                        cur_val.clear();
                        let mut explicit_col = None;
                        for a in e.attributes().flatten() {
                            let k = String::from_utf8_lossy(a.key.as_ref());
                            let v = a
                                .unescape_value()
                                .map(|c| c.into_owned())
                                .unwrap_or_default();
                            if k == "r" {
                                explicit_col = col_letters_to_index(&v);
                            } else if k == "t" {
                                cell_type = v;
                            }
                        }
                        if let Some(c) = explicit_col {
                            cur_col = c;
                        }
                    }
                    "v" if in_row => {
                        in_val = true;
                        cur_val.clear();
                    }
                    "t" if in_row && cell_type == "inlineStr" => {
                        in_inline_t = true;
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(e)) => {
                let tag = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                if tag == "c" && in_row {
                    cur_col += 1;
                }
            }
            Ok(Event::End(e)) => {
                let tag = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                match tag.as_str() {
                    "v" => in_val = false,
                    "t" => in_inline_t = false,
                    "c" if in_row => {
                        let resolved = if cell_type == "s" {
                            cur_val
                                .trim()
                                .parse::<usize>()
                                .ok()
                                .and_then(|idx| shared.get(idx))
                                .cloned()
                                .unwrap_or_default()
                        } else {
                            cur_val.clone()
                        };
                        if cur_row.len() <= cur_col {
                            cur_row.resize(cur_col + 1, String::new());
                        }
                        cur_row[cur_col] = resolved;
                        cur_col += 1;
                        cur_val.clear();
                        cell_type.clear();
                    }
                    "row" if in_row => {
                        in_row = false;
                        rows.push(std::mem::take(&mut cur_row));
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(t)) if in_row && (in_val || in_inline_t) => {
                if let Ok(decoded) = t.decode() {
                    cur_val.push_str(&decoded);
                }
            }
            Ok(Event::CData(c)) if in_row && (in_val || in_inline_t) => {
                cur_val.push_str(&String::from_utf8_lossy(&c));
            }
            Ok(Event::GeneralRef(g)) if in_row && (in_val || in_inline_t) => {
                let s = String::from_utf8_lossy(&g);
                match s.as_ref() {
                    "amp" => cur_val.push('&'),
                    "lt" => cur_val.push('<'),
                    "gt" => cur_val.push('>'),
                    "quot" => cur_val.push('"'),
                    "apos" => cur_val.push('\''),
                    _ => {}
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    rows
}

fn read_xlsx_sheet(
    path: &Path,
    requested_sheet: Option<&str>,
) -> Result<(Vec<String>, String, Vec<Vec<String>>), String> {
    let f = File::open(path).map_err(|e| format!("Failed to open XLSX {}: {e}", path.display()))?;
    let mut archive =
        ZipArchive::new(f).map_err(|e| format!("Invalid XLSX archive {}: {e}", path.display()))?;

    let wb_xml = read_zip_text(&mut archive, "xl/workbook.xml")?;
    let rels_xml = read_zip_text(&mut archive, "xl/_rels/workbook.xml.rels")?;
    let sheet_list = parse_workbook_sheets(&wb_xml, &rels_xml);
    if sheet_list.is_empty() {
        return Err("XLSX workbook has no readable sheets.".to_string());
    }

    let sheet_names: Vec<String> = sheet_list.iter().map(|(n, _)| n.clone()).collect();
    let chosen = requested_sheet
        .and_then(|req| sheet_list.iter().find(|(n, _)| n == req))
        .or_else(|| sheet_list.iter().find(|(n, _)| n.eq_ignore_ascii_case("DATA_MASTER")))
        .or_else(|| sheet_list.iter().find(|(n, _)| n.eq_ignore_ascii_case("METADATA")))
        .unwrap_or(&sheet_list[0]);

    let shared = read_zip_text(&mut archive, "xl/sharedStrings.xml")
        .map(|xml| parse_shared_strings(&xml))
        .unwrap_or_default();
    let sheet_xml = read_zip_text(&mut archive, &chosen.1)?;
    let rows = parse_worksheet_rows(&sheet_xml, &shared);

    Ok((sheet_names, chosen.0.clone(), rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clean_po_and_auto_detect() {
        assert_eq!(clean_po_value("100002.0"), "100002");
        assert_eq!(clean_po_value("PO 100001_Batch1_Demo"), "100001_Batch1_Demo");

        let headers = vec![
            "NO".to_string(),
            "KODE SITE".to_string(),
            "NOMOR ORDER".to_string(),
            "MITRA PELAKSANA".to_string(),
        ];
        let r1 = vec![
            "1".to_string(),
            "TST-AAB-D06".to_string(),
            "100001_Batch1_Demo".to_string(),
            "EXAMPLE INDONESIA, PT".to_string(),
        ];
        let r2 = vec![
            "2".to_string(),
            "TST-AAD-D08".to_string(),
            "100002".to_string(),
            "DEMO NETWORK, PT".to_string(),
        ];
        let data = vec![&r1, &r2];
        let (fdt, po, vendor) = auto_detect_columns(&headers, &data);
        assert_eq!(fdt, Some(1));
        assert_eq!(po, Some(2));
        assert_eq!(vendor, Some(3));

        let tpl = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .map(|p| p.join("Metadata_Template.xlsx"));
        if let Some(tpl_path) = tpl
            && tpl_path.is_file()
        {
            let prev = inspect_metadata_file(&tpl_path, None).expect("inspect template xlsx");
            assert_eq!(prev.detected_fdt_col, 0);
            assert_eq!(prev.detected_po_col, 1);
            assert_eq!(prev.detected_vendor_col, 2);
            assert!(prev.total_data_rows >= 10);

            let tbl = load_metadata_table(&tpl_path, Some(&prev.selected_sheet), 0, Some(1), Some(2))
                .expect("load template xlsx");
            let e = tbl.lookup("TST-AAB-D06").expect("TST-AAB-D06 present");
            assert_eq!(e.po, "100001_Batch1_Demo");
            assert_eq!(e.vendor, "EXAMPLE INDONESIA, PT");

            let (name_with_meta, po, vendor) = crate::task8_audit::resolve_delivered_name(
                Path::new("Input/April/TST-AAB-D06/as_built_drawing_kmz_TST-AAB-D06_LEVELS_STD_FOLDERED_STD_ICONS.kmz"),
                "",
                "",
                Some(&tbl),
            );
            assert_eq!(name_with_meta, "PO 100001_Batch1_Demo_TST-AAB-D06_EXAMPLE INDONESIA, PT.kmz");
            assert_eq!(po, "100001_Batch1_Demo");
            assert_eq!(vendor, "EXAMPLE INDONESIA, PT");

            let (name_no_meta, _, _) = crate::task8_audit::resolve_delivered_name(
                Path::new("Input/April/TST-AAE-D04/TST-AAE-D04_LEVELS_STD_FOLDERED_STD_ICONS.kmz"),
                "",
                "",
                None,
            );
            assert_eq!(name_no_meta, "TST-AAE-D04.kmz");
        }
    }
}
