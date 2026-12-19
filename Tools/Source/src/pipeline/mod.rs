pub mod emit;
pub mod geometry;
pub mod presets;
pub mod s1;
pub mod s2;
pub mod s3;
pub mod s4;
pub mod summary;
pub mod tidy;

use std::borrow::Cow;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::config::{normalize_stages, stage_suffix};
use crate::crashlog;
use crate::pipeline::emit::emit_doc_kml_fast;
use crate::pipeline::s1::S1RawExtractor;
use crate::pipeline::s2::build_s2;
use crate::pipeline::s3::{build_s3_with_styles, doc_dset};
use crate::pipeline::s4::build_s4_with_lookup;
use crate::pipeline::summary::{ProjectSummary, change_summary};

const WORKER_BUDGET_MB: usize = 64;

fn pick_worker_count(n_projects: usize) -> usize {
    let cpus = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let snap = crate::crashlog::read_mem_snapshot();
    let avail_mb = snap.avail_mb.unwrap_or(4096) as usize;
    let by_mem = (avail_mb / WORKER_BUDGET_MB).max(1);
    cpus.min(by_mem).min(n_projects).max(1)
}

/// Run the 4-stage engine on a merged `.kmz` file into `outdir` with optional cancellation.
pub fn run_engine(
    merged_kmz: &Path,
    outdir: &Path,
    stages_opt: Option<&[u8]>,
    only_project: Option<&str>,
    workers_opt: Option<usize>,
    mut on_line: impl FnMut(&str) + Send,
) -> Result<Vec<ProjectSummary>, String> {
    run_engine_cancellable(merged_kmz, outdir, stages_opt, only_project, workers_opt, None, &mut on_line)
}

/// Run the 4-stage engine on a merged `.kmz` file into `outdir`, streaming lines live and
/// honoring an atomic cancellation flag between projects.
pub fn run_engine_cancellable(
    merged_kmz: &Path,
    outdir: &Path,
    stages_opt: Option<&[u8]>,
    only_project: Option<&str>,
    workers_opt: Option<usize>,
    cancel: Option<&AtomicBool>,
    on_line: &mut (dyn FnMut(&str) + Send),
) -> Result<Vec<ProjectSummary>, String> {
    run_engine_cancellable_with_kml(
        merged_kmz,
        None,
        outdir,
        stages_opt,
        only_project,
        workers_opt,
        cancel,
        on_line,
    )
}

/// Fast path accepting an already-built merged KML string in memory to avoid reading/decompressing
/// the intermediate merged `.kmz` back from slow storage.
pub fn run_engine_cancellable_with_kml(
    merged_kmz: &Path,
    preloaded_kml: Option<&str>,
    outdir: &Path,
    stages_opt: Option<&[u8]>,
    only_project: Option<&str>,
    workers_opt: Option<usize>,
    cancel: Option<&AtomicBool>,
    on_line: &mut (dyn FnMut(&str) + Send),
) -> Result<Vec<ProjectSummary>, String> {
    let stages = normalize_stages(stages_opt);
    fs::create_dir_all(outdir).map_err(|e| format!("create {}: {e}", outdir.display()))?;

    let kml_text: Cow<'_, str> = if let Some(pre) = preloaded_kml {
        Cow::Borrowed(pre)
    } else {
        let f = File::open(merged_kmz).map_err(|e| format!("open {}: {e}", merged_kmz.display()))?;
        let mut archive = ZipArchive::new(BufReader::with_capacity(256 * 1024, f))
            .map_err(|e| format!("zip {}: {e}", merged_kmz.display()))?;
        let mut kml_bytes = Vec::new();
        {
            let mut doc_entry = archive
                .by_name("doc.kml")
                .map_err(|e| format!("missing doc.kml in {}: {e}", merged_kmz.display()))?;
            kml_bytes.reserve(doc_entry.size() as usize);
            doc_entry
                .read_to_end(&mut kml_bytes)
                .map_err(|e| e.to_string())?;
        }
        Cow::Owned(String::from_utf8_lossy(&kml_bytes).into_owned())
    };

    on_line(&format!("[engine] source : {}", merged_kmz.display()));
    let raw_extractor = S1RawExtractor::prepare(&kml_text)?;

    let mut selected: Vec<&str> = raw_extractor
        .project_order
        .iter()
        .map(String::as_str)
        .collect();
    if let Some(only) = only_project {
        selected.retain(|&p| p == only);
        if selected.is_empty() {
            return Err(format!("project not found: {only}"));
        }
    }

    let n_jobs = selected.len();
    let n_workers = workers_opt
        .map(|w| w.max(1).min(n_jobs.max(1)))
        .unwrap_or_else(|| pick_worker_count(n_jobs.max(1)));
    on_line(&format!(
        "[engine] running {n_jobs} project(s) across {n_workers} worker(s)"
    ));

    let next_idx = AtomicUsize::new(0);
    let results: Mutex<Vec<Result<(String, Option<ProjectSummary>), String>>> =
        Mutex::new(Vec::with_capacity(n_jobs));
    let log_lock: Mutex<&mut (dyn FnMut(&str) + Send)> = Mutex::new(on_line);

    std::thread::scope(|scope| {
        for _ in 0..n_workers {
            scope.spawn(|| loop {
                if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                    break;
                }
                let slot = next_idx.fetch_add(1, Ordering::Relaxed);
                if slot >= n_jobs {
                    break;
                }
                let pname = selected[slot];
                crashlog::phase(&format!("project {pname}"));

                let res = (|| -> Result<(String, Option<ProjectSummary>), String> {
                    let s1_pristine = raw_extractor.parse_project_s1(pname)?;
                    let doc = s1_pristine
                        .document()
                        .ok_or_else(|| format!("missing Document in {pname}"))?;
                    let dset = doc_dset(doc);

                    let s2 = if stages.contains(&2) {
                        Some(build_s2(&s1_pristine, pname))
                    } else {
                        None
                    };
                    let s3 = if stages.contains(&3) {
                        let base = s2.as_ref().unwrap_or(&s1_pristine);
                        Some(build_s3_with_styles(
                            base,
                            pname,
                            Some(&s1_pristine),
                            Some(&dset),
                            Some(&raw_extractor.style_doc),
                        ))
                    } else {
                        None
                    };
                    let s4 = if stages.contains(&4) {
                        let base = s3.as_ref().or(s2.as_ref()).unwrap_or(&s1_pristine);
                        Some(build_s4_with_lookup(
                            base,
                            &raw_extractor.style_colors,
                            &raw_extractor.style_maps,
                        ))
                    } else {
                        None
                    };

                    let final_stage = *stages.last().unwrap_or(&4);
                    let body = if final_stage == 1 {
                        raw_extractor.s1_doc_kml(pname)?
                    } else {
                        let (insert_pos, s1_body_raw) = raw_extractor.s1_body_only_kml(pname)?;
                        let (tree_root, stage_code) = match final_stage {
                            2 => (s2.as_ref().unwrap_or(&s1_pristine), "S2"),
                            3 => (s3.as_ref().unwrap_or(&s1_pristine), "S3"),
                            _ => (s4.as_ref().unwrap_or(&s1_pristine), "S4"),
                        };
                        emit_doc_kml_fast(
                            &s1_body_raw,
                            &raw_extractor.shared_styles_decls,
                            insert_pos,
                            tree_root,
                            pname,
                            stage_code,
                        )
                    };

                    let out_name = format!("{pname}{}.kmz", stage_suffix(final_stage));
                    let out_path = outdir.join(&out_name);
                    {
                        let out_f = File::create(&out_path)
                            .map_err(|e| format!("create {}: {e}", out_path.display()))?;
                        let mut zw = ZipWriter::new(BufWriter::with_capacity(256 * 1024, out_f));
                        let opts = SimpleFileOptions::default()
                            .compression_method(CompressionMethod::Deflated)
                            .compression_level(Some(1));
                        zw.start_file("doc.kml", opts).map_err(|e| e.to_string())?;
                        zw.write_all(body.as_bytes()).map_err(|e| e.to_string())?;
                        zw.finish().map_err(|e| e.to_string())?;
                    }

                    let summ = if stages.contains(&4)
                        && let Some(ref s4_doc) = s4
                    {
                        let summ = change_summary(&s1_pristine, s4_doc, pname);
                        let summ_path = outdir.join(format!("{pname}__summary.json"));
                        let json_str = serde_json::to_string_pretty(&summ)
                            .map_err(|e| e.to_string())?;
                        fs::write(&summ_path, json_str).map_err(|e| e.to_string())?;
                        Some(summ)
                    } else {
                        None
                    };
                    Ok((pname.to_string(), summ))
                })();

                if let Ok((ref done_name, _)) = res
                    && let Ok(mut cb) = log_lock.lock()
                {
                    cb(&format!("== {done_name}"));
                }
                if let Ok(mut g) = results.lock() {
                    g.push(res);
                }
            });
        }
    });

    if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
        return Err("cancelled by user".to_string());
    }
    let collected = results
        .into_inner()
        .map_err(|_| "mutex poisoned".to_string())?;
    let mut summaries = Vec::new();
    for item in collected {
        let (_, summ_opt) = item?;
        if let Some(s) = summ_opt {
            summaries.push(s);
        }
    }
    Ok(summaries)
}
