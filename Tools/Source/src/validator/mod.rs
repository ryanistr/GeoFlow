#![allow(dead_code, unused_imports, unused_variables)]

pub mod assets_cables;
pub mod bridge;
pub mod dom;
pub mod dup;
pub mod item_rules;
pub mod mandatory;
pub mod remarks;

use crate::kml::model::Tree;
use crate::kml::parser;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read};
use std::sync::LazyLock;
use zip::ZipArchive;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineSummary {
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub po: String,
    #[serde(default)]
    pub project_name: String,
    #[serde(default)]
    pub total: usize,
    #[serde(default)]
    pub blocking_count: usize,
    #[serde(default)]
    pub metadata_count: usize,
    #[serde(default)]
    pub hierarchy_count: usize,
    #[serde(default)]
    pub cable_count: usize,
    #[serde(default)]
    pub style_or_data_count: usize,
    #[serde(default)]
    pub issue_samples: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineIssue {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub issue: String,
}

static RE_HIERARCHY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)Folder|Klasifikasi|Anchor|LINE DROP WIRE").unwrap());
static RE_CABLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)Cable|core|FAT|FDT|Pole|Joint|capacity|Type").unwrap());
static RE_SLACK_HANGER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)Slack Hanger").unwrap());
static RE_NAME_CORE_C: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b\d+\s*C\b").unwrap());

pub fn validate_tree(tree: &Tree, file_name: &str) -> EngineSummary {
    let _doc_cache_guard = assets_cables::begin_doc_cache(tree);
    let doc = dom::document_root(tree);
    let project_name = assets_cables::get_project_name(tree, file_name);
    let po = assets_cables::extract_po_number(tree, &project_name, file_name);
    let pm_list = dom::placemarks(tree, doc);
    let styles = dom::StyleIndex::build(tree);
    let refs = assets_cables::cable_refs_ftth(tree);
    let dup_index = dup::build_duplicate_spatial_index(tree, &|pm| {
        assets_cables::ftth_asset_type(tree, pm)
    });
    let mut dup_count: HashMap<String, usize> = HashMap::new();
    for k in dup_index.values() {
        *dup_count.entry(k.clone()).or_default() += 1;
    }

    let slack_index = bridge::settled_slack_anchor_index(tree, &refs);
    let mut dup_members: HashMap<String, Vec<crate::kml::model::NodeId>> = HashMap::new();
    for (&pm, k) in &dup_index {
        dup_members.entry(k.clone()).or_default().push(pm);
    }

    let mut blocking_count: usize = 0;
    let mut metadata_count: usize = 0;
    let mut hierarchy_count: usize = 0;
    let mut cable_count: usize = 0;
    let mut style_or_data_count: usize = 0;
    let mut issue_samples: Vec<String> = Vec::new();

    for &pm in &pm_list {
        let v = item_rules::validate_item_ftth(
            tree,
            pm,
            &styles,
            &dup_index,
            &dup_members,
            &dup_count,
            &refs,
            &slack_index,
        );
        let cv = item_rules::validate_converted_item_ftth(tree, pm, &refs);

        let mut seen_issues = HashSet::new();
        let mut issues = Vec::new();
        for iss in v.blocking.into_iter().chain(cv.blocking.into_iter()) {
            if seen_issues.insert(iss.clone()) {
                issues.push(iss);
            }
        }

        blocking_count += issues.len();
        if cv.needs_metadata_update {
            metadata_count += 1;
        }

        for issue in &issues {
            if RE_HIERARCHY.is_match(issue) {
                hierarchy_count += 1;
            } else if RE_CABLE.is_match(issue) {
                cable_count += 1;
            } else {
                style_or_data_count += 1;
            }
            if issue_samples.len() < 12 {
                let pm_name = dom::txt(tree, pm, "name");
                let pm_folder = dom::folders_path(tree, pm).last().cloned().unwrap_or_default();
                let sample = remarks::ftth_sample_remark(
                    pm_name,
                    &pm_folder,
                    v.core,
                    &v.asset_class,
                    &v.level,
                    issue,
                    file_name,
                );
                issue_samples.push(sample);
            }
        }
    }

    let mand = mandatory::mandatory_asset_audit(
        tree,
        &|pm| assets_cables::ftth_asset_type(tree, pm),
        &|pm| {
            let l1 = assets_cables::existing_converted_level(tree, pm);
            if !l1.is_empty() {
                return l1;
            }
            let l2 = assets_cables::metadata_level(tree, pm);
            if !l2.is_empty() {
                return l2;
            }
            assets_cables::folder_item_asset_class(tree, pm)
        },
    );
    for issue in &mand {
        if issue_samples.len() < 12 {
            let text = format!("Mandatory {}: {}", issue.level, issue.remark);
            let formatted = remarks::ftth_unified_remark(&text, "", 0, &issue.level, "", "");
            if formatted.is_empty() {
                issue_samples.push(text);
            } else {
                issue_samples.push(formatted);
            }
        }
        if !RE_SLACK_HANGER.is_match(&issue.remark) {
            blocking_count += 1;
        }
    }

    let mut status = if po.is_empty() || project_name.is_empty() {
        "ERROR".to_string()
    } else if blocking_count > 0 {
        "REVIEW".to_string()
    } else if metadata_count > 0 {
        "NEAD METADATA UPDATE".to_string()
    } else {
        "READY".to_string()
    };

    let mut seen_samples = HashSet::new();
    issue_samples.retain(|s| seen_samples.insert(s.clone()));

    let empty_dup: HashMap<String, usize> = HashMap::new();
    let mut missing: usize = 0;
    for &pm in &pm_list {
        if !assets_cables::is_cable(tree, pm) || assets_cables::is_drop_wire(tree, pm) {
            continue;
        }
        let pm_name = dom::txt(tree, pm, "name");
        if RE_NAME_CORE_C.is_match(pm_name) {
            continue;
        }
        missing += 1;
        if issue_samples.len() < 5 {
            let empty_members = HashMap::new();
            let v = item_rules::validate_item_ftth(
                tree,
                pm,
                &styles,
                &dup_index,
                &empty_members,
                &empty_dup,
                &refs,
                &slack_index,
            );
            let item_name = if pm_name.is_empty() { "(tanpa nama)" } else { pm_name };
            issue_samples.push(remarks::ftth_unified_remark(
                "Type core belum tercantum pada nama cable.",
                item_name,
                v.core,
                "",
                "",
                "",
            ));
        }
    }
    if missing > 0 {
        blocking_count += missing;
        if status != "ERROR" {
            status = "REVIEW".to_string();
        }
    }

    EngineSummary {
        status,
        po,
        project_name,
        total: pm_list.len(),
        blocking_count,
        metadata_count,
        hierarchy_count,
        cable_count,
        style_or_data_count,
        issue_samples,
    }
}

pub fn extract_issues_tree(tree: &Tree) -> Vec<EngineIssue> {
    let _doc_cache_guard = assets_cables::begin_doc_cache(tree);
    let doc = dom::document_root(tree);
    let pm_list = dom::placemarks(tree, doc);
    let styles = dom::StyleIndex::build(tree);
    let refs = assets_cables::cable_refs_ftth(tree);
    let dup_index = dup::build_duplicate_spatial_index(tree, &|pm| {
        assets_cables::ftth_asset_type(tree, pm)
    });
    let mut dup_count: HashMap<String, usize> = HashMap::new();
    for k in dup_index.values() {
        *dup_count.entry(k.clone()).or_default() += 1;
    }
    let slack_index = bridge::settled_slack_anchor_index(tree, &refs);
    let mut dup_members: HashMap<String, Vec<crate::kml::model::NodeId>> = HashMap::new();
    for (&pm, k) in &dup_index {
        dup_members.entry(k.clone()).or_default().push(pm);
    }

    let mut out = Vec::new();
    for &pm in &pm_list {
        let v = item_rules::validate_item_ftth(
            tree,
            pm,
            &styles,
            &dup_index,
            &dup_members,
            &dup_count,
            &refs,
            &slack_index,
        );
        let cv = item_rules::validate_converted_item_ftth(tree, pm, &refs);

        let mut seen_issues = HashSet::new();
        let mut issues = Vec::new();
        for iss in v.blocking.into_iter().chain(cv.blocking.into_iter()) {
            if seen_issues.insert(iss.clone()) {
                issues.push(iss);
            }
        }

        let pm_name = dom::txt(tree, pm, "name");
        let item_name = if pm_name.is_empty() {
            "(tanpa nama)".to_string()
        } else {
            pm_name.to_string()
        };
        let item_path = dom::folders_path(tree, pm).join(" / ");

        for issue in issues {
            out.push(EngineIssue {
                name: item_name.clone(),
                path: item_path.clone(),
                issue,
            });
        }
    }
    out
}

pub fn extract_kml_string_from_bytes(bytes: &[u8]) -> Result<String, String> {
    if let Ok(mut archive) = ZipArchive::new(Cursor::new(bytes)) {
        let mut kml_index: Option<usize> = None;
        for i in 0..archive.len() {
            let entry = archive.by_index(i).map_err(|e| format!("zip entry: {e}"))?;
            let name = entry.name();
            if name.eq_ignore_ascii_case("doc.kml") {
                kml_index = Some(i);
                break;
            }
            if kml_index.is_none() && name.to_ascii_lowercase().ends_with(".kml") {
                kml_index = Some(i);
            }
        }
        let idx = kml_index.ok_or_else(|| "no .kml entry in KMZ".to_string())?;
        let mut entry = archive.by_index(idx).map_err(|e| format!("zip entry: {e}"))?;
        let mut kml_str = String::new();
        entry
            .read_to_string(&mut kml_str)
            .map_err(|e| format!("kml utf8 read: {e}"))?;
        return Ok(kml_str);
    }
    let text = std::str::from_utf8(bytes).map_err(|e| format!("not a valid KMZ zip or UTF-8 KML: {e}"))?;
    if text.contains("<kml") || text.contains("<Document") || text.contains("<Folder") {
        Ok(text.to_string())
    } else {
        Err("file is neither a KMZ archive nor a KML document".to_string())
    }
}

pub fn extract_issues_kmz_file(path: &str) -> Result<Vec<EngineIssue>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("read {path}: {e}"))?;
    let kml_str = extract_kml_string_from_bytes(&bytes)?;
    let parsed = parser::parse(&kml_str)?;
    Ok(extract_issues_tree(&parsed.tree))
}

pub fn validate_kmz_bytes(kmz_bytes: &[u8], file_name: &str) -> Result<EngineSummary, String> {
    let kml_str = extract_kml_string_from_bytes(kmz_bytes)?;
    let parsed = parser::parse(&kml_str)?;
    Ok(validate_tree(&parsed.tree, file_name))
}

pub fn validate_kmz_file(path: &str) -> Result<EngineSummary, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("read {path}: {e}"))?;
    let fname = std::path::Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(path);
    validate_kmz_bytes(&bytes, fname)
}
