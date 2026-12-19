use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::Serialize;
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::config::{normalize_stages, stage_dir_label};
use crate::i18n;
use crate::metadata_table::MetadataPreview;
use crate::orchestrator;
use crate::pipeline::summary::ProjectSummary;
use crate::task8_audit::Task8AuditReport;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeRow {
    pub path: String,
    pub rel_path: String,
    pub name: String,
    pub is_dir: bool,
    pub depth: usize,
    pub expanded: bool,
    pub size_text: String,
    pub child_count: usize,
    pub ext_upper: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueRow {
    pub path: String,
    pub name: String,
    pub rel_name: String,
    pub kind: String,
    pub size_text: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IdleRow {
    pub path: String,
    pub rel_path: String,
    pub name: String,
    pub kind: String,
    pub size_text: String,
    pub is_dir: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StepRow {
    pub id: u8,
    pub label: String,
    pub detail: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumeBannerInfo {
    pub available: bool,
    pub is_stray: bool,
    pub done_units: usize,
    pub total_units: usize,
    pub pending_units: usize,
    pub want_resume: bool,
    pub stages_label: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiStateSnapshot {
    pub theme: String,
    pub language: String,
    pub tr: BTreeMap<&'static str, &'static str>,
    pub workspace_dir: String,
    pub input_dir: String,
    pub output_dir: String,
    pub input_summary: String,
    pub output_summary: String,
    pub input_filter: String,
    pub output_filter: String,
    pub input_rows: Vec<TreeRow>,
    pub output_rows: Vec<TreeRow>,
    pub input_folders: Vec<String>,
    pub output_folders: Vec<String>,
    pub input_total_kmz: usize,
    pub output_top_count: usize,
    pub output_kmz_count: usize,
    pub single_output_kmz_name: String,
    pub queue_rows: Vec<QueueRow>,
    pub idle_rows: Vec<IdleRow>,
    pub idle_queue_subtitle: String,
    pub stages: [bool; 4],
    pub stage_summary: String,
    pub current_stage: u8,
    pub stage_blocked_count: u64,
    pub stage_blocked_stage: u8,
    pub keep_structure: bool,
    pub pre_fix_name: bool,
    pub pre_merge: bool,
    pub open_on_finish: bool,
    pub zip_multi: bool,
    pub busy: bool,
    pub stopping: bool,
    pub phase: String,
    pub phase_title: String,
    pub progress_done: usize,
    pub progress_total: usize,
    pub progress_markers: usize,
    pub current_project: String,
    pub live_step_text: String,
    pub live_meta_text: String,
    pub elapsed_secs: u64,
    pub active_view: String,
    pub app_mode: String,
    pub validate_source: String,
    pub auto_fix_all: bool,
    pub std_view: String,
    pub val_view: String,
    pub val_current_stage: u8,
    pub val_steps: Vec<StepRow>,
    pub val_idle_rows: Vec<IdleRow>,
    pub val_idle_subtitle: String,
    pub steps: Vec<StepRow>,
    pub results: Vec<ProjectSummary>,
    pub total_projects: usize,
    pub total_markers: usize,
    pub total_review: usize,
    pub log_count: usize,
    pub resume_banner: ResumeBannerInfo,
    pub audit_report: Option<Task8AuditReport>,
    pub audit_running: bool,
    pub fix_all_running: bool,
    pub metadata_file_name: String,
    pub metadata_count: usize,
    pub metadata_preview: Option<MetadataPreview>,
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

fn is_kmz_or_kml(p: &Path) -> bool {
    p.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("kmz") || e.eq_ignore_ascii_case("kml"))
}

fn is_kmz(p: &Path) -> bool {
    p.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("kmz"))
}

fn count_dir_matching_files(dir: &Path, kmz_only: bool, skip_staging: bool) -> usize {
    WalkDir::new(dir)
        .into_iter()
        .filter_entry(|e| !skip_staging || e.file_name().to_str() != Some("_staging"))
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file() && (!kmz_only || is_kmz_or_kml(e.path())))
        .count()
}

pub struct ScannedTree {
    pub rows: Vec<TreeRow>,
    pub folder_rels: Vec<String>,
    pub n_folders: usize,
    pub n_files: usize,
    pub total_matching_files: usize,
}

struct DirScanOut {
    rows: Vec<TreeRow>,
    folder_rels: Vec<String>,
    n_folders: usize,
    n_files: usize,
    has_match: bool,
    top_count: usize,
}

#[allow(clippy::too_many_arguments)]
fn scan_dir_single_pass(
    base: &Path,
    dir: &Path,
    depth: usize,
    expanded: &BTreeSet<String>,
    needle: &str,
    skip_staging: bool,
    kmz_only: bool,
    collect_rows: bool,
) -> DirScanOut {
    let mut out = DirScanOut {
        rows: Vec::new(),
        folder_rels: Vec::new(),
        n_folders: 0,
        n_files: 0,
        has_match: false,
        top_count: 0,
    };
    let Ok(rd) = fs::read_dir(dir) else {
        return out;
    };
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    for entry in rd.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().into_owned();
        if skip_staging && name == "_staging" {
            continue;
        }
        if depth == 0 {
            out.top_count += 1;
        }
        let p = entry.path();
        if p.is_dir() {
            dirs.push((name, p));
        } else if p.is_file() && (!kmz_only || is_kmz_or_kml(&p)) {
            files.push((name, p));
        }
    }
    dirs.sort_by(|a, b| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()));
    files.sort_by(|a, b| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()));

    for (name, p) in dirs {
        out.n_folders += 1;
        let rel = p
            .strip_prefix(base)
            .unwrap_or(&p)
            .to_string_lossy()
            .replace('\\', "/");
        out.folder_rels.push(rel.clone());

        let name_matches = needle.is_empty() || name.to_ascii_lowercase().contains(needle);
        let is_exp = !needle.is_empty() || expanded.contains(&rel);
        let sub = scan_dir_single_pass(
            base,
            &p,
            depth + 1,
            expanded,
            needle,
            skip_staging,
            kmz_only,
            collect_rows && is_exp,
        );
        let matches = name_matches || sub.has_match;
        if matches {
            out.has_match = true;
            if collect_rows {
                let child_count = sub.n_files;
                out.rows.push(TreeRow {
                    path: p.to_string_lossy().into_owned(),
                    rel_path: rel,
                    name,
                    is_dir: true,
                    depth,
                    expanded: is_exp,
                    size_text: format!("{child_count}"),
                    child_count,
                    ext_upper: "DIR".to_string(),
                });
                if is_exp {
                    out.rows.extend(sub.rows);
                }
            }
        }
        out.folder_rels.extend(sub.folder_rels);
        out.n_folders += sub.n_folders;
        out.n_files += sub.n_files;
    }

    for (name, p) in files {
        out.n_files += 1;
        let file_matches = needle.is_empty() || name.to_ascii_lowercase().contains(needle);
        if !file_matches {
            continue;
        }
        out.has_match = true;
        if collect_rows {
            let rel = p
                .strip_prefix(base)
                .unwrap_or(&p)
                .to_string_lossy()
                .replace('\\', "/");
            let sz = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
            let ext_upper = p
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("FILE")
                .to_ascii_uppercase();
            out.rows.push(TreeRow {
                path: p.to_string_lossy().into_owned(),
                rel_path: rel,
                name,
                is_dir: false,
                depth,
                expanded: false,
                size_text: format_bytes(sz),
                child_count: 0,
                ext_upper,
            });
        }
    }
    out
}

pub fn scan_tree(
    root: &Path,
    expanded: &BTreeSet<String>,
    filter: &str,
    skip_staging: bool,
    kmz_only: bool,
) -> ScannedTree {
    let needle = filter.trim().to_ascii_lowercase();
    if !root.is_dir() {
        return ScannedTree {
            rows: Vec::new(),
            folder_rels: Vec::new(),
            n_folders: 0,
            n_files: 0,
            total_matching_files: 0,
        };
    }
    let out = scan_dir_single_pass(root, root, 0, expanded, &needle, skip_staging, kmz_only, true);
    let total_matching_files = if kmz_only { out.n_files } else { out.top_count };
    ScannedTree {
        rows: out.rows,
        folder_rels: out.folder_rels,
        n_folders: out.n_folders,
        n_files: out.n_files,
        total_matching_files,
    }
}

pub fn idle_rows_from_scan(scan: &ScannedTree, lang: &str) -> Vec<IdleRow> {
    let folder_kind = i18n::tr(lang, "queue_type_folder");
    let kmz_tmpl = i18n::tr(lang, "kmz_label");
    scan.rows
        .iter()
        .filter(|r| r.depth == 0)
        .map(|r| {
            let (kind, size_text) = if r.is_dir {
                (
                    folder_kind.to_string(),
                    kmz_tmpl.replace("{n}", &r.child_count.to_string()),
                )
            } else {
                (r.ext_upper.clone(), r.size_text.clone())
            };
            IdleRow {
                path: r.path.clone(),
                rel_path: r.rel_path.clone(),
                name: r.name.clone(),
                kind,
                size_text,
                is_dir: r.is_dir,
            }
        })
        .collect()
}

pub fn build_idle_rows(input_dir: &Path, lang: &str) -> Vec<IdleRow> {
    let Ok(rd) = fs::read_dir(input_dir) else {
        return Vec::new();
    };
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    for entry in rd.filter_map(Result::ok) {
        let p = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if p.is_dir() {
            dirs.push((name, p));
        } else if p.is_file() && is_kmz_or_kml(&p) {
            files.push((name, p));
        }
    }
    dirs.sort_by(|a, b| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()));
    files.sort_by(|a, b| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()));

    let mut rows = Vec::with_capacity(dirs.len() + files.len());
    for (name, p) in dirs {
        let kmz_cnt = count_dir_matching_files(&p, true, false);
        rows.push(IdleRow {
            path: p.to_string_lossy().into_owned(),
            rel_path: name.clone(),
            name,
            kind: i18n::tr(lang, "queue_type_folder").to_string(),
            size_text: i18n::tr(lang, "kmz_label").replace("{n}", &kmz_cnt.to_string()),
            is_dir: true,
        });
    }
    for (name, p) in files {
        let sz = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
        let ext_upper = p
            .extension()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("KMZ")
            .to_ascii_uppercase();
        rows.push(IdleRow {
            path: p.to_string_lossy().into_owned(),
            rel_path: name.clone(),
            name,
            kind: ext_upper,
            size_text: format_bytes(sz),
            is_dir: false,
        });
    }
    rows
}

pub fn format_idle_queue_subtitle(
    lang: &str,
    stages: &[bool; 4],
    pre_fix_name: bool,
    pre_merge: bool,
    keep_structure: bool,
) -> String {
    let sel: Vec<u8> = stages
        .iter()
        .enumerate()
        .filter_map(|(idx, &on)| if on { Some((idx + 1) as u8) } else { None })
        .collect();
    let want = normalize_stages(Some(&sel));
    let stages_str = want
        .iter()
        .map(|s| match s {
            1 => i18n::tr(lang, "stage_1_short"),
            2 => i18n::tr(lang, "stage_2_short"),
            3 => i18n::tr(lang, "stage_3_short"),
            _ => i18n::tr(lang, "stage_4_short"),
        })
        .collect::<Vec<_>>()
        .join(" → ");
    let mut opts = Vec::new();
    if pre_fix_name {
        opts.push(i18n::tr(lang, "opt_fix_names_short"));
    }
    if pre_merge {
        opts.push(i18n::tr(lang, "opt_merge_short"));
    }
    opts.push(if keep_structure {
        i18n::tr(lang, "layout_tree_short")
    } else {
        i18n::tr(lang, "layout_flat_short")
    });
    format!("{stages_str}  ·  {}", opts.join(" · "))
}

pub fn format_val_idle_subtitle(
    lang: &str,
    auto_fix_all: bool,
    validate_source: &str,
    keep_structure: bool,
) -> String {
    let mut stages = vec![
        i18n::tr(lang, "val_stage_1_short"),
        i18n::tr(lang, "val_stage_2_short"),
    ];
    if auto_fix_all {
        stages.push(i18n::tr(lang, "val_stage_3_short"));
    }
    stages.push(i18n::tr(lang, "val_stage_4_short"));
    let stages_str = stages.join(" → ");
    let src_label = if validate_source == "output" {
        i18n::tr(lang, "val_source_output")
    } else {
        i18n::tr(lang, "val_source_input")
    };
    let layout_label = if keep_structure {
        i18n::tr(lang, "layout_tree_short")
    } else {
        i18n::tr(lang, "layout_flat_short")
    };
    format!("{stages_str}  ·  {src_label} · {layout_label}")
}

pub fn load_existing_summaries(out_dir: &Path) -> Vec<ProjectSummary> {
    let summary_path = out_dir.join("summary.json");
    let Ok(raw) = fs::read_to_string(&summary_path) else {
        return Vec::new();
    };
    if let Ok(parsed) = serde_json::from_str::<Vec<ProjectSummary>>(&raw) {
        return parsed;
    }
    let Ok(vals) = serde_json::from_str::<Vec<serde_json::Value>>(&raw) else {
        return Vec::new();
    };
    vals.into_iter()
        .filter_map(|v| {
            let obj = v.as_object()?;
            let get_u = |k: &str| obj.get(k).and_then(|x| x.as_u64()).unwrap_or(0) as usize;
            Some(ProjectSummary {
                project: obj
                    .get("project")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
                markers: get_u("markers"),
                matched: get_u("matched"),
                icons_changed: get_u("icons_changed"),
                styles_changed: get_u("styles_changed"),
                names_changed: get_u("names_changed"),
                folders_changed: get_u("folders_changed"),
                review: get_u("review"),
                unmatched: get_u("unmatched"),
                added: get_u("added"),
            })
        })
        .collect()
}

pub fn collect_output_kmz_files(out_dir: &Path) -> Vec<PathBuf> {
    if !out_dir.is_dir() {
        return Vec::new();
    }
    let mut files: Vec<PathBuf> = WalkDir::new(out_dir)
        .into_iter()
        .filter_entry(|e| e.file_name().to_str() != Some("_staging"))
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file() && is_kmz(e.path()))
        .map(|e| e.into_path())
        .collect();
    files.sort();
    files
}

pub fn export_single_or_zip_output(out_dir: &Path, dest: &Path) -> Result<usize, String> {
    let kmz_files = collect_output_kmz_files(out_dir);
    if kmz_files.is_empty() {
        return Err("no output KMZ files to export".to_string());
    }
    if kmz_files.len() == 1 {
        let src = &kmz_files[0];
        let same = fs::canonicalize(src).ok().zip(fs::canonicalize(dest).ok()).is_some_and(|(a, b)| a == b);
        if !same {
            if let Some(parent) = dest.parent()
                && !parent.as_os_str().is_empty()
            {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            fs::copy(src, dest)
                .map_err(|e| format!("copy {} -> {}: {e}", src.display(), dest.display()))?;
        }
        return Ok(1);
    }
    zip_output_dir(out_dir, dest)
}

pub fn collect_all_folder_rels(root: &Path, skip_staging: bool) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    if !root.is_dir() {
        return set;
    }
    for e in WalkDir::new(root)
        .into_iter()
        .filter_entry(|ent| !skip_staging || ent.file_name().to_str() != Some("_staging"))
        .filter_map(Result::ok)
    {
        if e.file_type().is_dir() && e.path() != root {
            let rel = e
                .path()
                .strip_prefix(root)
                .unwrap_or(e.path())
                .to_string_lossy()
                .replace('\\', "/");
            set.insert(rel);
        }
    }
    set
}

pub fn format_stage_summary(lang: &str, stages: &[bool; 4]) -> String {
    let selected: Vec<u8> = stages
        .iter()
        .enumerate()
        .filter_map(|(idx, &on)| if on { Some((idx + 1) as u8) } else { None })
        .collect();
    let want = normalize_stages(Some(&selected));
    if want == [1, 2, 3, 4] {
        return i18n::tr(lang, "summary_all").to_string();
    }
    let stage_word = if lang == i18n::LANG_ID {
        "Tahap"
    } else {
        "Stage"
    };
    let chain = want
        .iter()
        .map(|s| format!("{stage_word} {s}"))
        .collect::<Vec<_>>()
        .join(" -> ");
    let final_s = *want.last().unwrap_or(&4);
    i18n::tr(lang, "summary_some")
        .replace("{stages}", &chain)
        .replace("{final}", stage_dir_label(final_s))
}

pub fn write_csv_results(dest: &Path, results: &[ProjectSummary]) -> Result<(), String> {
    let mut f = File::create(dest).map_err(|e| format!("create {}: {e}", dest.display()))?;
    writeln!(
        f,
        "project,markers,matched,icons_changed,styles_changed,names_changed,folders_changed,review,unmatched,added"
    )
    .map_err(|e| e.to_string())?;
    for r in results {
        let escaped = format!("\"{}\"", r.project.replace('"', "\"\""));
        writeln!(
            f,
            "{},{},{},{},{},{},{},{},{},{}",
            escaped,
            r.markers,
            r.matched,
            r.icons_changed,
            r.styles_changed,
            r.names_changed,
            r.folders_changed,
            r.review,
            r.unmatched,
            r.added
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn zip_output_dir(out_dir: &Path, dest_zip: &Path) -> Result<usize, String> {
    let entries = orchestrator::inspect_output_entries(out_dir);
    let mut files = Vec::new();
    for p in entries {
        if p.is_file() {
            files.push(p);
        } else if p.is_dir() {
            for e in WalkDir::new(&p).into_iter().filter_map(Result::ok) {
                if e.file_type().is_file() {
                    files.push(e.into_path());
                }
            }
        }
    }
    if files.is_empty() {
        return Err("no output files to zip".to_string());
    }
    if let Some(parent) = dest_zip.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = dest_zip.with_extension("zip.tmp");
    {
        let out_f = File::create(&tmp).map_err(|e| format!("create {}: {e}", dest_zip.display()))?;
        let mut zw = ZipWriter::new(out_f);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for p in &files {
            let rel = p
                .strip_prefix(out_dir)
                .unwrap_or(p)
                .to_string_lossy()
                .replace('\\', "/");
            zw.start_file(&rel, opts).map_err(|e| e.to_string())?;
            let bytes = fs::read(p).map_err(|e| format!("read {}: {e}", p.display()))?;
            zw.write_all(&bytes).map_err(|e| e.to_string())?;
        }
        zw.finish().map_err(|e| e.to_string())?;
    }
    fs::rename(&tmp, dest_zip).map_err(|e| format!("rename {}: {e}", dest_zip.display()))?;
    Ok(files.len())
}
