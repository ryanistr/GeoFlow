use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};

use regex::Regex;
use serde::Serialize;
use serde_json::ser::{PrettyFormatter, Serializer};
use walkdir::WalkDir;
use zip::ZipArchive;

use crate::chunked;
use crate::config::{
    self, CHUNK_PROJECTS, CHUNK_THRESHOLD_MB, MERGED_BASENAME, PROJECT_CODE_RE, normalize_stages,
    stage_dir_label, stage_suffix,
};
use crate::merge;
use crate::organize;
use crate::pipeline;
use crate::pipeline::summary::ProjectSummary;
use crate::resume;
use crate::span_index::{SpanIndex, document_region, inner_range, unescape_xml};

static RE_MULTI_WS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("ws regex"));

#[derive(Debug, Clone)]
pub struct PipelineOptions {
    pub input_path: PathBuf,
    pub output_root: PathBuf,
    pub want: Vec<u8>,
    pub inputs: Option<Vec<PathBuf>>,
    pub keep_structure: bool,
    pub resume_previous: bool,
    pub pre_merge: bool,
    pub pre_fix_name: bool,
    pub verbose: bool,
    pub workers: Option<usize>,
}

impl PipelineOptions {
    pub fn new(input_path: PathBuf, output_root: PathBuf) -> Self {
        Self {
            input_path,
            output_root,
            want: vec![1, 2, 3, 4],
            inputs: None,
            keep_structure: false,
            resume_previous: false,
            pre_merge: true,
            pre_fix_name: true,
            verbose: true,
            workers: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PipelineRunResult {
    pub output_root: PathBuf,
    pub projects: Vec<String>,
    pub summaries: Vec<ProjectSummary>,
}

fn is_kmz_or_kml(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("kmz") || e.eq_ignore_ascii_case("kml"))
}

fn is_kmz(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("kmz"))
}

fn strip_zw_clean(name: &str) -> String {
    let mut s = String::with_capacity(name.len());
    for ch in name.chars() {
        if !matches!(
            ch,
            '\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{2060}' | '\u{feff}'
        ) {
            s.push(ch);
        }
    }
    RE_MULTI_WS.replace_all(&s, " ").trim().to_string()
}

pub fn canonical_project_code(name: &str) -> Option<String> {
    if name.trim().is_empty() {
        return None;
    }
    if let Some(hit) = organize::fix_name_for(name) {
        return Some(hit.to_string());
    }
    let clean = strip_zw_clean(name);
    if clean.is_empty() {
        None
    } else {
        Some(clean)
    }
}

/// Resolve input `*.kmz`/`*.kml` files under `input_path`, skipping excluded directories.
pub fn resolve_inputs(input_path: &Path, exclude_dirs: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    if !input_path.exists() {
        return Err(format!("input not found: {}", input_path.display()));
    }
    let abs_input = fs::canonicalize(input_path).unwrap_or_else(|_| input_path.to_path_buf());
    if abs_input.is_file() {
        return Ok(if is_kmz_or_kml(&abs_input) {
            vec![abs_input]
        } else {
            Vec::new()
        });
    }

    let excluded: Vec<PathBuf> = exclude_dirs
        .iter()
        .map(|p| fs::canonicalize(p).unwrap_or_else(|_| p.clone()))
        .collect();

    let mut hits = Vec::new();
    let walker = WalkDir::new(&abs_input).into_iter().filter_entry(|entry| {
        if entry.file_type().is_dir() {
            let p = if entry.path_is_symlink() {
                fs::canonicalize(entry.path()).unwrap_or_else(|_| entry.path().to_path_buf())
            } else {
                entry.path().to_path_buf()
            };
            return !excluded.iter().any(|ex| p == *ex || p.starts_with(ex));
        }
        true
    });

    for entry in walker.filter_map(Result::ok) {
        if entry.file_type().is_file() && is_kmz_or_kml(entry.path()) {
            hits.push(entry.into_path());
        }
    }
    hits.sort();
    Ok(hits)
}

/// Resolve `input_path` to a single merged `.kmz` (CLI compatibility).
pub fn find_merged(input_path: &Path) -> Result<PathBuf, String> {
    if !input_path.exists() {
        return Err(format!("input not found: {}", input_path.display()));
    }
    if input_path.is_file() {
        return Ok(input_path.to_path_buf());
    }
    let mut hits: Vec<PathBuf> = fs::read_dir(input_path)
        .map_err(|e| format!("read {}: {e}", input_path.display()))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file() && is_kmz(p))
        .collect();
    if hits.is_empty() {
        hits = WalkDir::new(input_path)
            .into_iter()
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_file() && is_kmz(e.path()))
            .map(|e| e.into_path())
            .collect();
    }
    hits.sort();
    match hits.len() {
        0 => Err(format!("no *.kmz found in {}", input_path.display())),
        1 => Ok(hits.into_iter().next().unwrap()),
        _ => Err(format!(
            "multiple *.kmz in {} — pass the merged KMZ directly",
            input_path.display()
        )),
    }
}

fn top_level_names_inner(kmz: &Path) -> Option<(bool, Vec<String>)> {
    let f = File::open(kmz).ok()?;
    let mut zf = ZipArchive::new(BufReader::with_capacity(128 * 1024, f)).ok()?;
    let mut doc_entry = zf.by_name("doc.kml").ok()?;
    let mut kml = String::with_capacity(doc_entry.size() as usize);
    doc_entry.read_to_string(&mut kml).ok()?;

    let doc_span = document_region(&kml);
    let has_doc = doc_span.is_some();
    let (rs, re) = doc_span.or_else(|| {
        let open = kml.find("<kml")?;
        let gt = kml[open..].find('>')? + open;
        let close = kml.rfind("</kml>")?;
        Some((gt + 1, close))
    })?;

    let idx = SpanIndex::build(&kml);
    let mut names = Vec::new();
    for ch in idx.children(rs, re) {
        if ch.name(&kml) != "Folder" {
            continue;
        }
        let Some((fs, fe)) = inner_range(&kml, ch.start, ch.end, "Folder") else {
            continue;
        };
        let sub = &kml[fs..fe];
        if let Some(n_open) = sub.find("<name>")
            && let Some(n_close) = sub[n_open + 6..].find("</name>")
        {
            let nm = unescape_xml(sub[n_open + 6..n_open + 6 + n_close].trim());
            if !nm.is_empty() {
                names.push(nm);
            }
        }
    }
    Some((has_doc, names))
}

/// Top-level `<Folder>` `<name>`s of a KMZ document (inside `<Document>` or root `<kml>`).
pub fn top_level_names(kmz: &Path) -> Option<Vec<String>> {
    top_level_names_inner(kmz).map(|(_, names)| names)
}

pub fn count_projects(kmz: &Path) -> Option<usize> {
    chunked::count_projects(kmz)
}

/// True when `kmz` is already a merged multi-project file.
fn is_standardized_kmz(kmz: &Path) -> bool {
    if !is_kmz(kmz) {
        return false;
    }
    let Ok(file) = fs::File::open(kmz) else {
        return false;
    };
    let Ok(mut zip) = ZipArchive::new(file) else { return false };
    for i in 0..zip.len() {
        let Ok(mut entry) = zip.by_index(i) else { continue };
        if !entry.name().to_ascii_lowercase().ends_with(".kml") {
            continue;
        }
        let mut buf = Vec::new();
        if entry.read_to_end(&mut buf).is_err() {
            continue;
        }
        let text = String::from_utf8_lossy(&buf);
        return text.contains("OriginalFolderPath")
            || text.contains("LINE A FDT")
            || text.contains("<name>HP COVER</name>")
            || text.contains("<name>BOUNDARY CLUSTER</name>")
            || text.contains("<name>DISTRIBUTION CABLE</name>");
    }
    false
}

pub fn already_merged(kmz: &Path) -> bool {
    if !is_kmz(kmz) {
        return false;
    }
    let Some((has_doc, names)) = top_level_names_inner(kmz) else {
        return false;
    };
    if !has_doc || names.len() <= 1 {
        return false;
    }
    let hit = names
        .iter()
        .filter(|name| PROJECT_CODE_RE.is_match(name))
        .count();
    hit >= names.len().div_ceil(2)
}

pub fn count_pipeline_projects(files: &[PathBuf]) -> Option<usize> {
    let counts: Vec<Option<usize>> = std::thread::scope(|scope| {
        let handles: Vec<_> = files
            .iter()
            .map(|f| {
                scope.spawn(move || {
                    if already_merged(f) {
                        count_projects(f)
                    } else {
                        Some(1)
                    }
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or(None))
            .collect()
    });
    let mut total = 0usize;
    for c in counts {
        total += c?;
    }
    Some(total)
}

pub fn discover_projects(flat: &Path) -> Vec<String> {
    let mut projects = Vec::new();
    let mut seen = BTreeSet::new();
    let Ok(entries) = fs::read_dir(flat) else {
        return projects;
    };
    let s4 = config::stage_suffix(4);
    let s3 = config::stage_suffix(3);
    let s2 = config::stage_suffix(2);

    for entry in entries.filter_map(Result::ok) {
        let fname = entry.file_name();
        let Some(fname_str) = fname.to_str() else {
            continue;
        };
        let Some(stem) = fname_str.strip_suffix(".kmz") else {
            continue;
        };
        let base = if let Some(b) = stem.strip_suffix(s4) {
            b
        } else if let Some(b) = stem.strip_suffix(s3) {
            b
        } else if let Some(b) = stem.strip_suffix(s2) {
            b
        } else {
            stem
        };
        if seen.insert(base.to_string()) {
            projects.push(base.to_string());
        }
    }
    projects.sort();
    projects
}

fn rel_path_from(src: &Path, base: &Path) -> PathBuf {
    let Ok(rel) = src.strip_prefix(base) else {
        return PathBuf::from(src.file_name().unwrap_or_default());
    };
    if rel.as_os_str().is_empty() {
        PathBuf::from(src.file_name().unwrap_or_default())
    } else {
        rel.to_path_buf()
    }
}

struct PlanEntry {
    flat_dir: String,
    rel: PathBuf,
    src: PathBuf,
}

fn pre_stage_plan(inputs: &[PathBuf], input_path: &Path) -> Vec<PlanEntry> {
    let in_base = fs::canonicalize(input_path).unwrap_or_else(|_| input_path.to_path_buf());
    let mut used = BTreeSet::new();
    let mut plan = Vec::with_capacity(inputs.len());

    for src in inputs {
        let abs = fs::canonicalize(src).unwrap_or_else(|_| src.clone());
        let rel = if in_base.is_dir() {
            rel_path_from(&abs, &in_base)
        } else {
            PathBuf::from(abs.file_name().unwrap_or_default())
        };
        let comps: Vec<String> = rel
            .components()
            .filter_map(|c| match c {
                Component::Normal(s) => s.to_str().map(str::to_string),
                _ => None,
            })
            .collect();
        let leaf = if comps.len() >= 2 {
            comps[comps.len() - 2].as_str()
        } else {
            ""
        };
        let mut flat_dir = if leaf != "." && !leaf.is_empty() {
            leaf.to_string()
        } else {
            rel.file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("project")
                .to_string()
        };
        if used.contains(&flat_dir) {
            let base_name = flat_dir.clone();
            let mut n = 2usize;
            while used.contains(&format!("{base_name}__{n}")) {
                n += 1;
            }
            flat_dir = format!("{base_name}__{n}");
        }
        used.insert(flat_dir.clone());
        plan.push(PlanEntry {
            flat_dir,
            rel,
            src: abs,
        });
    }
    plan
}

fn pre_stage(
    inputs: &[PathBuf],
    input_path: &Path,
    staging: &Path,
    fix_name: bool,
    cancel: Option<&AtomicBool>,
    on_log: &mut dyn FnMut(&str),
) -> Result<(PathBuf, BTreeMap<String, String>, String), String> {
    let pre = staging.join("pre");
    let pre_in = pre.join("input");
    let pre_out = pre.join("merged");
    fs::create_dir_all(&pre_in).map_err(|e| format!("create {}: {e}", pre_in.display()))?;
    fs::create_dir_all(&pre_out).map_err(|e| format!("create {}: {e}", pre_out.display()))?;

    on_log(&format!("pre-stage : workspace = {}", staging.display()));
    on_log(&format!(
        "pre-stage : copying {} input(s) into {}",
        inputs.len(),
        pre_in.display()
    ));

    let plan = pre_stage_plan(inputs, input_path);
    let mut layout_map: Vec<(String, PathBuf)> = Vec::with_capacity(plan.len());

    let copy_results: Vec<Result<(String, String, String), String>> = std::thread::scope(|scope| {
        let handles: Vec<_> = plan
            .iter()
            .map(|entry| {
                let pre_in_ref = &pre_in;
                scope.spawn(move || -> Result<(String, String, String), String> {
                    if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                        return Err("cancelled by user".to_string());
                    }
                    let dst_dir = pre_in_ref.join(&entry.flat_dir);
                    fs::create_dir_all(&dst_dir)
                        .map_err(|e| format!("create {}: {e}", dst_dir.display()))?;
                    let fname = entry
                        .rel
                        .file_name()
                        .unwrap_or_else(|| std::ffi::OsStr::new("input.kmz"));
                    let dst = dst_dir.join(fname);
                    fs::copy(&entry.src, &dst)
                        .map_err(|e| format!("copy {} -> {}: {e}", entry.src.display(), dst.display()))?;
                    Ok((
                        entry.rel.display().to_string(),
                        entry.flat_dir.clone(),
                        fname.to_string_lossy().into_owned(),
                    ))
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_else(|_| Err("copy worker panicked".into())))
            .collect()
    });

    for (entry, res) in plan.iter().zip(copy_results) {
        let (rel_disp, flat_dir, fname_disp) = res?;
        on_log(&format!(
            "pre-stage : staged {rel_disp}  ->  input/{flat_dir}/{fname_disp}",
        ));
        layout_map.push((entry.flat_dir.clone(), entry.rel.clone()));
    }

    if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
        return Err("cancelled by user".to_string());
    }

    if fix_name {
        on_log(&format!(
            "pre-stage : organize --fix-name + merge_and_normalize_folders ({} -> 1 merged)",
            inputs.len()
        ));
    } else {
        on_log(&format!(
            "pre-stage : name fixing disabled — merge_and_normalize_folders ({} -> 1 merged)",
            inputs.len()
        ));
    }
    let merged = pre_out.join(MERGED_BASENAME);
    let (n_folders, n_styles, n_smaps, pre_outcome, post_outcome, merged_kml) =
        merge::merge_and_normalize_prestage(&pre_in, &merged, fix_name)?;
    if fix_name {
        for (old, new) in &pre_outcome.renamed {
            on_log(&format!("  renamed : {old} -> {new}"));
        }
    }
    on_log(&format!(
        "pre-stage : merged -> {} ({n_folders} project(s), {n_styles} styles, {n_smaps} stylemaps)",
        merged.display()
    ));

    if fix_name {
        for (old, new) in &post_outcome.renamed {
            on_log(&format!("  remapped: {old} -> {new}"));
        }
        for sk in &post_outcome.skipped {
            on_log(&format!("  skipped colliding rename: {sk}"));
        }
        on_log(&format!(
            "pre-stage : merged remapped to canonical names -> {}",
            merged.display()
        ));
    }

    let mut code_map = BTreeMap::new();
    for (flat_dir, rel) in layout_map {
        let code = canonical_project_code(&flat_dir).unwrap_or_else(|| flat_dir.clone());
        let folder = rel
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        code_map.entry(code).or_insert_with(|| folder.clone());
        code_map.insert(flat_dir, folder);
    }

    on_log("pre-stage : project destinations (from input tree):");
    for (code, folder) in &code_map {
        let label = if folder.is_empty() { "(root)" } else { folder };
        on_log(&format!("pre-stage :   {code:<28} -> {label}"));
    }

    Ok((merged, code_map, merged_kml))
}

fn pre_stage_each(
    inputs: &[PathBuf],
    input_path: &Path,
    staging: &Path,
    fix_name: bool,
    cancel: Option<&AtomicBool>,
    on_log: &mut dyn FnMut(&str),
) -> Result<(Vec<PathBuf>, BTreeMap<String, String>), String> {
    let pre = staging.join("pre");
    let pre_in = pre.join("input");
    fs::create_dir_all(&pre_in).map_err(|e| format!("create {}: {e}", pre_in.display()))?;
    on_log(&format!("pre-stage : workspace = {}", staging.display()));
    on_log(&format!(
        "pre-stage : merge disabled — {} file(s) processed individually",
        inputs.len()
    ));

    let plan = pre_stage_plan(inputs, input_path);
    let mut layout_map: Vec<(String, PathBuf)> = Vec::with_capacity(plan.len());
    let mut paths = Vec::with_capacity(plan.len());

    for entry in &plan {
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            return Err("cancelled by user".to_string());
        }
        let dst_dir = pre_in.join(&entry.flat_dir);
        fs::create_dir_all(&dst_dir)
            .map_err(|e| format!("create {}: {e}", dst_dir.display()))?;
        let fname = entry
            .rel
            .file_name()
            .unwrap_or_else(|| std::ffi::OsStr::new("input.kmz"));
        let dst = dst_dir.join(fname);
        fs::copy(&entry.src, &dst).map_err(|e| format!("copy {}: {e}", entry.src.display()))?;
        if is_kmz(&dst) {
            paths.push(dst);
        }
        layout_map.push((entry.flat_dir.clone(), entry.rel.clone()));
    }

    if fix_name {
        on_log(&format!(
            "pre-stage : organize --fix-name ({} single-project input(s))",
            inputs.len()
        ));
        let _ = organize::fix_tree_dir(&pre_in)?;
    } else {
        on_log("pre-stage : name fixing disabled — using staged copies as-is");
    }

    paths.sort();
    if paths.is_empty() {
        return Err(format!(
            "pre-stage produced no input: {}",
            pre_in.display()
        ));
    }

    let mut code_map = BTreeMap::new();
    for (flat_dir, rel) in layout_map {
        let code = canonical_project_code(&flat_dir).unwrap_or_else(|| flat_dir.clone());
        let folder = rel
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        code_map.entry(code).or_insert_with(|| folder.clone());
        code_map.insert(flat_dir, folder);
    }

    on_log(&format!(
        "pre-stage : {} input(s) ready for direct split",
        paths.len()
    ));
    Ok((paths, code_map))
}

fn project_code_for(kmz: &Path) -> Option<String> {
    let names = top_level_names(kmz)?;
    for name in names {
        if let Some(fixed) = organize::fix_name_for(&name) {
            return Some(fixed.to_string());
        }
    }
    None
}

fn common_input_base(input_path: &Path, inputs: &[PathBuf]) -> PathBuf {
    if inputs.is_empty() {
        return fs::canonicalize(input_path).unwrap_or_else(|_| input_path.to_path_buf());
    }
    let abs: Vec<PathBuf> = inputs
        .iter()
        .map(|p| fs::canonicalize(p).unwrap_or_else(|_| p.clone()))
        .collect();
    let mut common: Vec<Component<'_>> = abs[0].components().collect();
    for p in &abs[1..] {
        let comps: Vec<Component<'_>> = p.components().collect();
        let k = common
            .iter()
            .zip(comps.iter())
            .take_while(|(a, b)| a == b)
            .count();
        common.truncate(k);
    }
    let candidate: PathBuf = common.into_iter().collect();
    if candidate.is_dir() {
        candidate
    } else if let Some(parent) = candidate.parent() {
        parent.to_path_buf()
    } else {
        fs::canonicalize(input_path).unwrap_or_else(|_| input_path.to_path_buf())
    }
}

fn input_dests(inputs: &[PathBuf], base: &Path) -> BTreeMap<String, String> {
    let mut dests = BTreeMap::new();
    let abs_base = fs::canonicalize(base).unwrap_or_else(|_| base.to_path_buf());

    for src in inputs {
        let abs_src = fs::canonicalize(src).unwrap_or_else(|_| src.clone());
        let rel = if abs_base.is_dir() {
            rel_path_from(&abs_src, &abs_base)
        } else {
            PathBuf::from(abs_src.file_name().unwrap_or_default())
        };
        let folder = rel
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();

        if already_merged(src) {
            for name in top_level_names(src).unwrap_or_default() {
                let code = canonical_project_code(&name).unwrap_or(name);
                let val = if folder.is_empty() {
                    code.clone()
                } else {
                    Path::new(&folder).join(&code).to_string_lossy().into_owned()
                };
                dests.entry(code).or_insert(val);
            }
        } else {
            let code = project_code_for(src).unwrap_or_else(|| {
                rel.file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("project")
                    .to_string()
            });
            dests.entry(code).or_insert(folder);
        }
    }
    dests
}

/// List non-`_staging` entries inside `out_root`.
pub fn inspect_output_entries(out_root: &Path) -> Vec<PathBuf> {
    let Ok(rd) = fs::read_dir(out_root) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = rd
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()) != Some("_staging"))
        .collect();
    out.sort();
    out
}

/// Erase all visible output files/folders inside `out_root`, keeping `_staging`.
pub fn clear_visible_output(out_root: &Path) -> Result<(), String> {
    for p in inspect_output_entries(out_root) {
        if p.is_dir() {
            fs::remove_dir_all(&p)
                .map_err(|e| format!("remove dir {}: {e}", p.display()))?;
        } else {
            fs::remove_file(&p)
                .map_err(|e| format!("remove file {}: {e}", p.display()))?;
        }
    }
    Ok(())
}

/// Write `summary.json` matching Python's `json.dump(..., indent=1, ensure_ascii=False)`.
pub fn write_summary_json(path: &Path, summaries: &[ProjectSummary]) -> Result<(), String> {
    let mut buf = Vec::with_capacity(summaries.len() * 180 + 8);
    let fmt = PrettyFormatter::with_indent(b" ");
    let mut ser = Serializer::with_formatter(&mut buf, fmt);
    summaries
        .serialize(&mut ser)
        .map_err(|e| format!("serialize summary.json: {e}"))?;
    fs::write(path, &buf).map_err(|e| format!("write {}: {e}", path.display()))
}

pub fn run_pipeline(
    opts: &PipelineOptions,
    cancel: Option<&AtomicBool>,
    on_log: &mut (dyn FnMut(&str) + Send),
    on_stage: &mut dyn FnMut(u8),
) -> Result<PipelineRunResult, String> {
    let want = normalize_stages(Some(&opts.want));
    let final_stage = *want.last().unwrap_or(&4);

    let out = opts.output_root.clone();
    fs::create_dir_all(&out).map_err(|e| format!("create {}: {e}", out.display()))?;
    let out = fs::canonicalize(&out).unwrap_or(out);
    let staging = resume::staging_dir(&out);

    let resuming = opts.resume_previous;
    if resuming {
        resume::reopen(&out)?;
        on_log(&format!(
            "resume   : reusing existing staging at {}",
            staging.display()
        ));
    } else {
        if staging.exists() {
            fs::remove_dir_all(&staging)
                .map_err(|e| format!("clear staging {}: {e}", staging.display()))?;
        }
        fs::create_dir_all(&staging)
            .map_err(|e| format!("create staging {}: {e}", staging.display()))?;
    }

    let stages_desc: Vec<String> = want.iter().map(|s| format!("Tahap {s}")).collect();
    on_log(&format!(
        "run_pipeline : input_path   = {}",
        opts.input_path.display()
    ));
    on_log(&format!("run_pipeline : output_root  = {}", out.display()));
    on_log(&format!(
        "run_pipeline : keep_tree    = {}",
        opts.keep_structure
    ));
    on_log(&format!("run_pipeline : stages asked = {:?}", want));
    on_log(&format!(
        "stages to run : {} (single chained output)",
        stages_desc.join(" -> ")
    ));
    on_log(&format!(
        "final output  : {} (files written directly into the output root)",
        stage_dir_label(final_stage)
    ));

    let raw_inputs = match &opts.inputs {
        Some(explicit) => explicit.clone(),
        None => {
            on_log(&format!(
                "run_pipeline : no explicit inputs — scanning {}",
                opts.input_path.display()
            ));
            resolve_inputs(&opts.input_path, std::slice::from_ref(&staging))?
        }
    };
    let mut inputs: Vec<PathBuf> = raw_inputs
        .into_iter()
        .filter(|p| p.is_file())
        .map(|p| fs::canonicalize(&p).unwrap_or(p))
        .collect();

    // Idempotency guard: outputs dari Tahap 3/4 sudah punya provenance
    // `OriginalFolderPath`. Mengolahnya lagi akan menggabungkan LINE FDT yang
    // berbeda dan menurunkan SUBFEEDER, sehingga validator bisa salah VALID.
    // File tersebut dilewati apa adanya.
    let suf = stage_suffix(final_stage);
    let mut pass_through = Vec::new();
    inputs.retain(|p| {
        if !is_standardized_kmz(p) {
            return true;
        }
        let stem = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("input")
            .strip_suffix("_LEVELS_STD_FOLDERED_STD_ICONS")
            .or_else(|| p.file_stem().and_then(|s| s.to_str()).and_then(|s| s.strip_suffix("_LEVELS_STD_FOLDERED")))
            .or_else(|| p.file_stem().and_then(|s| s.to_str()).and_then(|s| s.strip_suffix("_LEVELS")))
            .unwrap_or_else(|| p.file_stem().and_then(|s| s.to_str()).unwrap_or("input"));
        let dest = out.join(format!("{stem}{suf}.kmz"));
        match fs::copy(p, &dest) {
            Ok(_) => {
                on_log(&format!(
                    "skip-standardized : {} (sudah hasil Tahap 3/4 — disalin apa adanya ke {})",
                    p.display(),
                    dest.display()
                ));
                pass_through.push(dest);
            }
            Err(e) => on_log(&format!(
                "skip-standardized : gagal menyalin {}: {e}",
                p.display()
            )),
        }
        false
    });
    if inputs.is_empty() && !pass_through.is_empty() {
        let _ = fs::remove_dir_all(&staging);
        on_log(&format!(
            "done: {} file sudah terstandarisasi, tidak diproses ulang.",
            pass_through.len()
        ));
        let summaries: Vec<ProjectSummary> = pass_through
            .iter()
            .map(|p| ProjectSummary {
                project: p
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("input")
                    .to_string(),
                ..Default::default()
            })
            .collect();
        if let Err(e) = write_summary_json(&out.join("summary.json"), &summaries) {
            on_log(&format!("summary : gagal ditulis: {e}"));
        }
        return Ok(PipelineRunResult {
            output_root: out,
            projects: summaries.iter().map(|s| s.project.clone()).collect(),
            summaries,
        });
    }

    if inputs.is_empty() {
        let _ = fs::remove_dir_all(&staging);
        return Err(format!("no *.kmz found in {}", opts.input_path.display()));
    }

    on_log(&format!("inputs    : {}", inputs.len()));
    for f in &inputs {
        on_log(&format!("  scanning : {}", f.display()));
    }
    on_log("classifying each input (already-merged vs single-project)...");

    let flags: Vec<bool> = std::thread::scope(|scope| {
        let handles: Vec<_> = inputs
            .iter()
            .map(|f| scope.spawn(move || already_merged(f)))
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or(false))
            .collect()
    });
    let mut direct = Vec::new();
    let mut need_pre = Vec::new();
    for (f, is_merged) in inputs.iter().zip(flags) {
        if is_merged {
            direct.push(f.clone());
        } else {
            need_pre.push(f.clone());
        }
    }
    for f in &direct {
        on_log(&format!("  merged    : {}", f.display()));
    }
    for f in &need_pre {
        on_log(&format!(
            "  single    : {}  (goes through pre-stage merge)",
            f.display()
        ));
    }
    if !direct.is_empty() {
        on_log(&format!(
            "merged inputs      : {} (already merged — split directly)",
            direct.len()
        ));
    }
    if !need_pre.is_empty() {
        on_log(&format!(
            "pre-stage inputs   : {} (organize --fix-name + merge)",
            need_pre.len()
        ));
    }

    if !resuming {
        resume::begin(
            &out,
            &inputs,
            &want,
            opts.keep_structure,
            opts.pre_merge,
            opts.pre_fix_name,
        )?;
    } else {
        on_log("resume   : previously completed work will be skipped");
    }

    let res = (|| -> Result<BTreeMap<String, String>, String> {
        let mut merged_inputs = Vec::new();
        let mut pre_code_map = BTreeMap::new();
        let mut pre_merged_kml: Option<(PathBuf, String)> = None;

        if !need_pre.is_empty() {
            if !opts.pre_merge {
                let (split_paths, cmap) = pre_stage_each(
                    &need_pre,
                    &opts.input_path,
                    &staging,
                    opts.pre_fix_name,
                    cancel,
                    on_log,
                )?;
                let detail = format!("{} input(s) staged without merge", split_paths.len());
                resume::record(&out, "pre", "split", "done", None, Some(&detail));
                resume::store_code_map(&out, &cmap);
                merged_inputs.extend(split_paths);
                pre_code_map = cmap;
                on_log(&format!(
                    "engine inputs : {} (pre-merge disabled)",
                    merged_inputs.len()
                ));
            } else {
                let pre_merged = staging.join("pre").join("merged").join(MERGED_BASENAME);
                if resuming && resume::is_done(&out, "pre", "merge", Some(&pre_merged)) {
                    on_log(&format!(
                        "pre-stage : already merged, reusing {}",
                        pre_merged.display()
                    ));
                    merged_inputs.push(pre_merged);
                    pre_code_map = resume::pre_code_map(&out);
                } else {
                    on_log(&format!(
                        "pre-stage : starting ({} file(s) -> 1 merged KMZ)",
                        need_pre.len()
                    ));
                    match pre_stage(
                        &need_pre,
                        &opts.input_path,
                        &staging,
                        opts.pre_fix_name,
                        cancel,
                        on_log,
                    ) {
                        Ok((merged_kmz, cmap, merged_kml)) => {
                            let detail = format!("{} input(s) merged", need_pre.len());
                            resume::record(
                                &out,
                                "pre",
                                "merge",
                                "done",
                                Some(&merged_kmz),
                                Some(&detail),
                            );
                            resume::store_code_map(&out, &cmap);
                            pre_merged_kml = Some((merged_kmz.clone(), merged_kml));
                            merged_inputs.push(merged_kmz);
                            pre_code_map = cmap;
                        }
                        Err(err) => {
                            if err == "cancelled by user" {
                                resume::record(
                                    &out,
                                    "run",
                                    "cancel",
                                    "done",
                                    None,
                                    Some("cancelled by user"),
                                );
                                on_log(&format!(
                                    "cancelled : staging kept for resume ({})",
                                    staging.display()
                                ));
                            } else {
                                resume::record(&out, "pre", "merge", "failed", None, Some(&err));
                                on_log(&format!(
                                    "failed    : staging kept for resume ({})",
                                    staging.display()
                                ));
                            }
                            return Err(err);
                        }
                    }
                }
            }
        }

        let mut engine_inputs = direct;
        engine_inputs.extend(merged_inputs);
        on_log(&format!("engine inputs : {}", engine_inputs.len()));

        let mut run_queue = Vec::new();
        let mut scratch_chunks = Vec::new();
        for kmz in &engine_inputs {
            let label = kmz
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("input.kmz");
            if resuming && resume::is_done(&out, "engine", label, None) {
                on_log(&format!(
                    "skip     : {label} already processed in a previous run"
                ));
                continue;
            }
            if chunked::should_chunk(kmz, CHUNK_THRESHOLD_MB, CHUNK_PROJECTS) {
                let stem = kmz
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("input");
                let chunks = chunked::write_chunks(
                    kmz,
                    &staging.join("chunks"),
                    stem,
                    CHUNK_PROJECTS,
                    on_log,
                )?;
                scratch_chunks.extend(chunks.iter().cloned());
                run_queue.extend(chunks);
            } else {
                run_queue.push(kmz.clone());
            }
        }

        for kmz in &run_queue {
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                resume::record(
                    &out,
                    "run",
                    "cancel",
                    "done",
                    None,
                    Some("cancelled by user"),
                );
                on_log(&format!(
                    "cancelled : staging kept for resume ({})",
                    staging.display()
                ));
                return Err("cancelled by user".to_string());
            }
            let label = kmz
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("input.kmz");
            if resuming && resume::is_done(&out, "engine", label, None) {
                on_log(&format!(
                    "skip     : {label} already processed in a previous run"
                ));
                continue;
            }
            let preloaded_kml = match pre_merged_kml.take() {
                Some((p, k)) if p == *kmz => Some(k),
                other => {
                    pre_merged_kml = other;
                    None
                }
            };
            on_log(&format!("running pipeline on : {}", kmz.display()));
            on_log(&format!("  engine working dir : {}", staging.display()));
            if let Err(err) = pipeline::run_engine_cancellable_with_kml(
                kmz,
                preloaded_kml.as_deref(),
                &staging,
                Some(&want),
                None,
                opts.workers,
                cancel,
                on_log,
            ) {
                if err == "cancelled by user" {
                    resume::record(
                        &out,
                        "run",
                        "cancel",
                        "done",
                        None,
                        Some("cancelled by user"),
                    );
                    on_log(&format!(
                        "cancelled : staging kept for resume ({})",
                        staging.display()
                    ));
                } else {
                    resume::record(&out, "engine", label, "failed", None, Some(&err));
                    on_log(&format!(
                        "failed    : staging kept for resume ({})",
                        staging.display()
                    ));
                }
                return Err(err);
            }
            resume::record(&out, "engine", label, "done", Some(kmz), None);
        }

        if !scratch_chunks.is_empty() {
            let freed = chunked::discard(&scratch_chunks);
            if freed > 0 {
                on_log(&format!(
                    "chunks    : freed {:.0} MB of scratch",
                    freed as f64 / 1e6
                ));
            }
        }

        Ok(pre_code_map)
    })();

    let pre_code_map = res?;

    let projects = discover_projects(&staging);
    on_log(&format!(
        "projects  : {} (all files written into the output root)",
        projects.len()
    ));

    let move_stage_file = |src: &Path, dst: &Path| -> Result<(), String> {
        if fs::rename(src, dst).is_ok() {
            return Ok(());
        }
        fs::copy(src, dst)
            .map(|_| ())
            .map_err(|e| format!("copy {} -> {}: {e}", src.display(), dst.display()))
    };

    let suf = stage_suffix(final_stage);
    let layout_res = (|| -> Result<(), String> {
        if opts.keep_structure {
            let base = common_input_base(&opts.input_path, &inputs);
            let mut dests = input_dests(&inputs, &base);
            for (k, v) in pre_code_map {
                dests.insert(k, v);
            }
            let mut written = 0usize;
            for p in &projects {
                let fname = format!("{p}{suf}.kmz");
                let src = staging.join(&fname);
                if !src.is_file() {
                    continue;
                }
                let rel_dir = dests.get(p).map(String::as_str).unwrap_or("");
                let target_dir = if rel_dir.is_empty() {
                    out.clone()
                } else {
                    out.join(rel_dir)
                };
                fs::create_dir_all(&target_dir)
                    .map_err(|e| format!("create {}: {e}", target_dir.display()))?;
                let dst = target_dir.join(&fname);
                move_stage_file(&src, &dst)?;
                written += 1;
                let rel_out = dst.strip_prefix(&out).unwrap_or(&dst);
                on_log(&format!("  -> {}", rel_out.display()));
            }
            on_log(&format!(
                "  wrote {written} project file(s) into the output root (input structure preserved)"
            ));
        } else {
            for p in &projects {
                let fname = format!("{p}{suf}.kmz");
                let src = staging.join(&fname);
                if src.is_file() {
                    let dst = out.join(&fname);
                    move_stage_file(&src, &dst)?;
                }
            }
            on_log(&format!(
                "  wrote {} project file(s) into the output root",
                projects.len()
            ));
            for p in &projects {
                let fname = format!("{p}{suf}.kmz");
                let dst = out.join(&fname);
                if dst.is_file() {
                    on_log(&format!("  -> {fname}"));
                }
            }
        }
        on_stage(final_stage);
        Ok(())
    })();

    if let Err(err) = layout_res {
        on_log(&format!(
            "failed    : staging kept for resume ({})",
            staging.display()
        ));
        return Err(err);
    }

    let mut summary_files: Vec<PathBuf> = fs::read_dir(&staging)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|n| n.ends_with("__summary.json"))
        })
        .collect();
    summary_files.sort();

    let mut summaries = Vec::new();
    for sf in summary_files {
        if let Ok(raw) = fs::read_to_string(&sf)
            && let Ok(parsed) = serde_json::from_str::<ProjectSummary>(&raw)
        {
            summaries.push(parsed);
        }
    }
    if !summaries.is_empty() {
        write_summary_json(&out.join("summary.json"), &summaries)?;
        let total_markers: usize = summaries.iter().map(|s| s.markers).sum();
        let total_review: usize = summaries.iter().map(|s| s.review).sum();
        on_log(&format!(
            "summary : {} project(s), {} markers, {} need review (summary.json)",
            summaries.len(),
            total_markers,
            total_review
        ));
    }

    resume::finish(&out);
    fs::remove_dir_all(&staging)
        .map_err(|e| format!("remove staging {}: {e}", staging.display()))?;
    on_log(&format!("done. output layout at {}", out.display()));
    on_log(&format!("cleaned staging : {}", staging.display()));

    Ok(PipelineRunResult {
        output_root: out,
        projects,
        summaries,
    })
}
