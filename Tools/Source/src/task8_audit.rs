use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Instant;

use regex::Regex;
use serde::{Deserialize, Serialize};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::fix_all;
use crate::metadata_table::{MetadataTable, clean_po_value};
use crate::validator::{self, EngineSummary};

static RE_FDT_DELIVERED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|[^A-Z0-9])([A-Z]{2,4}-[A-Z0-9]{2,4}-[DF]\d{2}(?:-[A-Z0-9]+)*)(?:[^A-Z0-9]|$)")
        .unwrap()
});
static RE_FDT_TASK8_OPT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[A-Z]{3}-[A-Z0-9]{3}-[DF]\d{2}").unwrap());
static RE_VARIANT_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"__(\d+)(?:_|$)").unwrap());

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AuditVerdict {
    Valid,
    RequireUpdate,
    Invalid,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderAnomaly {
    pub path: String,
    pub name: String,
    pub item_count: usize,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditItem {
    pub path: String,
    pub filename: String,
    pub project_name: String,
    pub po: String,
    pub vendor: String,
    pub verdict: AuditVerdict,
    pub verdict_label: String,
    pub status_engine: String,
    pub blocking_count: usize,
    pub metadata_count: usize,
    pub needs_metadata_update: bool,
    pub metadata_note: String,
    pub hierarchy_count: usize,
    pub cable_count: usize,
    pub style_or_data_count: usize,
    pub total_items: usize,
    pub issue_samples: Vec<String>,
    pub folder_anomalies: Vec<FolderAnomaly>,
    pub review_folder_count: usize,
    pub fixed: bool,
    pub previous_verdict: Option<String>,
    pub previous_blocking: Option<usize>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Task8AuditReport {
    pub total_files: usize,
    pub valid_count: usize,
    pub require_update_count: usize,
    pub invalid_count: usize,
    pub error_count: usize,
    pub fixed_count: usize,
    pub items: Vec<AuditItem>,
    pub summary_text: String,
    pub audit_time_secs: f64,
}

#[derive(Debug, Clone, Default)]
pub struct FixRouteOptions {
    pub input_root: Option<PathBuf>,
    pub output_root: Option<PathBuf>,
    pub keep_structure: bool,
    pub metadata: Option<Arc<MetadataTable>>,
}

pub fn collect_kmz_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in WalkDir::new(dir)
        .into_iter()
        .filter_entry(|e| e.file_name().to_str() != Some("_staging"))
        .filter_map(|e| e.ok())
    {
        let p = entry.path();
        if p.is_file()
            && p.extension()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.eq_ignore_ascii_case("kmz") || s.eq_ignore_ascii_case("kml"))
        {
            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if !name.starts_with('.') && !name.contains("__fixing") && !name.contains("__opt") {
                out.push(p.to_path_buf());
            }
        }
    }
    out.sort();
    out
}

pub fn classify_summary(raw: EngineSummary, kmz_path: &Path, filename: String) -> AuditItem {
    let only_no_homepass = raw.blocking_count == 1
        && raw.issue_samples.len() == 1
        && raw.issue_samples[0]
            .to_uppercase()
            .contains("HOMEPASS TIDAK DITEMUKAN");

    let needs_metadata_update = raw.metadata_count > 0
        || raw.status == "NEAD METADATA UPDATE"
        || raw.po.trim().is_empty();

    let (verdict, verdict_label) = if raw.blocking_count == 0 || only_no_homepass {
        if only_no_homepass {
            (AuditVerdict::Valid, "VALID (no HOMEPASS)".to_string())
        } else {
            (AuditVerdict::Valid, "VALID".to_string())
        }
    } else {
        (AuditVerdict::Invalid, "INVALID".to_string())
    };

    let metadata_note = if needs_metadata_update && verdict == AuditVerdict::Valid {
        if raw.po.trim().is_empty() && raw.metadata_count > 0 {
            format!("PO kosong + {} isu metadata", raw.metadata_count)
        } else if raw.po.trim().is_empty() {
            "PO kosong — perlu update metadata".to_string()
        } else {
            format!("{} isu metadata — perlu update", raw.metadata_count.max(1))
        }
    } else {
        String::new()
    };

    AuditItem {
        path: kmz_path.to_string_lossy().into_owned(),
        filename,
        project_name: raw.project_name,
        po: raw.po,
        vendor: String::new(),
        verdict,
        verdict_label,
        status_engine: raw.status,
        blocking_count: raw.blocking_count,
        metadata_count: raw.metadata_count,
        needs_metadata_update: needs_metadata_update && verdict == AuditVerdict::Valid,
        metadata_note,
        hierarchy_count: raw.hierarchy_count,
        cable_count: raw.cable_count,
        style_or_data_count: raw.style_or_data_count,
        total_items: raw.total,
        issue_samples: raw.issue_samples,
        folder_anomalies: Vec::new(),
        review_folder_count: 0,
        fixed: false,
        previous_verdict: None,
        previous_blocking: None,
        error: None,
    }
}

fn is_standard_ftth_folder_name(name: &str, depth: usize) -> Option<&'static str> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Some("Empty folder name");
    }
    let u = trimmed.to_ascii_uppercase();
    if u == "REVIEW"
        || u.starts_with("REVIEW_")
        || u.starts_with("REVIEW ")
        || u.contains("REVIEW")
        || u.contains("UNCLASSIFIED")
    {
        return Some("REVIEW folder");
    }
    if u == "UNKNOWN"
        || u == "TEMP"
        || u == "DRAFT"
        || u == "OLD"
        || u == "BACKUP"
        || u == "DUPLICATE"
        || u == "MISC"
        || u == "LAIN-LAIN"
        || u.contains("UNTITLED")
    {
        return Some("Non-standard / temporary folder");
    }
    // Depth 0 is typically the project/FDT root folder.
    if depth == 0 || RE_FDT_DELIVERED.is_match(trimmed) {
        return None;
    }
    let std_exact = matches!(
        u.as_str(),
        "CLUSTER"
            | "FEEDER"
            | "SUBFEEDER"
            | "SUB FEEDER"
            | "BACKBONE"
            | "FDT"
            | "FAT"
            | "ODC"
            | "ODP"
            | "OLT"
            | "POLE"
            | "POLES"
            | "TIANG"
            | "EXISTING POLE"
            | "NEW POLE"
            | "JOINT CLOSURE"
            | "JC"
            | "JB"
            | "JBS"
            | "CLOSURE"
            | "CABLE"
            | "DISTRIBUTION CABLE"
            | "FEEDER CABLE"
            | "SUBFEEDER CABLE"
            | "DROP WIRE"
            | "DROP CABLE"
            | "SLACK"
            | "SLACK HANGER"
            | "HP"
            | "HP COVER"
            | "HOMEPASS"
            | "HOME PASS"
            | "BOUNDARY"
            | "BOUNDARY CLUSTER"
            | "BOUNDARY FAT"
            | "SPLITTER"
            | "HANDHOLE"
            | "MANHOLE"
            | "DUCT"
            | "TRENCHING"
            | "CUSTOMER"
            | "HOUSECOUNT"
    );
    if std_exact
        || u.starts_with("LINE ")
        || u.starts_with("LINE_")
        || u == "LINE"
        || u.starts_with("NEW POLE")
        || u.starts_with("EXISTING POLE")
        || u.starts_with("POLE ")
        || u.starts_with("EXT POLE")
        || u.starts_with("FAT ")
        || u.starts_with("FDT ")
        || u.starts_with("CABLE ")
        || u.starts_with("SLACK ")
        || u.starts_with("HP ")
        || u.starts_with("BOUNDARY ")
        || u.starts_with("JOINT CLOSURE")
        || u.starts_with("DISTRIBUTION ")
        || u.starts_with("FEEDER ")
        || u.starts_with("SUBFEEDER ")
        || u.starts_with("PO ")
    {
        return None;
    }
    Some("Non-standard folder")
}

fn count_placemarks_under(tree: &crate::kml::model::Tree, id: crate::kml::model::NodeId) -> usize {
    let mut cnt = 0usize;
    let mut stack = vec![id];
    while let Some(cur) = stack.pop() {
        for c in tree.children(cur) {
            let tag = local_tag_of(tree, c);
            if tag == "Placemark" {
                cnt += 1;
            } else if tag == "Folder" || tag == "Document" {
                stack.push(c);
            }
        }
    }
    cnt
}

pub fn detect_folder_anomalies(tree: &crate::kml::model::Tree) -> Vec<FolderAnomaly> {
    let mut out = Vec::new();
    let doc = crate::validator::dom::document_root(tree);

    fn walk(
        tree: &crate::kml::model::Tree,
        node: crate::kml::model::NodeId,
        depth: usize,
        path: &mut Vec<String>,
        out: &mut Vec<FolderAnomaly>,
    ) {
        for c in tree.children(node) {
            if local_tag_of(tree, c) != "Folder" {
                continue;
            }
            let name = tree
                .children(c)
                .iter()
                .copied()
                .find(|&ch| local_tag_of(tree, ch) == "name")
                .and_then(|nid| tree.nodes[nid].as_ref())
                .and_then(|el| el.text.as_deref())
                .unwrap_or("")
                .trim()
                .to_string();
            path.push(if name.is_empty() {
                "(unnamed)".to_string()
            } else {
                name.clone()
            });
            if let Some(reason) = is_standard_ftth_folder_name(&name, depth) {
                let item_count = count_placemarks_under(tree, c);
                out.push(FolderAnomaly {
                    path: path.join(" / "),
                    name: if name.is_empty() {
                        "(unnamed)".to_string()
                    } else {
                        name.clone()
                    },
                    item_count,
                    reason: reason.to_string(),
                });
            }
            walk(tree, c, depth + 1, path, out);
            path.pop();
        }
    }

    let mut path = Vec::new();
    walk(tree, doc, 0, &mut path, &mut out);
    // Prioritize REVIEW folders first, then by item count descending.
    out.sort_by(|a, b| {
        let a_rev = a.reason == "REVIEW folder";
        let b_rev = b.reason == "REVIEW folder";
        b_rev
            .cmp(&a_rev)
            .then_with(|| b.item_count.cmp(&a.item_count))
            .then_with(|| a.path.cmp(&b.path))
    });
    out
}

fn attach_folder_anomalies(item: &mut AuditItem, tree: &crate::kml::model::Tree) {
    let anomalies = detect_folder_anomalies(tree);
    item.review_folder_count = anomalies
        .iter()
        .filter(|a| a.reason == "REVIEW folder")
        .count();
    item.folder_anomalies = anomalies;
}

pub fn audit_single_kmz(kmz_path: &Path) -> Result<AuditItem, String> {
    let filename = kmz_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown.kmz")
        .to_string();

    let parse_and_eval = || -> Result<AuditItem, String> {
        let bytes = fs::read(kmz_path).map_err(|e| format!("read {}: {e}", kmz_path.display()))?;
        let kml_str = validator::extract_kml_string_from_bytes(&bytes)?;
        let parsed = crate::kml::parse(&kml_str)?;
        let raw = validator::validate_tree(&parsed.tree, &filename);
        let mut item = classify_summary(raw, kmz_path, filename.clone());
        attach_folder_anomalies(&mut item, &parsed.tree);
        Ok(item)
    };

    match parse_and_eval() {
        Ok(item) => Ok(item),
        Err(err) => Ok(AuditItem {
            path: kmz_path.to_string_lossy().into_owned(),
            filename,
            project_name: String::new(),
            po: String::new(),
            vendor: String::new(),
            verdict: AuditVerdict::Error,
            verdict_label: "ERROR".to_string(),
            status_engine: "ERROR".to_string(),
            blocking_count: 0,
            metadata_count: 0,
            needs_metadata_update: false,
            metadata_note: String::new(),
            hierarchy_count: 0,
            cable_count: 0,
            style_or_data_count: 0,
            total_items: 0,
            issue_samples: vec![err.clone()],
            folder_anomalies: Vec::new(),
            review_folder_count: 0,
            fixed: false,
            previous_verdict: None,
            previous_blocking: None,
            error: Some(err),
        }),
    }
}

/// Strip GeoFlow/Task8 standardization stage suffixes from a KMZ/KML stem
/// (e.g. `TST-AAE-D04_LEVELS_STD_FOLDERED_STD_ICONS` -> `TST-AAE-D04`).
pub fn clean_fixed_stem(stem: &str) -> String {
    let mut s = stem.trim().to_string();
    let upper = s.to_ascii_uppercase();
    if let Some(idx) = upper.find("_LEVELS_MYREP") {
        s.truncate(idx);
    }
    const SUFFIXES: &[&str] = &[
        "_LEVELS_STD_FOLDERED_STD_ICONS",
        "_LEVELS_STD_FOLDERED",
        "_STD_FOLDERED_STD_ICONS",
        "_STD_FOLDERED",
        "_STD_ICONS",
        "_LEVELS",
    ];
    loop {
        let u = s.to_ascii_uppercase();
        let mut stripped = false;
        for suf in SUFFIXES {
            if u.ends_with(suf) && s.len() > suf.len() {
                s.truncate(s.len() - suf.len());
                stripped = true;
                break;
            }
        }
        if !stripped {
            break;
        }
    }
    let trimmed = s.trim_end_matches(|c: char| c == '_' || c == '-' || c.is_whitespace());
    if trimmed.is_empty() {
        stem.to_string()
    } else {
        trimmed.to_string()
    }
}

fn clean_kmz_filename(path: &Path) -> String {
    let raw_stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("output");
    format!("{}.kmz", clean_fixed_stem(raw_stem))
}

fn path_is_inside(path: &Path, root: &Path) -> bool {
    let abs_p = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let abs_r = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    abs_p.starts_with(&abs_r)
}

fn remove_old_output_file(src_path: &Path, dst_path: &Path, route: Option<&FixRouteOptions>) {
    let Some(out_root) = route.and_then(|r| r.output_root.as_deref()) else {
        return;
    };
    if !path_is_inside(src_path, out_root) {
        return;
    }
    let same = fs::canonicalize(src_path)
        .ok()
        .zip(fs::canonicalize(dst_path).ok())
        .is_some_and(|(a, b)| a == b);
    if !same && src_path.is_file() {
        let _ = fs::remove_file(src_path);
    }
}

fn sanitize_filename_component(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            _ => c,
        })
        .collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn extract_fdt_codes_from_str(s: &str) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for cap in RE_FDT_DELIVERED.captures_iter(s) {
        if let Some(m) = cap.get(1) {
            let code = m.as_str().to_ascii_uppercase();
            if seen.insert(code.clone()) {
                out.push(code);
            }
        }
    }
    out
}

fn extract_variant_tag(stem: &str) -> String {
    if let Some(cap) = RE_VARIANT_TAG.captures(stem)
        && let Some(m) = cap.get(1)
    {
        return format!("__{}", m.as_str());
    }
    String::new()
}

pub fn resolve_delivered_name(
    src_path: &Path,
    project_name: &str,
    extracted_po: &str,
    metadata: Option<&MetadataTable>,
) -> (String, String, String) {
    let raw_stem = src_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("output");
    let parent_name = src_path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("");

    let mut codes = extract_fdt_codes_from_str(project_name);
    if codes.is_empty() {
        codes = extract_fdt_codes_from_str(raw_stem);
    }
    if codes.is_empty() {
        codes = extract_fdt_codes_from_str(parent_name);
    }

    let mut meta_po = String::new();
    let mut meta_vendor = String::new();
    if let Some(tbl) = metadata {
        for code in &codes {
            if let Some(entry) = tbl.lookup(code) {
                if meta_po.is_empty() && !entry.po.is_empty() {
                    meta_po = entry.po.clone();
                }
                if meta_vendor.is_empty() && !entry.vendor.is_empty() {
                    meta_vendor = entry.vendor.clone();
                }
                if !meta_po.is_empty() && !meta_vendor.is_empty() {
                    break;
                }
            }
        }
        if meta_po.is_empty() && meta_vendor.is_empty() {
            if let Some(entry) = tbl.lookup(&clean_fixed_stem(raw_stem)) {
                meta_po = entry.po.clone();
                meta_vendor = entry.vendor.clone();
            }
        }
    }

    let final_po = if !meta_po.is_empty() {
        clean_po_value(&meta_po)
    } else {
        clean_po_value(extracted_po)
    };
    let final_vendor = meta_vendor.trim().to_string();

    let base_fdt = if !codes.is_empty() {
        codes.join(" & ")
    } else {
        clean_fixed_stem(raw_stem)
    };
    let variant = extract_variant_tag(raw_stem);
    let stem = if !final_po.is_empty() && !final_vendor.is_empty() {
        format!("PO {final_po}_{base_fdt}_{final_vendor}{variant}")
    } else if !final_po.is_empty() {
        format!("PO {final_po}_{base_fdt}{variant}")
    } else {
        format!("{base_fdt}{variant}")
    };
    let safe_stem = sanitize_filename_component(&stem);
    (format!("{safe_stem}.kmz"), final_po, final_vendor)
}

fn local_tag_of(tree: &crate::kml::model::Tree, id: crate::kml::model::NodeId) -> &str {
    tree.nodes[id]
        .as_ref()
        .map(|e| e.tag.rsplit('}').next().unwrap_or(&e.tag))
        .unwrap_or("")
}

fn set_document_name_in_tree(tree: &mut crate::kml::model::Tree, doc_name: &str) {
    let root = tree.root;
    let doc_id = tree
        .children(root)
        .iter()
        .copied()
        .find(|&c| local_tag_of(tree, c) == "Document")
        .unwrap_or(root);
    let existing_name = tree
        .children(doc_id)
        .iter()
        .copied()
        .find(|&c| local_tag_of(tree, c) == "name");
    if let Some(nid) = existing_name {
        if let Some(el) = tree.nodes[nid].as_mut() {
            el.text = Some(doc_name.to_string());
        }
    } else {
        let ns_prefix = tree.nodes[doc_id]
            .as_ref()
            .and_then(|e| e.tag.split_once('}').map(|(ns, _)| format!("{ns}}}")))
            .unwrap_or_default();
        let nid = tree.create(format!("{ns_prefix}name"));
        if let Some(el) = tree.nodes[nid].as_mut() {
            el.text = Some(doc_name.to_string());
        }
        tree.insert_child(doc_id, 0, nid);
    }
}

fn repack_kmz_with_tree(tree: &crate::kml::model::Tree) -> Result<Vec<u8>, String> {
    let xml = crate::kml::to_string(tree);
    let mut cursor = std::io::Cursor::new(Vec::new());
    {
        let mut zw = ZipWriter::new(&mut cursor);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        zw.start_file("doc.kml", opts).map_err(|e| e.to_string())?;
        zw.write_all(xml.as_bytes()).map_err(|e| e.to_string())?;
        zw.finish().map_err(|e| e.to_string())?;
    }
    Ok(cursor.into_inner())
}

pub fn compute_fix_dest_named(
    src_path: &Path,
    delivered_name: &str,
    route: Option<&FixRouteOptions>,
) -> PathBuf {
    let Some(r) = route else {
        return src_path.with_file_name(delivered_name);
    };
    let (Some(in_root), Some(out_root)) = (&r.input_root, &r.output_root) else {
        return src_path.with_file_name(delivered_name);
    };
    let abs_src = fs::canonicalize(src_path).unwrap_or_else(|_| src_path.to_path_buf());
    let abs_in = fs::canonicalize(in_root).unwrap_or_else(|_| in_root.clone());
    let abs_out = fs::canonicalize(out_root).unwrap_or_else(|_| out_root.clone());

    if abs_src.starts_with(&abs_out) {
        return abs_src.with_file_name(delivered_name);
    }
    if abs_src.starts_with(&abs_in) {
        if r.keep_structure
            && let Ok(rel) = abs_src.strip_prefix(&abs_in)
        {
            return out_root.join(rel).with_file_name(delivered_name);
        }
        return out_root.join(delivered_name);
    }
    abs_src.with_file_name(delivered_name)
}

pub fn compute_fix_dest(src_path: &Path, route: Option<&FixRouteOptions>) -> PathBuf {
    let clean_name = clean_kmz_filename(src_path);
    compute_fix_dest_named(src_path, &clean_name, route)
}

fn copy_or_pack_kmz_to(src_path: &Path, dst_path: &Path) -> Result<(), String> {
    let same = fs::canonicalize(src_path)
        .ok()
        .zip(fs::canonicalize(dst_path).ok())
        .is_some_and(|(a, b)| a == b);
    if same {
        return Ok(());
    }
    if let Some(parent) = dst_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
    }
    let is_kml = src_path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("kml"));
    if is_kml {
        let bytes = fs::read(src_path).map_err(|e| format!("read {}: {e}", src_path.display()))?;
        let f = File::create(dst_path).map_err(|e| format!("create {}: {e}", dst_path.display()))?;
        let mut zw = ZipWriter::new(f);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        zw.start_file("doc.kml", opts).map_err(|e| e.to_string())?;
        zw.write_all(&bytes).map_err(|e| e.to_string())?;
        zw.finish().map_err(|e| e.to_string())?;
        Ok(())
    } else {
        fs::copy(src_path, dst_path)
            .map(|_| ())
            .map_err(|e| format!("copy {} -> {}: {e}", src_path.display(), dst_path.display()))
    }
}

pub fn fix_single_kmz_to(src_path: &Path, dst_path: &Path) -> Result<AuditItem, String> {
    fix_single_kmz_with_baseline(src_path, dst_path, None, None, "")
}

pub fn fix_single_kmz_with_baseline(
    src_path: &Path,
    dst_path: &Path,
    known_pre_blocking: Option<usize>,
    route: Option<&FixRouteOptions>,
    orig_project_name: &str,
) -> Result<AuditItem, String> {
    let raw_bytes = fs::read(src_path)
        .map_err(|e| format!("failed to read {}: {e}", src_path.display()))?;
    let initial_filename = dst_path
        .file_name()
        .and_then(|s| s.to_str())
        .or_else(|| src_path.file_name().and_then(|s| s.to_str()))
        .unwrap_or("output.kmz")
        .to_string();

    // Only run pre-validation when caller didn't already audit this file.
    let pre_sum = if known_pre_blocking.is_none() {
        validator::validate_kmz_bytes(&raw_bytes, &initial_filename).ok()
    } else {
        None
    };
    let pre_blocking = known_pre_blocking.or_else(|| pre_sum.as_ref().map(|p| p.blocking_count));

    // Stage A (Task8 optimize.rs + passes/*): clean REVIEW, dedup, snap slacks, move cables/JC,
    // then Stage B (fix_all.rs v4.70) on the optimized bytes.
    let work_bytes: Vec<u8> = if src_path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("kmz"))
    {
        let opt_parent = dst_path.parent().unwrap_or_else(|| Path::new("."));
        let _ = fs::create_dir_all(opt_parent);
        let opt_stem = dst_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("out");
        let opt_tmp = opt_parent.join(format!("{opt_stem}.__opt.kmz"));
        let opt_res = crate::optimize::process_single_kmz_auto(
            &src_path.to_string_lossy(),
            Some(&opt_tmp.to_string_lossy()),
            true,
            false,
            &RE_FDT_TASK8_OPT,
        );
        let bytes_after_opt = match opt_res {
            Ok(Some(_)) => fs::read(&opt_tmp).unwrap_or_else(|_| raw_bytes.clone()),
            _ => raw_bytes.clone(),
        };
        let _ = fs::remove_file(&opt_tmp);
        bytes_after_opt
    } else {
        raw_bytes.clone()
    };

    let (mut out_bytes, mut fixed_tree) = fix_all::fix_kmz_bytes(&work_bytes, &initial_filename)?;
    let mut post_sum = validator::validate_tree(&fixed_tree, &initial_filename);

    let meta_ref = route.and_then(|r| r.metadata.as_deref());
    let proj_hint = if !post_sum.project_name.is_empty() {
        post_sum.project_name.as_str()
    } else {
        orig_project_name
    };
    let (delivered_name, resolved_po, resolved_vendor) =
        resolve_delivered_name(src_path, proj_hint, &post_sum.po, meta_ref);
    let final_dst = if route.is_some() {
        compute_fix_dest_named(src_path, &delivered_name, route)
    } else {
        dst_path.with_file_name(&delivered_name)
    };

    // If metadata supplied PO or Vendor, stamp <Document><name> so re-validation sees PO immediately.
    if !resolved_po.is_empty() && (post_sum.po.trim().is_empty() || !resolved_vendor.is_empty()) {
        let doc_stem = delivered_name
            .strip_suffix(".kmz")
            .unwrap_or(&delivered_name);
        set_document_name_in_tree(&mut fixed_tree, doc_stem);
        if let Ok(repacked) = repack_kmz_with_tree(&fixed_tree) {
            out_bytes = repacked;
            post_sum = validator::validate_tree(&fixed_tree, &delivered_name);
        }
    }

    let parent = final_dst.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
    let stem = final_dst
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("out");
    let tmp_out = parent.join(format!("{stem}.__fixing.kmz"));

    // Guard against blocker regression (matching Task8 runner.rs).
    if let Some(prev_b) = pre_blocking
        && post_sum.blocking_count > prev_b
    {
        copy_or_pack_kmz_to(src_path, &final_dst)?;
        let fallback_sum = pre_sum
            .or_else(|| validator::validate_kmz_bytes(&raw_bytes, &delivered_name).ok())
            .unwrap_or(post_sum);
        let mut item = classify_summary(fallback_sum, &final_dst, delivered_name);
        if !resolved_po.is_empty() && item.po.trim().is_empty() {
            item.po = resolved_po;
        }
        item.vendor = resolved_vendor;
        return Ok(item);
    }

    fs::write(&tmp_out, &out_bytes)
        .map_err(|e| format!("failed to write {}: {e}", tmp_out.display()))?;
    fs::rename(&tmp_out, &final_dst).map_err(|e| {
        let _ = fs::remove_file(&tmp_out);
        format!("failed to move fixed file to {}: {e}", final_dst.display())
    })?;

    let mut item = classify_summary(post_sum, &final_dst, delivered_name);
    attach_folder_anomalies(&mut item, &fixed_tree);
    if !resolved_po.is_empty() && item.po.trim().is_empty() {
        item.po = resolved_po;
    }
    item.vendor = resolved_vendor;
    Ok(item)
}

pub fn fix_single_kmz(kmz_path: &Path) -> Result<AuditItem, String> {
    let dst = kmz_path.with_extension("kmz");
    fix_single_kmz_to(kmz_path, &dst)
}

pub fn build_report_from_items(items: Vec<AuditItem>, elapsed_secs: f64) -> Task8AuditReport {
    let mut valid_count = 0;
    let mut require_update_count = 0;
    let mut invalid_count = 0;
    let mut error_count = 0;
    let mut fixed_count = 0;

    for item in &items {
        if item.fixed {
            fixed_count += 1;
        }
        match item.verdict {
            AuditVerdict::Valid => valid_count += 1,
            AuditVerdict::RequireUpdate => require_update_count += 1,
            AuditVerdict::Invalid => invalid_count += 1,
            AuditVerdict::Error => error_count += 1,
        }
    }

    let total = items.len();
    let summary_text = if fixed_count > 0 {
        format!(
            "{total} file(s) · {valid_count} Valid · {invalid_count} Invalid · {require_update_count} Require Update · {fixed_count} Fixed"
        )
    } else {
        format!(
            "{total} file(s) · {valid_count} Valid · {invalid_count} Invalid · {require_update_count} Require Update"
        )
    };

    Task8AuditReport {
        total_files: total,
        valid_count,
        require_update_count,
        invalid_count,
        error_count,
        fixed_count,
        items,
        summary_text,
        audit_time_secs: elapsed_secs,
    }
}

pub fn run_batch_audit(
    files: &[PathBuf],
    cancel: Option<&AtomicBool>,
    on_progress: Option<&(dyn Fn(usize, usize, &str) + Send + Sync)>,
) -> Result<Task8AuditReport, String> {
    let t0 = Instant::now();
    let total = files.len();
    if total == 0 {
        return Ok(Task8AuditReport::default());
    }

    let worker_count = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(total)
        .max(1);

    let next_idx = AtomicUsize::new(0);
    let done_cnt = AtomicUsize::new(0);

    let items = std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(worker_count);
        for _ in 0..worker_count {
            handles.push(scope.spawn(|| {
                let mut local = Vec::new();
                loop {
                    if let Some(c) = cancel
                        && c.load(Ordering::SeqCst)
                    {
                        break;
                    }
                    let i = next_idx.fetch_add(1, Ordering::Relaxed);
                    if i >= files.len() {
                        break;
                    }
                    let p = &files[i];
                    let fname = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
                    let item = audit_single_kmz(p).unwrap_or_else(|e| AuditItem {
                        path: p.to_string_lossy().into_owned(),
                        filename: fname.to_string(),
                        project_name: String::new(),
                        po: String::new(),
                        vendor: String::new(),
                        verdict: AuditVerdict::Error,
                        verdict_label: "ERROR".to_string(),
                        status_engine: "ERROR".to_string(),
                        blocking_count: 0,
                        metadata_count: 0,
                        needs_metadata_update: false,
                        metadata_note: String::new(),
                        hierarchy_count: 0,
                        cable_count: 0,
                        style_or_data_count: 0,
                        total_items: 0,
                        issue_samples: vec![e.clone()],
                        folder_anomalies: Vec::new(),
                        review_folder_count: 0,
                        fixed: false,
                        previous_verdict: None,
                        previous_blocking: None,
                        error: Some(e),
                    });
                    let d = done_cnt.fetch_add(1, Ordering::Relaxed) + 1;
                    if let Some(cb) = on_progress {
                        cb(d, total, &item.filename);
                    }
                    local.push((i, item));
                }
                local
            }));
        }

        let mut all = Vec::with_capacity(total);
        for h in handles {
            if let Ok(part) = h.join() {
                all.extend(part);
            }
        }
        all.sort_by_key(|&(idx, _)| idx);
        all.into_iter().map(|(_, item)| item).collect::<Vec<_>>()
    });

    Ok(build_report_from_items(items, t0.elapsed().as_secs_f64()))
}

pub fn run_batch_fix_all_routed(
    current_report: &Task8AuditReport,
    route: Option<&FixRouteOptions>,
    cancel: Option<&AtomicBool>,
    on_progress: Option<&(dyn Fn(usize, usize, &str) + Send + Sync)>,
) -> Result<Task8AuditReport, String> {
    let t0 = Instant::now();
    let mut updated_items = current_report.items.clone();

    let invalid_indices: Vec<usize> = updated_items
        .iter()
        .enumerate()
        .filter_map(|(idx, it)| {
            if it.verdict == AuditVerdict::Invalid {
                Some(idx)
            } else {
                None
            }
        })
        .collect();

    // Copy non-invalid files from Input/ -> Output/ or clean suffixed filenames in Output/.
    if let Some(r) = route
        && r.output_root.is_some()
    {
        let meta_ref = r.metadata.as_deref();
        for (idx, item) in updated_items.iter_mut().enumerate() {
            if invalid_indices.contains(&idx) {
                continue;
            }
            let src = PathBuf::from(&item.path);
            let (delivered_name, resolved_po, resolved_vendor) =
                resolve_delivered_name(&src, &item.project_name, &item.po, meta_ref);
            let dst = compute_fix_dest_named(&src, &delivered_name, route);
            if !resolved_po.is_empty() && item.po.trim().is_empty() {
                item.po = resolved_po;
            }
            if !resolved_vendor.is_empty() {
                item.vendor = resolved_vendor;
            }
            if dst != src && copy_or_pack_kmz_to(&src, &dst).is_ok() {
                remove_old_output_file(&src, &dst, route);
                item.path = dst.to_string_lossy().into_owned();
                item.filename = delivered_name;
            }
        }
    }

    let total_invalid = invalid_indices.len();
    if total_invalid == 0 {
        return Ok(build_report_from_items(
            updated_items,
            current_report.audit_time_secs,
        ));
    }

    let next_i = AtomicUsize::new(0);
    let done_cnt = AtomicUsize::new(0);
    let worker_count = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(total_invalid)
        .max(1);

    let fixed_results = std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(worker_count);
        for _ in 0..worker_count {
            handles.push(scope.spawn(|| {
                let mut local = Vec::new();
                loop {
                    if let Some(c) = cancel
                        && c.load(Ordering::SeqCst)
                    {
                        break;
                    }
                    let k = next_i.fetch_add(1, Ordering::Relaxed);
                    if k >= invalid_indices.len() {
                        break;
                    }
                    let item_idx = invalid_indices[k];
                    let orig_item = &updated_items[item_idx];
                    let prev_verdict = orig_item.verdict_label.clone();
                    let prev_blocking = orig_item.blocking_count;
                    let src_p = PathBuf::from(&orig_item.path);
                    let dst_p = compute_fix_dest(&src_p, route);

                    let res = fix_single_kmz_with_baseline(
                        &src_p,
                        &dst_p,
                        Some(prev_blocking),
                        route,
                        &orig_item.project_name,
                    );
                    let d = done_cnt.fetch_add(1, Ordering::Relaxed) + 1;
                    if let Some(cb) = on_progress {
                        cb(d, total_invalid, &orig_item.filename);
                    }
                    match res {
                        Ok(mut fixed_item) => {
                            let final_p = PathBuf::from(&fixed_item.path);
                            remove_old_output_file(&src_p, &final_p, route);
                            fixed_item.fixed = true;
                            fixed_item.previous_verdict = Some(prev_verdict);
                            fixed_item.previous_blocking = Some(prev_blocking);
                            local.push((item_idx, fixed_item));
                        }
                        Err(err) => {
                            let mut failed_item = orig_item.clone();
                            failed_item.error = Some(err);
                            local.push((item_idx, failed_item));
                        }
                    }
                }
                local
            }));
        }

        let mut all = Vec::new();
        for h in handles {
            if let Ok(part) = h.join() {
                all.extend(part);
            }
        }
        all
    });

    for (item_idx, new_item) in fixed_results {
        updated_items[item_idx] = new_item;
    }

    Ok(build_report_from_items(
        updated_items,
        current_report.audit_time_secs + t0.elapsed().as_secs_f64(),
    ))
}

pub fn run_batch_fix_all(
    current_report: &Task8AuditReport,
    cancel: Option<&AtomicBool>,
    on_progress: Option<&(dyn Fn(usize, usize, &str) + Send + Sync)>,
) -> Result<Task8AuditReport, String> {
    run_batch_fix_all_routed(current_report, None, cancel, on_progress)
}

pub fn run_single_item_fix(
    current_report: &Task8AuditReport,
    target_path: &str,
    route: Option<&FixRouteOptions>,
) -> Result<(Task8AuditReport, AuditItem), String> {
    let t0 = Instant::now();
    let mut updated_items = current_report.items.clone();
    let Some(idx) = updated_items.iter().position(|it| it.path == target_path) else {
        return Err(format!("item not found in report: {target_path}"));
    };
    let orig_item = &updated_items[idx];
    let prev_verdict = orig_item.verdict_label.clone();
    let prev_blocking = orig_item.blocking_count;
    let src_p = PathBuf::from(&orig_item.path);
    let dst_p = compute_fix_dest(&src_p, route);

    let mut fixed_item = fix_single_kmz_with_baseline(
        &src_p,
        &dst_p,
        Some(prev_blocking),
        route,
        &orig_item.project_name,
    )?;
    let final_p = PathBuf::from(&fixed_item.path);
    remove_old_output_file(&src_p, &final_p, route);
    fixed_item.fixed = true;
    fixed_item.previous_verdict = Some(prev_verdict);
    fixed_item.previous_blocking = Some(prev_blocking);
    updated_items[idx] = fixed_item.clone();

    let rep = build_report_from_items(
        updated_items,
        current_report.audit_time_secs + t0.elapsed().as_secs_f64(),
    );
    Ok((rep, fixed_item))
}

pub fn export_verdict_report_markdown(report: &Task8AuditReport, dest: &Path) -> Result<(), String> {
    let mut lines = Vec::new();
    lines.push("# FTTH Validation & Verdict Report".to_string());
    lines.push(String::new());
    lines.push(format!("- **Total files**: {}", report.total_files));
    lines.push(format!("- **VALID**: {}", report.valid_count));
    lines.push(format!("- **REQUIRE UPDATE**: {}", report.require_update_count));
    lines.push(format!("- **INVALID**: {}", report.invalid_count));
    lines.push(format!("- **ERROR**: {}", report.error_count));
    if report.fixed_count > 0 {
        lines.push(format!("- **Fixed by Fix All**: {}", report.fixed_count));
    }
    lines.push(String::new());
    lines.push("## Detailed Verdicts".to_string());
    lines.push(String::new());
    lines.push("| No | File Name | Verdict | Blockers | Status | PO | Project |".to_string());
    lines.push("|---|---|---|---|---|---|---|".to_string());

    for (i, item) in report.items.iter().enumerate() {
        let blockers_str = if let (Some(prev), true) = (item.previous_blocking, item.fixed) {
            format!("{} -> {} (Fixed)", prev, item.blocking_count)
        } else {
            item.blocking_count.to_string()
        };
        lines.push(format!(
            "| {} | `{}` | **{}** | {} | {} | {} | {} |",
            i + 1,
            item.filename,
            item.verdict_label,
            blockers_str,
            item.status_engine,
            if item.po.is_empty() { "-" } else { &item.po },
            if item.project_name.is_empty() { "-" } else { &item.project_name }
        ));
    }

    lines.push(String::new());
    let invalid_items: Vec<&AuditItem> = report
        .items
        .iter()
        .filter(|it| it.verdict == AuditVerdict::Invalid || !it.issue_samples.is_empty())
        .collect();

    if !invalid_items.is_empty() {
        lines.push("## Issues Breakdown".to_string());
        lines.push(String::new());
        for it in invalid_items {
            lines.push(format!("### `{}` ({})", it.filename, it.verdict_label));
            if it.issue_samples.is_empty() {
                lines.push("_No issue samples recorded._".to_string());
            } else {
                for sample in &it.issue_samples {
                    lines.push(format!("- {}", sample.replace('\n', " ")));
                }
            }
            lines.push(String::new());
        }
    }

    if let Some(parent) = dest.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let text = lines.join("\n");
    fs::write(dest, text).map_err(|e| format!("failed to write {}: {e}", dest.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_verdict_classification_logic() {
        let p = Path::new("test.kmz");

        let raw1 = EngineSummary {
            status: "READY".to_string(),
            po: "12345".to_string(),
            project_name: "Proj A".to_string(),
            total: 100,
            blocking_count: 0,
            metadata_count: 0,
            ..Default::default()
        };
        let it1 = classify_summary(raw1, p, "test.kmz".to_string());
        assert_eq!(it1.verdict, AuditVerdict::Valid);
        assert_eq!(it1.verdict_label, "VALID");

        let raw2 = EngineSummary {
            status: "READY".to_string(),
            po: "".to_string(),
            project_name: "Proj B".to_string(),
            total: 100,
            blocking_count: 0,
            metadata_count: 0,
            ..Default::default()
        };
        let it2 = classify_summary(raw2, p, "test.kmz".to_string());
        assert_eq!(it2.verdict, AuditVerdict::Valid);
        assert_eq!(it2.verdict_label, "VALID");
        assert!(it2.needs_metadata_update);
        assert!(!it2.metadata_note.is_empty());

        let raw3 = EngineSummary {
            status: "REVIEW".to_string(),
            po: "12345".to_string(),
            project_name: "Proj C".to_string(),
            total: 100,
            blocking_count: 1,
            metadata_count: 0,
            issue_samples: vec!["Mandatory CLUSTER: HOMEPASS tidak ditemukan".to_string()],
            ..Default::default()
        };
        let it3 = classify_summary(raw3, p, "test.kmz".to_string());
        assert_eq!(it3.verdict, AuditVerdict::Valid);
        assert_eq!(it3.verdict_label, "VALID (no HOMEPASS)");

        let raw4 = EngineSummary {
            status: "REVIEW".to_string(),
            po: "12345".to_string(),
            project_name: "Proj D".to_string(),
            total: 100,
            blocking_count: 5,
            metadata_count: 0,
            issue_samples: vec!["Cable missing".to_string()],
            ..Default::default()
        };
        let it4 = classify_summary(raw4, p, "test.kmz".to_string());
        assert_eq!(it4.verdict, AuditVerdict::Invalid);
        assert_eq!(it4.verdict_label, "INVALID");

        assert_eq!(
            clean_fixed_stem("TST-AAE-D04_LEVELS_STD_FOLDERED_STD_ICONS"),
            "TST-AAE-D04"
        );
        assert_eq!(
            clean_fixed_stem("TST-AAI-D05 & TST-AAI-D06_LEVELS_STD_FOLDERED_STD_ICONS"),
            "TST-AAI-D05 & TST-AAI-D06"
        );
        assert_eq!(
            clean_fixed_stem("TST-AAJ-D29_LEVELS_MYREP_STD"),
            "TST-AAJ-D29"
        );
    }

    #[test]
    fn test_native_validate_and_fix_kmz_bytes() {
        let kml = r#"<?xml version="1.0" encoding="UTF-8"?>
<kml xmlns="http://www.opengis.net/kml/2.2">
<Document>
  <name>PO12345 - TNG-TEST-D01</name>
  <Folder><name>TNG-TEST-D01</name>
    <Folder><name>CLUSTER</name>
      <Folder><name>LINE A</name>
        <Folder><name>FDT</name>
          <Placemark><name>FDT-01 48C</name><Point><coordinates>106.7,-6.2,0</coordinates></Point></Placemark>
        </Folder>
        <Folder><name>FAT</name>
          <Placemark><name>FAT-01 16C</name><Point><coordinates>106.7001,-6.2001,0</coordinates></Point></Placemark>
        </Folder>
        <Folder><name>NEW POLE 7-4</name>
          <Placemark><name>NP-01 7-4</name><Point><coordinates>106.70005,-6.20005,0</coordinates></Point></Placemark>
        </Folder>
        <Folder><name>DISTRIBUTION CABLE</name>
          <Placemark><name>TNG-TEST-D01-S01-C01-24C-2T-AE-15m</name><LineString><coordinates>106.7,-6.2,0 106.7001,-6.2001,0</coordinates></LineString></Placemark>
        </Folder>
      </Folder>
    </Folder>
  </Folder>
</Document>
</kml>"#;
        let sum = validator::validate_kmz_bytes(kml.as_bytes(), "PO12345_TNG-TEST-D01.kml")
            .expect("validate kml bytes");
        assert_eq!(sum.po, "12345");
        assert!(sum.total >= 4);

        let (fixed_kmz, fixed_tree) =
            fix_all::fix_kmz_bytes(kml.as_bytes(), "PO12345_TNG-TEST-D01.kmz")
                .expect("fix_kmz_bytes on kml");
        assert!(!fixed_kmz.is_empty());
        let fixed_sum = validator::validate_tree(&fixed_tree, "PO12345_TNG-TEST-D01.kmz");
        assert!(fixed_sum.total >= 4);
    }
}
