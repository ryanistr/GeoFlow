pub mod state;

use std::collections::BTreeSet;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use regex::Regex;
use serde_json::{Value, json};
use walkdir::WalkDir;

use crate::config::{INPUT_DIR_NAME, OUTPUT_DIR_NAME, normalize_stages};
use crate::crashlog;
use crate::i18n;
use crate::orchestrator::{self, PipelineOptions};
use crate::pipeline::summary::ProjectSummary;
use crate::resume::{self, ResumeCheck};
use crate::ui::state::{
    QueueRow, ResumeBannerInfo, StepRow, UiStateSnapshot, build_idle_rows,
    collect_all_folder_rels, collect_output_kmz_files, export_single_or_zip_output, format_bytes,
    format_idle_queue_subtitle, format_stage_summary, format_val_idle_subtitle,
    idle_rows_from_scan, load_existing_summaries, scan_tree, write_csv_results, zip_output_dir,
};

unsafe extern "C" {
    fn geoflow_qt_push_event(bridge_ptr: *mut c_void, ptr: *const c_char, len: usize);
    fn geoflow_qt_run_app(
        qrc_entry_url: *const c_char,
        smoke_test: bool,
        rust_ctx: *mut c_void,
        dispatch_fn: extern "C" fn(*mut c_void, *const c_char, *const c_char),
        ready_fn: extern "C" fn(*mut c_void, *mut c_void, *const c_char, *const c_char),
    ) -> c_int;
}

struct InnerState {
    bridge_ptr: usize,
    workspace_dir: PathBuf,
    input_dir: PathBuf,
    output_dir: PathBuf,
    theme: String,
    language: String,
    input_filter: String,
    output_filter: String,
    input_expanded: BTreeSet<String>,
    output_expanded: BTreeSet<String>,
    queue_files: Vec<PathBuf>,
    removed_queue: BTreeSet<PathBuf>,
    stages: [bool; 4],
    current_stage: u8,
    stage_blocked_count: u64,
    stage_blocked_stage: u8,
    keep_structure: bool,
    pre_fix_name: bool,
    pre_merge: bool,
    open_on_finish: bool,
    zip_multi: bool,
    busy: bool,
    stopping: bool,
    phase: String,
    phase_title: String,
    progress_done: usize,
    progress_total: usize,
    progress_markers: usize,
    current_project: String,
    live_step_text: String,
    elapsed_secs: u64,
    active_view: String,
    app_mode: String,
    validate_source: String,
    auto_fix_all: bool,
    std_view: String,
    val_view: String,
    val_current_stage: u8,
    val_steps: Vec<StepRow>,
    steps: Vec<StepRow>,
    results: Vec<ProjectSummary>,
    log_count: usize,
    want_resume: bool,
    audit_report: Option<crate::task8_audit::Task8AuditReport>,
    audit_running: bool,
    fix_all_running: bool,
    metadata_table: Option<Arc<crate::metadata_table::MetadataTable>>,
    metadata_preview: Option<crate::metadata_table::MetadataPreview>,
    cached_snap: Option<UiStateSnapshot>,
}

impl InnerState {
    fn new(workspace: PathBuf) -> Self {
        let input_dir = workspace.join(INPUT_DIR_NAME);
        let output_dir = workspace.join(OUTPUT_DIR_NAME);
        if !input_dir.is_dir() {
            let _ = fs::create_dir_all(&input_dir);
        }
        if !output_dir.is_dir() {
            let _ = fs::create_dir_all(&output_dir);
        }

        let mut st = Self {
            bridge_ptr: 0,
            workspace_dir: workspace,
            input_dir,
            output_dir,
            theme: "dark".to_string(),
            language: "en".to_string(),
            input_filter: String::new(),
            output_filter: String::new(),
            input_expanded: BTreeSet::new(),
            output_expanded: BTreeSet::new(),
            queue_files: Vec::new(),
            removed_queue: BTreeSet::new(),
            stages: [true, true, true, true],
            current_stage: 0,
            stage_blocked_count: 0,
            stage_blocked_stage: 0,
            keep_structure: false,
            pre_fix_name: true,
            pre_merge: true,
            open_on_finish: false,
            zip_multi: false,
            busy: false,
            stopping: false,
            phase: "idle".to_string(),
            phase_title: i18n::tr("en", "state_idle").to_string(),
            progress_done: 0,
            progress_total: 0,
            progress_markers: 0,
            current_project: String::new(),
            live_step_text: String::new(),
            elapsed_secs: 0,
            active_view: "idle".to_string(),
            app_mode: "standardize".to_string(),
            validate_source: "input".to_string(),
            auto_fix_all: false,
            std_view: "idle".to_string(),
            val_view: "idle".to_string(),
            val_current_stage: 0,
            val_steps: Self::default_val_steps("en", false, false),
            steps: Self::default_steps("en", true, true, false, false),
            results: Vec::new(),
            log_count: 0,
            want_resume: false,
            audit_report: None,
            audit_running: false,
            fix_all_running: false,
            metadata_table: None,
            metadata_preview: None,
            cached_snap: None,
        };
        if let Ok(t) = std::env::var("GEOFLOW_SCREENSHOT_THEME")
            && matches!(t.as_str(), "dark" | "light")
        {
            st.theme = t;
        }
        st
    }

    fn apply_initial_theme_lang(&mut self, theme: &str, lang: &str) {
        if matches!(theme, "dark" | "light") {
            self.theme = theme.to_string();
        }
        if let Ok(t) = std::env::var("GEOFLOW_SCREENSHOT_THEME")
            && matches!(t.as_str(), "dark" | "light")
        {
            self.theme = t;
        }
        if matches!(lang, "en" | "id") {
            self.language = lang.to_string();
            if !self.busy && self.phase == "idle" {
                self.phase_title = i18n::tr(&self.language, "state_idle").to_string();
            }
            self.steps = Self::default_steps(&self.language, self.pre_fix_name, self.pre_merge, false, false);
            self.val_steps = Self::default_val_steps(&self.language, self.auto_fix_all, false);
        }
    }

    fn perform_initial_scan(&mut self) {
        self.rescan_queue();
        let force_idle = std::env::var("GEOFLOW_SCREENSHOT_VIEW").as_deref() == Ok("idle");
        if !force_idle && !orchestrator::inspect_output_entries(&self.output_dir).is_empty() {
            let mut existing_summaries = load_existing_summaries(&self.output_dir);
            if !existing_summaries.is_empty() {
                existing_summaries.sort_by(|a, b| a.project.cmp(&b.project));
                self.results = existing_summaries;
                self.std_view = "results".to_string();
                if self.app_mode == "standardize" {
                    self.active_view = "results".to_string();
                }
            }
        }
    }

    fn default_val_steps(lang: &str, auto_fix: bool, running: bool) -> Vec<StepRow> {
        let pending = if running { "pending" } else { "idle" };
        vec![
            StepRow {
                id: 1,
                label: i18n::tr(lang, "val_live_step_1").to_string(),
                detail: String::new(),
                status: pending.to_string(),
            },
            StepRow {
                id: 2,
                label: i18n::tr(lang, "val_live_step_2").to_string(),
                detail: String::new(),
                status: pending.to_string(),
            },
            StepRow {
                id: 3,
                label: i18n::tr(lang, "val_live_step_3").to_string(),
                detail: if !auto_fix {
                    i18n::tr(lang, "live_step_off").to_string()
                } else {
                    String::new()
                },
                status: if !auto_fix {
                    "off".to_string()
                } else {
                    pending.to_string()
                },
            },
            StepRow {
                id: 4,
                label: i18n::tr(lang, "val_live_step_4").to_string(),
                detail: String::new(),
                status: pending.to_string(),
            },
        ]
    }

    fn default_steps(
        lang: &str,
        fix: bool,
        merge: bool,
        all_merged: bool,
        running: bool,
    ) -> Vec<StepRow> {
        let pending = if running { "pending" } else { "idle" };
        vec![
            StepRow {
                id: 1,
                label: i18n::tr(lang, "live_step_1").to_string(),
                detail: if !fix {
                    i18n::tr(lang, "live_step_off").to_string()
                } else {
                    String::new()
                },
                status: if !fix {
                    "off".to_string()
                } else {
                    pending.to_string()
                },
            },
            StepRow {
                id: 2,
                label: i18n::tr(lang, "live_step_2").to_string(),
                detail: if !merge {
                    i18n::tr(lang, "live_step_off").to_string()
                } else if all_merged {
                    i18n::tr(lang, "live_step_direct").to_string()
                } else {
                    String::new()
                },
                status: if !merge {
                    "off".to_string()
                } else if all_merged {
                    "direct".to_string()
                } else {
                    pending.to_string()
                },
            },
            StepRow {
                id: 3,
                label: i18n::tr(lang, "live_step_3").to_string(),
                detail: String::new(),
                status: pending.to_string(),
            },
            StepRow {
                id: 4,
                label: i18n::tr(lang, "live_step_4").to_string(),
                detail: String::new(),
                status: pending.to_string(),
            },
        ]
    }

    fn selected_stage_nums(&self) -> Vec<u8> {
        let sel: Vec<u8> = self
            .stages
            .iter()
            .enumerate()
            .filter_map(|(i, &on)| if on { Some((i + 1) as u8) } else { None })
            .collect();
        normalize_stages(Some(&sel))
    }

    fn rescan_queue(&mut self) {
        let staging = resume::staging_dir(&self.output_dir);
        let scanned =
            orchestrator::resolve_inputs(&self.input_dir, &[staging]).unwrap_or_default();
        self.removed_queue.retain(|p| p.is_file());
        self.queue_files = scanned
            .into_iter()
            .filter(|p| !self.removed_queue.contains(p))
            .collect();
    }

    fn snapshot(&mut self) -> UiStateSnapshot {
        if self.busy
            && let Some(mut snap) = self.cached_snap.clone()
        {
            snap.busy = self.busy;
            snap.stopping = self.stopping;
            snap.phase = self.phase.clone();
            snap.phase_title = self.phase_title.clone();
            snap.progress_done = self.progress_done;
            snap.progress_total = self.progress_total;
            snap.progress_markers = self.progress_markers;
            snap.current_project = self.current_project.clone();
            snap.live_step_text = self.live_step_text.clone();
            snap.live_meta_text = if self.progress_markers > 0 {
                let tot = if self.progress_total > 0 {
                    self.progress_total.to_string()
                } else {
                    "?".to_string()
                };
                i18n::tr(&self.language, "live_meta_markers")
                    .replace("{done}", &self.progress_done.to_string())
                    .replace("{total}", &tot)
                    .replace("{markers}", &self.progress_markers.to_string())
            } else if self.progress_total > 0 || self.progress_done > 0 {
                let tot = if self.progress_total > 0 {
                    self.progress_total.to_string()
                } else {
                    "?".to_string()
                };
                i18n::tr(&self.language, "live_meta_progress")
                    .replace("{done}", &self.progress_done.to_string())
                    .replace("{total}", &tot)
            } else {
                i18n::tr(&self.language, "files_label")
                    .replace("{n}", &self.queue_files.len().to_string())
            };
            snap.elapsed_secs = self.elapsed_secs;
            snap.active_view = if self.app_mode == "validate" {
                self.val_view.clone()
            } else {
                self.std_view.clone()
            };
            snap.std_view = self.std_view.clone();
            snap.val_view = self.val_view.clone();
            snap.current_stage = self.current_stage;
            snap.val_current_stage = self.val_current_stage;
            snap.steps = self.steps.clone();
            snap.val_steps = self.val_steps.clone();
            snap.log_count = self.log_count;
            snap.audit_running = self.audit_running;
            snap.fix_all_running = self.fix_all_running;
            return snap;
        }

        let in_scan = scan_tree(&self.input_dir, &self.input_expanded, &self.input_filter, false, true);
        let out_scan =
            scan_tree(&self.output_dir, &self.output_expanded, &self.output_filter, true, false);
        let (output_kmz_count, single_output_kmz_name) =
            if self.output_filter.is_empty() && out_scan.n_folders == 0 {
                let kmz_rows: Vec<&crate::ui::state::TreeRow> = out_scan
                    .rows
                    .iter()
                    .filter(|r| !r.is_dir && r.ext_upper == "KMZ")
                    .collect();
                let single = if kmz_rows.len() == 1 {
                    kmz_rows[0].name.clone()
                } else {
                    String::new()
                };
                (kmz_rows.len(), single)
            } else {
                let out_kmz = collect_output_kmz_files(&self.output_dir);
                let single = if out_kmz.len() == 1 {
                    out_kmz[0]
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("")
                        .to_string()
                } else {
                    String::new()
                };
                (out_kmz.len(), single)
            };
        let idle_rows = if self.input_filter.trim().is_empty() {
            idle_rows_from_scan(&in_scan, &self.language)
        } else {
            build_idle_rows(&self.input_dir, &self.language)
        };
        let val_idle_rows = if self.validate_source == "output" {
            if self.output_filter.trim().is_empty() {
                idle_rows_from_scan(&out_scan, &self.language)
            } else {
                build_idle_rows(&self.output_dir, &self.language)
            }
        } else {
            idle_rows.clone()
        };
        let val_idle_subtitle = format_val_idle_subtitle(
            &self.language,
            self.auto_fix_all,
            &self.validate_source,
            self.keep_structure,
        );
        let idle_queue_subtitle = format_idle_queue_subtitle(
            &self.language,
            &self.stages,
            self.pre_fix_name,
            self.pre_merge,
            self.keep_structure,
        );
        let live_meta_text = if !self.busy {
            String::new()
        } else if self.progress_markers > 0 {
            let tot = if self.progress_total > 0 {
                self.progress_total.to_string()
            } else {
                "?".to_string()
            };
            i18n::tr(&self.language, "live_meta_markers")
                .replace("{done}", &self.progress_done.to_string())
                .replace("{total}", &tot)
                .replace("{markers}", &self.progress_markers.to_string())
        } else if (self.progress_total > 0
            && self
                .steps
                .get(3)
                .is_some_and(|s| s.status == "running" || s.status == "done"))
            || self.progress_done > 0
        {
            let tot = if self.progress_total > 0 {
                self.progress_total.to_string()
            } else {
                "?".to_string()
            };
            i18n::tr(&self.language, "live_meta_progress")
                .replace("{done}", &self.progress_done.to_string())
                .replace("{total}", &tot)
        } else {
            i18n::tr(&self.language, "files_label")
                .replace("{n}", &self.queue_files.len().to_string())
        };

        let input_summary = i18n::tr(&self.language, "input_summary")
            .replace("{folders}", &in_scan.n_folders.to_string())
            .replace("{files}", &in_scan.n_files.to_string());
        let output_summary = i18n::tr(&self.language, "output_summary")
            .replace("{folders}", &out_scan.n_folders.to_string())
            .replace("{files}", &out_scan.n_files.to_string());

        let queue_rows: Vec<QueueRow> = self
            .queue_files
            .iter()
            .map(|p| {
                let name = p
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_string();
                let rel_name = p
                    .strip_prefix(&self.input_dir)
                    .unwrap_or(p)
                    .to_string_lossy()
                    .replace('\\', "/");
                let sz = fs::metadata(p).map(|m| m.len()).unwrap_or(0);
                let kind = p
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or("KMZ")
                    .to_ascii_uppercase();
                QueueRow {
                    path: p.to_string_lossy().into_owned(),
                    name,
                    rel_name,
                    kind,
                    size_text: format_bytes(sz),
                }
            })
            .collect();

        let want = self.selected_stage_nums();
        let stages_label = want
            .iter()
            .map(|s| {
                let w = if self.language == i18n::LANG_ID {
                    "Tahap"
                } else {
                    "Stage"
                };
                format!("{w} {s}")
            })
            .collect::<Vec<_>>()
            .join(", ");

        let resume_banner = match resume::inspect(
            &self.output_dir,
            &self.queue_files,
            &want,
            self.keep_structure,
            self.pre_merge,
            self.pre_fix_name,
        ) {
            ResumeCheck::None => ResumeBannerInfo {
                available: false,
                is_stray: false,
                done_units: 0,
                total_units: 0,
                pending_units: 0,
                want_resume: self.want_resume,
                stages_label,
            },
            ResumeCheck::Stray => ResumeBannerInfo {
                available: true,
                is_stray: true,
                done_units: 0,
                total_units: 0,
                pending_units: 0,
                want_resume: false,
                stages_label,
            },
            ResumeCheck::Resumable {
                done_units,
                total_hint,
            } => {
                let tot = total_hint.max(done_units);
                ResumeBannerInfo {
                    available: true,
                    is_stray: false,
                    done_units,
                    total_units: tot,
                    pending_units: tot.saturating_sub(done_units),
                    want_resume: self.want_resume,
                    stages_label,
                }
            }
        };

        let total_projects = self.results.len();
        let total_markers: usize = self.results.iter().map(|r| r.markers).sum();
        let total_review: usize = self.results.iter().map(|r| r.review).sum();

        let snap = UiStateSnapshot {
            theme: self.theme.clone(),
            language: self.language.clone(),
            tr: i18n::strings_map(&self.language),
            workspace_dir: self.workspace_dir.to_string_lossy().into_owned(),
            input_dir: self.input_dir.to_string_lossy().into_owned(),
            output_dir: self.output_dir.to_string_lossy().into_owned(),
            input_summary,
            output_summary,
            input_filter: self.input_filter.clone(),
            output_filter: self.output_filter.clone(),
            input_rows: in_scan.rows,
            output_rows: out_scan.rows,
            input_folders: in_scan.folder_rels,
            output_folders: out_scan.folder_rels,
            input_total_kmz: in_scan.total_matching_files,
            output_top_count: out_scan.total_matching_files,
            output_kmz_count,
            single_output_kmz_name,
            queue_rows,
            idle_rows,
            idle_queue_subtitle,
            stages: self.stages,
            stage_summary: format_stage_summary(&self.language, &self.stages),
            current_stage: self.current_stage,
            stage_blocked_count: self.stage_blocked_count,
            stage_blocked_stage: self.stage_blocked_stage,
            keep_structure: self.keep_structure,
            pre_fix_name: self.pre_fix_name,
            pre_merge: self.pre_merge,
            open_on_finish: self.open_on_finish,
            zip_multi: self.zip_multi,
            busy: self.busy,
            stopping: self.stopping,
            phase: self.phase.clone(),
            phase_title: self.phase_title.clone(),
            progress_done: self.progress_done,
            progress_total: self.progress_total,
            progress_markers: self.progress_markers,
            current_project: self.current_project.clone(),
            live_step_text: self.live_step_text.clone(),
            live_meta_text,
            elapsed_secs: self.elapsed_secs,
            active_view: if self.app_mode == "validate" {
                self.val_view.clone()
            } else {
                self.std_view.clone()
            },
            app_mode: self.app_mode.clone(),
            validate_source: self.validate_source.clone(),
            auto_fix_all: self.auto_fix_all,
            std_view: self.std_view.clone(),
            val_view: self.val_view.clone(),
            val_current_stage: self.val_current_stage,
            val_steps: self.val_steps.clone(),
            val_idle_rows,
            val_idle_subtitle,
            steps: self.steps.clone(),
            results: self.results.clone(),
            total_projects,
            total_markers,
            total_review,
            log_count: self.log_count,
            resume_banner,
            audit_report: self.audit_report.clone(),
            audit_running: self.audit_running,
            fix_all_running: self.fix_all_running,
            metadata_file_name: self
                .metadata_table
                .as_ref()
                .map(|m| m.source_name.clone())
                .unwrap_or_default(),
            metadata_count: self.metadata_table.as_ref().map(|m| m.len()).unwrap_or(0),
            metadata_preview: self.metadata_preview.clone(),
        };
        self.cached_snap = Some(snap.clone());
        snap
    }

    fn snapshot_fast(&self) -> UiStateSnapshot {
        let input_summary = i18n::tr(&self.language, "input_summary")
            .replace("{folders}", "0")
            .replace("{files}", "0");
        let output_summary = i18n::tr(&self.language, "output_summary")
            .replace("{folders}", "0")
            .replace("{files}", "0");
        let idle_queue_subtitle = format_idle_queue_subtitle(
            &self.language,
            &self.stages,
            self.pre_fix_name,
            self.pre_merge,
            self.keep_structure,
        );
        let val_idle_subtitle = format_val_idle_subtitle(
            &self.language,
            self.auto_fix_all,
            &self.validate_source,
            self.keep_structure,
        );
        let snap = UiStateSnapshot {
            theme: self.theme.clone(),
            language: self.language.clone(),
            tr: i18n::strings_map(&self.language),
            workspace_dir: self.workspace_dir.to_string_lossy().into_owned(),
            input_dir: self.input_dir.to_string_lossy().into_owned(),
            output_dir: self.output_dir.to_string_lossy().into_owned(),
            input_summary,
            output_summary,
            input_filter: self.input_filter.clone(),
            output_filter: self.output_filter.clone(),
            input_rows: Vec::new(),
            output_rows: Vec::new(),
            input_folders: Vec::new(),
            output_folders: Vec::new(),
            input_total_kmz: 0,
            output_top_count: 0,
            output_kmz_count: 0,
            single_output_kmz_name: String::new(),
            queue_rows: Vec::new(),
            idle_rows: Vec::new(),
            idle_queue_subtitle,
            stages: self.stages,
            stage_summary: format_stage_summary(&self.language, &self.stages),
            current_stage: self.current_stage,
            stage_blocked_count: self.stage_blocked_count,
            stage_blocked_stage: self.stage_blocked_stage,
            keep_structure: self.keep_structure,
            pre_fix_name: self.pre_fix_name,
            pre_merge: self.pre_merge,
            open_on_finish: self.open_on_finish,
            zip_multi: self.zip_multi,
            busy: self.busy,
            stopping: self.stopping,
            phase: self.phase.clone(),
            phase_title: self.phase_title.clone(),
            progress_done: 0,
            progress_total: 0,
            progress_markers: 0,
            current_project: String::new(),
            live_step_text: String::new(),
            live_meta_text: String::new(),
            elapsed_secs: 0,
            active_view: if self.app_mode == "validate" {
                self.val_view.clone()
            } else {
                self.std_view.clone()
            },
            app_mode: self.app_mode.clone(),
            validate_source: self.validate_source.clone(),
            auto_fix_all: self.auto_fix_all,
            std_view: self.std_view.clone(),
            val_view: self.val_view.clone(),
            val_current_stage: self.val_current_stage,
            val_steps: self.val_steps.clone(),
            val_idle_rows: Vec::new(),
            val_idle_subtitle,
            steps: self.steps.clone(),
            results: Vec::new(),
            total_projects: 0,
            total_markers: 0,
            total_review: 0,
            log_count: self.log_count,
            resume_banner: ResumeBannerInfo {
                available: false,
                is_stray: false,
                done_units: 0,
                total_units: 0,
                pending_units: 0,
                want_resume: false,
                stages_label: String::new(),
            },
            audit_report: None,
            audit_running: false,
            fix_all_running: false,
            metadata_file_name: String::new(),
            metadata_count: 0,
            metadata_preview: None,
        };
        snap
    }
}

struct AppController {
    inner: Mutex<InnerState>,
    cancel_flag: Arc<AtomicBool>,
    smoke_test: bool,
}

fn push_json_event(bridge_ptr: usize, payload: &Value) {
    if bridge_ptr == 0 {
        return;
    }
    let text = serde_json::to_string(payload).unwrap_or_default();
    // SAFETY: Qt bridge pointer outlives app event loop; payload slice is copied immediately.
    unsafe {
        geoflow_qt_push_event(
            bridge_ptr as *mut c_void,
            text.as_ptr() as *const c_char,
            text.len(),
        );
    }
}

fn push_state(ctrl: &AppController) {
    let (bridge_ptr, snap) = {
        let mut g = ctrl.inner.lock().unwrap();
        (g.bridge_ptr, g.snapshot())
    };
    let ev = json!({ "kind": "state", "data": snap });
    push_json_event(bridge_ptr, &ev);
}

fn push_state_fast(ctrl: &AppController) {
    let (bridge_ptr, snap) = {
        let g = ctrl.inner.lock().unwrap();
        (g.bridge_ptr, g.snapshot_fast())
    };
    let ev = json!({ "kind": "state", "data": snap });
    push_json_event(bridge_ptr, &ev);
}

fn push_toast(ctrl: &AppController, msg: &str, is_error: bool) {
    let bridge_ptr = { ctrl.inner.lock().unwrap().bridge_ptr };
    let ev = json!({ "kind": "toast", "message": msg, "isError": is_error });
    push_json_event(bridge_ptr, &ev);
}

fn push_prompt(ctrl: &AppController, data: Value) {
    let bridge_ptr = { ctrl.inner.lock().unwrap().bridge_ptr };
    let ev = json!({ "kind": "prompt", "data": data });
    push_json_event(bridge_ptr, &ev);
}

fn push_log_batch(ctrl: &AppController, lines: Vec<String>, clear: bool) {
    if lines.is_empty() && !clear {
        return;
    }
    let bridge_ptr = {
        let mut g = ctrl.inner.lock().unwrap();
        if clear {
            g.log_count = 0;
        }
        g.log_count += lines.len();
        g.bridge_ptr
    };
    let ev = json!({ "kind": "log", "clear": clear, "lines": lines });
    push_json_event(bridge_ptr, &ev);
}

fn unique_dest_in(dir: &Path, file_name: &str) -> PathBuf {
    let candidate = dir.join(file_name);
    if !candidate.exists() {
        return candidate;
    }
    let p = Path::new(file_name);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("item");
    let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("");
    for n in 2..=9999 {
        let alt = if ext.is_empty() {
            format!("{stem}_{n}")
        } else {
            format!("{stem}_{n}.{ext}")
        };
        let c = dir.join(alt);
        if !c.exists() {
            return c;
        }
    }
    dir.join(format!("{stem}_copy"))
}

fn copy_dir_kmz(src_dir: &Path, dst_dir: &Path) -> Result<usize, String> {
    let mut copied = 0usize;
    for entry in WalkDir::new(src_dir).into_iter().filter_map(Result::ok) {
        if !entry.file_type().is_file() {
            continue;
        }
        let ok = entry.path().extension().and_then(|e| e.to_str()).is_some_and(|e| {
            e.eq_ignore_ascii_case("kmz") || e.eq_ignore_ascii_case("kml")
        });
        if !ok {
            continue;
        }
        let rel = entry.path().strip_prefix(src_dir).unwrap_or(entry.path());
        let dst = dst_dir.join(rel);
        if let Some(par) = dst.parent() {
            fs::create_dir_all(par).map_err(|e| e.to_string())?;
        }
        fs::copy(entry.path(), &dst).map_err(|e| format!("copy {}: {e}", entry.path().display()))?;
        copied += 1;
    }
    Ok(copied)
}

fn handle_add_paths(ctrl: &AppController, paths: &[String]) {
    let (input_dir, lang) = {
        let g = ctrl.inner.lock().unwrap();
        (g.input_dir.clone(), g.language.clone())
    };
    let canon_input = fs::canonicalize(&input_dir).unwrap_or_else(|_| input_dir.clone());
    let mut added = 0usize;

    for raw in paths {
        let p = PathBuf::from(raw);
        let canon = fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
        if !canon.exists() {
            continue;
        }
        if canon.starts_with(&canon_input) {
            let mut g = ctrl.inner.lock().unwrap();
            if canon.is_file() {
                g.removed_queue.remove(&canon);
                added += 1;
            }
            continue;
        }
        if canon.is_file() {
            let ok = canon
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("kmz") || e.eq_ignore_ascii_case("kml"));
            if !ok {
                continue;
            }
            let fname = canon
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("input.kmz");
            let dst = unique_dest_in(&input_dir, fname);
            match fs::copy(&canon, &dst) {
                Ok(_) => {
                    let mut g = ctrl.inner.lock().unwrap();
                    g.removed_queue.remove(&dst);
                    added += 1;
                }
                Err(e) => {
                    push_toast(ctrl, &format!("Copy failed: {e}"), true);
                    return;
                }
            }
        } else if canon.is_dir() {
            let dname = canon
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("folder");
            let dst = unique_dest_in(&input_dir, dname);
            match copy_dir_kmz(&canon, &dst) {
                Ok(n) => {
                    added += n;
                    let mut g = ctrl.inner.lock().unwrap();
                    g.removed_queue.clear();
                }
                Err(e) => {
                    push_toast(ctrl, &format!("Copy failed: {e}"), true);
                    return;
                }
            }
        }
    }

    {
        let mut g = ctrl.inner.lock().unwrap();
        g.rescan_queue();
        if !g.busy && g.std_view == "results" && added > 0 {
            g.std_view = "idle".to_string();
        }
    }
    push_state(ctrl);
    if added > 0 {
        let msg = i18n::tr(&lang, "scan_result").replace("{n}", &added.to_string());
        push_toast(ctrl, &msg, false);
    }
}

fn side_root(g: &InnerState, side: &str) -> PathBuf {
    if side == "output" {
        g.output_dir.clone()
    } else {
        g.input_dir.clone()
    }
}

fn validate_safe_child(root: &Path, target: &Path) -> Result<PathBuf, String> {
    let cr = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let ct = fs::canonicalize(target).map_err(|_| "path not found".to_string())?;
    if ct == cr || !ct.starts_with(&cr) {
        return Err("path outside workspace".to_string());
    }
    Ok(ct)
}

fn handle_rename(ctrl: &AppController, side: &str, raw_path: &str, new_name: &str) {
    let trimmed = new_name.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains('/')
        || trimmed.contains('\\')
    {
        let lang = ctrl.inner.lock().unwrap().language.clone();
        push_toast(ctrl, i18n::tr(&lang, "rename_invalid"), true);
        return;
    }
    let root = {
        let g = ctrl.inner.lock().unwrap();
        side_root(&g, side)
    };
    let src = match validate_safe_child(&root, Path::new(raw_path)) {
        Ok(p) => p,
        Err(e) => {
            push_toast(ctrl, &e, true);
            return;
        }
    };
    let Some(par) = src.parent() else { return };
    let dst = par.join(trimmed);
    if dst.exists() {
        let lang = ctrl.inner.lock().unwrap().language.clone();
        let msg = i18n::tr(&lang, "rename_exists").replace("{name}", trimmed);
        push_toast(ctrl, &msg, true);
        return;
    }
    if let Err(e) = fs::rename(&src, &dst) {
        push_toast(ctrl, &format!("Rename failed: {e}"), true);
        return;
    }
    {
        let mut g = ctrl.inner.lock().unwrap();
        g.rescan_queue();
    }
    push_state(ctrl);
}

fn handle_move(ctrl: &AppController, side: &str, raw_path: &str, target_rel: &str) {
    let root = {
        let g = ctrl.inner.lock().unwrap();
        side_root(&g, side)
    };
    let src = match validate_safe_child(&root, Path::new(raw_path)) {
        Ok(p) => p,
        Err(e) => {
            push_toast(ctrl, &e, true);
            return;
        }
    };
    let cr = fs::canonicalize(&root).unwrap_or_else(|_| root.clone());
    let dest_dir = if target_rel.is_empty() || target_rel == "(root)" {
        cr.clone()
    } else {
        let p = cr.join(target_rel);
        let Ok(cp) = fs::canonicalize(&p) else {
            push_toast(ctrl, "destination not found", true);
            return;
        };
        if !cp.starts_with(&cr) || !cp.is_dir() {
            push_toast(ctrl, "invalid destination", true);
            return;
        }
        cp
    };
    if src.is_dir() && (dest_dir == src || dest_dir.starts_with(&src)) {
        let lang = ctrl.inner.lock().unwrap().language.clone();
        push_toast(ctrl, i18n::tr(&lang, "move_invalid"), true);
        return;
    }
    let Some(name) = src.file_name() else { return };
    let dst = dest_dir.join(name);
    if dst.exists() {
        let lang = ctrl.inner.lock().unwrap().language.clone();
        let msg =
            i18n::tr(&lang, "rename_exists").replace("{name}", &name.to_string_lossy());
        push_toast(ctrl, &msg, true);
        return;
    }
    if let Err(e) = fs::rename(&src, &dst) {
        push_toast(ctrl, &format!("Move failed: {e}"), true);
        return;
    }
    {
        let mut g = ctrl.inner.lock().unwrap();
        g.rescan_queue();
    }
    push_state(ctrl);
}

fn handle_delete(ctrl: &AppController, side: &str, raw_path: &str) {
    let root = {
        let g = ctrl.inner.lock().unwrap();
        side_root(&g, side)
    };
    let target = match validate_safe_child(&root, Path::new(raw_path)) {
        Ok(p) => p,
        Err(e) => {
            push_toast(ctrl, &e, true);
            return;
        }
    };
    let res = if target.is_dir() {
        fs::remove_dir_all(&target)
    } else {
        fs::remove_file(&target)
    };
    if let Err(e) = res {
        push_toast(ctrl, &format!("Delete failed: {e}"), true);
        return;
    }
    {
        let mut g = ctrl.inner.lock().unwrap();
        g.rescan_queue();
    }
    push_state(ctrl);
}

fn handle_clear_folder(ctrl: &AppController, side: &str) {
    let root = {
        let g = ctrl.inner.lock().unwrap();
        if g.busy {
            return;
        }
        side_root(&g, side)
    };
    if side == "output" {
        if let Err(e) = orchestrator::clear_visible_output(&root) {
            push_toast(ctrl, &e, true);
            return;
        }
    } else if let Ok(rd) = fs::read_dir(&root) {
        for e in rd.filter_map(Result::ok) {
            let p = e.path();
            let _ = if p.is_dir() {
                fs::remove_dir_all(&p)
            } else {
                fs::remove_file(&p)
            };
        }
    }
    {
        let mut g = ctrl.inner.lock().unwrap();
        if side == "output" && !g.busy {
            g.results.clear();
            g.std_view = "idle".to_string();
            if g.validate_source == "output" {
                g.audit_report = None;
                g.val_view = "idle".to_string();
            }
        } else if side == "input" && !g.busy && g.validate_source == "input" {
            g.audit_report = None;
            g.val_view = "idle".to_string();
        }
        g.rescan_queue();
    }
    push_state(ctrl);
}

fn handle_request_run(ctrl: Arc<AppController>) {
    let (busy, input_dir, output_dir, mut queue, stages, keep_structure, pre_merge, pre_fix_name, want_resume, lang) = {
        let mut g = ctrl.inner.lock().unwrap();
        if g.busy {
            return;
        }
        let staging = resume::staging_dir(&g.output_dir);
        let scanned = orchestrator::resolve_inputs(&g.input_dir, &[staging]).unwrap_or_default();
        let mut union = g.queue_files.clone();
        for p in scanned {
            if !g.removed_queue.contains(&p) && !union.contains(&p) {
                union.push(p);
            }
        }
        g.queue_files = union.clone();
        (
            g.busy,
            g.input_dir.clone(),
            g.output_dir.clone(),
            union,
            g.selected_stage_nums(),
            g.keep_structure,
            g.pre_merge,
            g.pre_fix_name,
            g.want_resume,
            g.language.clone(),
        )
    };
    let _ = (busy, input_dir);
    queue.retain(|p| p.is_file());
    if queue.is_empty() {
        push_state(&ctrl);
        push_toast(&ctrl, i18n::tr(&lang, "msg_no_files"), true);
        return;
    }

    let rcheck = resume::inspect(
        &output_dir,
        &queue,
        &stages,
        keep_structure,
        pre_merge,
        pre_fix_name,
    );
    let mut resume_prev = want_resume;
    match rcheck {
        ResumeCheck::Resumable {
            done_units,
            total_hint,
        } if !want_resume => {
            let tot = total_hint.max(done_units);
            let pending = tot.saturating_sub(done_units);
            let stages_str = stages
                .iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>()
                .join(", ");
            let text = i18n::tr(&lang, "resume_text")
                .replace("{outdir}", &output_dir.to_string_lossy())
                .replace("{done}", &done_units.to_string())
                .replace("{total}", &tot.to_string())
                .replace("{pending}", &pending.to_string())
                .replace("{stages}", &stages_str);
            push_prompt(
                &ctrl,
                json!({
                    "type": "resume",
                    "title": i18n::tr(&lang, "resume_title"),
                    "text": text,
                }),
            );
            return;
        }
        ResumeCheck::Stray => {
            let text = i18n::tr(&lang, "stray_text")
                .replace("{outdir}", &output_dir.to_string_lossy());
            push_prompt(
                &ctrl,
                json!({
                    "type": "stray",
                    "title": i18n::tr(&lang, "stray_title"),
                    "text": text,
                }),
            );
            return;
        }
        _ => {}
    }
    if matches!(rcheck, ResumeCheck::None) {
        resume_prev = false;
    }

    let existing = orchestrator::inspect_output_entries(&output_dir);
    if !existing.is_empty() && !resume_prev {
        let preview = existing
            .iter()
            .take(6)
            .filter_map(|p| p.file_name().and_then(|s| s.to_str()))
            .collect::<Vec<_>>()
            .join(", ");
        let text = i18n::tr(&lang, "output_clear_text")
            .replace("{outdir}", &output_dir.to_string_lossy())
            .replace("{items}", &preview);
        push_prompt(
            &ctrl,
            json!({
                "type": "outputClear",
                "title": i18n::tr(&lang, "output_clear_title"),
                "text": text,
                "resumePrevious": resume_prev,
            }),
        );
        return;
    }

    start_pipeline_worker(ctrl, resume_prev, false);
}

fn start_pipeline_worker(ctrl: Arc<AppController>, resume_previous: bool, clear_output: bool) {
    let (opts, open_on_finish, zip_multi, lang) = {
        let mut g = ctrl.inner.lock().unwrap();
        if g.busy {
            return;
        }
        if clear_output {
            let _ = orchestrator::clear_visible_output(&g.output_dir);
        }
        let want = g.selected_stage_nums();
        let all_merged = !g.queue_files.is_empty()
            && g.queue_files.iter().all(|f| orchestrator::already_merged(f));
        let est_total = orchestrator::count_pipeline_projects(&g.queue_files).unwrap_or(g.queue_files.len());

        let mut opts = PipelineOptions::new(g.input_dir.clone(), g.output_dir.clone());
        opts.want = want;
        opts.inputs = Some(g.queue_files.clone());
        opts.keep_structure = g.keep_structure;
        opts.resume_previous = resume_previous;
        opts.pre_merge = g.pre_merge;
        opts.pre_fix_name = g.pre_fix_name;

        g.busy = true;
        g.stopping = false;
        g.phase = "running".to_string();
        g.phase_title = i18n::tr(&g.language, "live_phase_starting").to_string();
        g.progress_done = 0;
        g.progress_total = est_total;
        g.progress_markers = 0;
        g.current_project.clear();
        g.current_stage = 0;
        g.live_step_text.clear();
        g.elapsed_secs = 0;
        g.results.clear();
        g.std_view = "running".to_string();
        g.active_view = "running".to_string();
        g.steps = InnerState::default_steps(&g.language, g.pre_fix_name, g.pre_merge, all_merged, true);
        (opts, g.open_on_finish, g.zip_multi, g.language.clone())
    };

    ctrl.cancel_flag.store(false, Ordering::SeqCst);
    push_log_batch(&ctrl, Vec::new(), true);
    if clear_output {
        let msg = i18n::tr(&lang, "output_clear_log")
            .replace("{outdir}", &opts.output_root.to_string_lossy());
        push_log_batch(&ctrl, vec![msg], false);
    }
    push_state(&ctrl);

    let re_engine = Regex::new(r"running\s+(\d+)\s+project\(s\)\s+across\s+(\d+)\s+worker").ok();
    let re_summary = Regex::new(r"\[engine\]\s*summary\s+(.+?)\s*:\s*markers=(\d+)").ok();
    let re_wrote = Regex::new(r"\[engine\]\s*wrote\s+(\S+)").ok();

    std::thread::spawn(move || {
        crashlog::phase("gui run_pipeline start");
        let started = Instant::now();
        let cancel = ctrl.cancel_flag.clone();
        let ctrl_timer = Arc::clone(&ctrl);
        let timer_stop = Arc::new(AtomicBool::new(false));
        let timer_stop2 = Arc::clone(&timer_stop);

        std::thread::spawn(move || {
            while !timer_stop2.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(500));
                if timer_stop2.load(Ordering::Relaxed) {
                    break;
                }
                {
                    let mut g = ctrl_timer.inner.lock().unwrap();
                    if !g.busy {
                        break;
                    }
                    g.elapsed_secs = started.elapsed().as_secs();
                }
                push_state(&ctrl_timer);
            }
        });

        let mut pending_logs: Vec<String> = Vec::new();
        let mut last_flush = Instant::now();

        let mut on_log = |line: &str| {
            pending_logs.push(line.to_string());
            let s = line.trim();

            let mut state_dirty = false;
            {
                let mut g = ctrl.inner.lock().unwrap();
                let l_owned = g.language.clone();
                let l = l_owned.as_str();
                if line.contains("organize --fix-name") {
                    g.phase_title = i18n::tr(l, "live_phase_fix").to_string();
                    if !g.steps.is_empty() && g.steps[0].status != "off" {
                        g.steps[0].status = "running".to_string();
                    }
                    state_dirty = true;
                } else if let Some(rest) = s.strip_prefix("[*] Checking ") {
                    let p = rest.trim();
                    let base = Path::new(p)
                        .file_name()
                        .and_then(|x| x.to_str())
                        .unwrap_or(p);
                    g.live_step_text = base.to_string();
                    state_dirty = true;
                } else if let Some(rest) = s.strip_prefix("[fix-name] ") {
                    g.live_step_text = rest.trim().to_string();
                    state_dirty = true;
                } else if line.contains("merge_and_normalize_folders") {
                    g.phase_title = i18n::tr(l, "live_phase_merge").to_string();
                    if g.steps.len() >= 2 {
                        if g.steps[0].status != "off" {
                            g.steps[0].status = "done".to_string();
                        }
                        if g.steps[1].status != "off" && g.steps[1].status != "direct" {
                            g.steps[1].status = "running".to_string();
                        }
                    }
                    state_dirty = true;
                } else if let Some(rest) = s.strip_prefix("[*] Processing ") {
                    let trimmed = rest.trim();
                    let p = trimmed.strip_suffix("...").unwrap_or(trimmed).trim();
                    let base = Path::new(p)
                        .file_name()
                        .and_then(|x| x.to_str())
                        .unwrap_or(p);
                    g.live_step_text = base.to_string();
                    state_dirty = true;
                } else if line.starts_with("pre-stage : merged ->") {
                    if g.steps.len() >= 2 && g.steps[1].status != "off" && g.steps[1].status != "direct" {
                        g.steps[1].status = "done".to_string();
                        g.steps[1].detail = i18n::tr(l, "live_step_merged").to_string();
                    }
                    state_dirty = true;
                } else if line.starts_with("[engine] source") || s.starts_with("[engine] doc.kml :") {
                    g.phase_title = i18n::tr(l, "live_phase_parse").to_string();
                    if g.steps.len() >= 3 {
                        if g.steps[0].status == "running" || g.steps[0].status == "pending" {
                            g.steps[0].status = "done".to_string();
                        }
                        if g.steps[1].status == "running" || g.steps[1].status == "pending" {
                            g.steps[1].status = "done".to_string();
                        }
                        g.steps[2].status = "running".to_string();
                    }
                    if s.starts_with("[engine] doc.kml :") {
                        g.live_step_text = s.strip_prefix("[engine]").unwrap_or(s).trim().to_string();
                    }
                    state_dirty = true;
                } else if let Some(ref re) = re_engine
                    && let Some(cap) = re.captures(line)
                {
                    let np = cap[1].parse::<usize>().unwrap_or(0);
                    let nw = &cap[2];
                    if np > 0 {
                        g.progress_total = np;
                    }
                    g.phase_title = i18n::tr(l, "live_phase_run_workers").replace("{workers}", nw);
                    if g.steps.len() >= 4 {
                        g.steps[2].status = "done".to_string();
                        g.steps[2].detail = i18n::tr(l, "live_step_workers")
                            .replace("{projects}", &cap[1])
                            .replace("{workers}", nw);
                        g.steps[3].status = "running".to_string();
                    }
                    state_dirty = true;
                } else if let Some(ref re) = re_summary
                    && let Some(cap) = re.captures(s)
                {
                    if let Ok(m) = cap[2].parse::<usize>() {
                        g.progress_markers += m;
                        state_dirty = true;
                    }
                } else if let Some(ref re) = re_wrote
                    && let Some(cap) = re.captures(s)
                {
                    g.live_step_text = cap[1].to_string();
                    state_dirty = true;
                } else if let Some(proj) = s.strip_prefix("== ") {
                    let proj_name = proj.trim().to_string();
                    g.current_project = proj_name.clone();
                    g.live_step_text = proj_name;
                    g.progress_done = (g.progress_done + 1).min(g.progress_total.max(g.progress_done + 1));
                    g.phase_title = i18n::tr(l, "progress_at")
                        .replace("{project}", &g.current_project)
                        .replace("{n}", &g.progress_done.to_string())
                        .replace("{total}", &g.progress_total.max(1).to_string());
                    state_dirty = true;
                } else if line.starts_with("projects  :") {
                    g.phase_title = i18n::tr(l, "live_phase_layout").to_string();
                    state_dirty = true;
                }
            }

            if pending_logs.len() >= 12 || last_flush.elapsed() >= Duration::from_millis(80) {
                let batch = std::mem::take(&mut pending_logs);
                push_log_batch(&ctrl, batch, false);
                last_flush = Instant::now();
            }
            if state_dirty {
                push_state(&ctrl);
            }
        };

        let ctrl_stage = Arc::clone(&ctrl);
        let mut on_stage = |s: u8| {
            {
                let mut g = ctrl_stage.inner.lock().unwrap();
                g.current_stage = s;
            }
            push_state(&ctrl_stage);
        };
        let res = orchestrator::run_pipeline(&opts, Some(&cancel), &mut on_log, &mut on_stage);
        timer_stop.store(true, Ordering::SeqCst);

        if !pending_logs.is_empty() {
            push_log_batch(&ctrl, pending_logs, false);
        }

        let elapsed = started.elapsed().as_secs();
        let mut auto_zip_msg: Option<String> = None;

        match res {
            Ok(mut ok_res) => {
                let has_summaries = !ok_res.summaries.is_empty();
                if zip_multi && ok_res.projects.len() > 1 {
                    let zip_path = opts
                        .output_root
                        .join(format!("GeoFlow_Output_{}proj.zip", ok_res.projects.len()));
                    if zip_output_dir(&opts.output_root, &zip_path).is_ok() {
                        auto_zip_msg = Some(
                            i18n::tr(&lang, "finished_zip")
                                .replace("{path}", &zip_path.to_string_lossy()),
                        );
                    }
                }
                {
                    let mut g = ctrl.inner.lock().unwrap();
                    g.busy = false;
                    g.stopping = false;
                    g.want_resume = false;
                    g.elapsed_secs = elapsed;
                    g.phase = "done".to_string();
                    g.phase_title = i18n::tr(&g.language, "state_done").to_string();
                    g.progress_done = g.progress_total.max(ok_res.projects.len());
                    g.progress_markers = ok_res.summaries.iter().map(|s| s.markers).sum();
                    if g.steps.len() >= 4 {
                        g.steps[3].status = "done".to_string();
                    }
                    ok_res.summaries.sort_by(|a, b| a.project.cmp(&b.project));
                    g.results = ok_res.summaries;
                    g.std_view = if g.results.is_empty() {
                        "idle".to_string()
                    } else {
                        "results".to_string()
                    };
                    g.active_view = g.std_view.clone();
                    g.rescan_queue();
                }
                push_state(&ctrl);
                let _ = has_summaries;
                if let Some(msg) = auto_zip_msg {
                    push_toast(&ctrl, &msg, false);
                }
                if open_on_finish {
                    let _ = std::process::Command::new("xdg-open")
                        .arg(&opts.output_root)
                        .spawn();
                }
            }
            Err(err) => {
                let cancelled = err == "cancelled by user";
                {
                    let mut g = ctrl.inner.lock().unwrap();
                    g.busy = false;
                    g.stopping = false;
                    g.elapsed_secs = elapsed;
                    g.phase = if cancelled { "idle" } else { "error" }.to_string();
                    g.phase_title = if cancelled {
                        i18n::tr(&g.language, "state_idle").to_string()
                    } else {
                        err.clone()
                    };
                    g.std_view = "idle".to_string();
                    g.active_view = "idle".to_string();
                    g.rescan_queue();
                }
                push_log_batch(&ctrl, vec![format!("ERROR: {err}")], false);
                push_state(&ctrl);
                if !cancelled {
                    push_toast(&ctrl, &err, true);
                }
            }
        }
    });
}

fn handle_start_audit(ctrl: Arc<AppController>) {
    let (input_dir, output_dir, validate_source, auto_fix_all, keep_structure, open_on_finish, zip_multi, lang, metadata_table) = {
        let mut g = ctrl.inner.lock().unwrap();
        if g.busy || g.audit_running || g.fix_all_running {
            return;
        }
        g.rescan_queue();
        (
            g.input_dir.clone(),
            g.output_dir.clone(),
            g.validate_source.clone(),
            g.auto_fix_all,
            g.keep_structure,
            g.open_on_finish,
            g.zip_multi,
            g.language.clone(),
            g.metadata_table.clone(),
        )
    };

    let target_dir = if validate_source == "output" {
        output_dir.clone()
    } else {
        input_dir.clone()
    };
    let files = if validate_source == "input" && !ctrl.inner.lock().unwrap().queue_files.is_empty() {
        ctrl.inner.lock().unwrap().queue_files.clone()
    } else {
        crate::task8_audit::collect_kmz_files(&target_dir)
    };

    if files.is_empty() {
        let msg_key = if validate_source == "output" {
            "val_empty_output_title"
        } else {
            "val_empty_input_title"
        };
        push_toast(&ctrl, i18n::tr(&lang, msg_key), true);
        push_state(&ctrl);
        return;
    }

    {
        let mut g = ctrl.inner.lock().unwrap();
        g.busy = true;
        g.audit_running = true;
        g.stopping = false;
        g.phase = "running".to_string();
        g.phase_title = i18n::tr(&g.language, "val_live_phase_audit").to_string();
        g.progress_done = 0;
        g.progress_total = files.len();
        g.progress_markers = 0;
        g.current_project.clear();
        g.live_step_text.clear();
        g.elapsed_secs = 0;
        g.val_current_stage = 1;
        g.val_view = "running".to_string();
        g.val_steps = InnerState::default_val_steps(&g.language, auto_fix_all, true);
        if !g.val_steps.is_empty() {
            g.val_steps[0].status = "done".to_string();
            g.val_steps[0].detail = format!("{}", files.len());
        }
        if g.val_steps.len() >= 2 {
            g.val_steps[1].status = "running".to_string();
        }
        g.val_current_stage = 2;
    }

    ctrl.cancel_flag.store(false, Ordering::SeqCst);
    push_log_batch(
        &ctrl,
        vec![format!(
            "[validate] source={} files={} auto_fix_all={}",
            target_dir.display(),
            files.len(),
            auto_fix_all
        )],
        true,
    );
    push_toast(&ctrl, i18n::tr(&lang, "audit_toast_started"), false);
    push_state(&ctrl);

    let ctrl_worker = Arc::clone(&ctrl);
    std::thread::spawn(move || {
        let started = Instant::now();
        let timer_stop = Arc::new(AtomicBool::new(false));
        let timer_stop2 = Arc::clone(&timer_stop);
        let ctrl_timer = Arc::clone(&ctrl_worker);

        std::thread::spawn(move || {
            while !timer_stop2.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(500));
                if timer_stop2.load(Ordering::Relaxed) {
                    break;
                }
                {
                    let mut g = ctrl_timer.inner.lock().unwrap();
                    if !g.busy {
                        break;
                    }
                    g.elapsed_secs = started.elapsed().as_secs();
                }
                push_state(&ctrl_timer);
            }
        });

        let ctrl_progress = Arc::clone(&ctrl_worker);
        let on_prog = move |done: usize, total: usize, fname: &str| {
            {
                let mut g = ctrl_progress.inner.lock().unwrap();
                g.progress_done = done;
                g.progress_total = total;
                g.current_project = fname.to_string();
                g.live_step_text = fname.to_string();
                g.phase_title = i18n::tr(&g.language, "progress_at")
                    .replace("{project}", fname)
                    .replace("{n}", &done.to_string())
                    .replace("{total}", &total.to_string());
            }
            push_log_batch(
                &ctrl_progress,
                vec![format!("[validate] ({done}/{total}) {fname}")],
                false,
            );
        };

        let audit_res = crate::task8_audit::run_batch_audit(
            &files,
            Some(&ctrl_worker.cancel_flag),
            Some(&on_prog),
        );

        let mut final_res = audit_res;
        if let Ok(ref mut rep) = final_res {
            {
                let mut g = ctrl_worker.inner.lock().unwrap();
                if g.val_steps.len() >= 2 {
                    g.val_steps[1].status = "done".to_string();
                    g.val_steps[1].detail = format!(
                        "{} OK · {} Inv",
                        rep.valid_count, rep.invalid_count
                    );
                }
            }
            push_state(&ctrl_worker);

            if auto_fix_all
                && rep.invalid_count > 0
                && !ctrl_worker.cancel_flag.load(Ordering::SeqCst)
            {
                {
                    let mut g = ctrl_worker.inner.lock().unwrap();
                    g.fix_all_running = true;
                    g.val_current_stage = 3;
                    g.progress_done = 0;
                    g.progress_total = rep.invalid_count;
                    g.phase_title = i18n::tr(&g.language, "val_live_phase_fix").to_string();
                    if g.val_steps.len() >= 3 {
                        g.val_steps[2].status = "running".to_string();
                    }
                }
                push_log_batch(
                    &ctrl_worker,
                    vec![format!(
                        "[fix-all] running automatic Fix All on {} invalid file(s)...",
                        rep.invalid_count
                    )],
                    false,
                );
                push_state(&ctrl_worker);

                if validate_source == "input" {
                    let _ = orchestrator::clear_visible_output(&output_dir);
                }

                let route = crate::task8_audit::FixRouteOptions {
                    input_root: Some(input_dir.clone()),
                    output_root: Some(output_dir.clone()),
                    keep_structure,
                    metadata: metadata_table.clone(),
                };
                let ctrl_fix_prog = Arc::clone(&ctrl_worker);
                let on_fix = move |done: usize, total: usize, fname: &str| {
                    {
                        let mut g = ctrl_fix_prog.inner.lock().unwrap();
                        g.progress_done = done;
                        g.progress_total = total;
                        g.current_project = fname.to_string();
                        g.live_step_text = fname.to_string();
                    }
                    push_log_batch(
                        &ctrl_fix_prog,
                        vec![format!("[fix-all] ({done}/{total}) {fname}")],
                        false,
                    );
                };
                if let Ok(fixed_rep) = crate::task8_audit::run_batch_fix_all_routed(
                    rep,
                    Some(&route),
                    Some(&ctrl_worker.cancel_flag),
                    Some(&on_fix),
                ) {
                    *rep = fixed_rep;
                }
                {
                    let mut g = ctrl_worker.inner.lock().unwrap();
                    g.fix_all_running = false;
                    if g.val_steps.len() >= 3 {
                        g.val_steps[2].status = "done".to_string();
                        g.val_steps[2].detail = format!("{} fixed", rep.fixed_count);
                    }
                }
            }
        }

        timer_stop.store(true, Ordering::SeqCst);
        let elapsed = started.elapsed().as_secs();

        match final_res {
            Ok(rep) => {
                {
                    let mut g = ctrl_worker.inner.lock().unwrap();
                    g.val_current_stage = 4;
                    if g.val_steps.len() >= 4 {
                        g.val_steps[3].status = "running".to_string();
                    }
                }
                let report_path = output_dir.join("VERDICT_REPORT.md");
                let _ = crate::task8_audit::export_verdict_report_markdown(&rep, &report_path);
                push_log_batch(
                    &ctrl_worker,
                    vec![format!(
                        "[validate] done: {} -> {}",
                        rep.summary_text,
                        report_path.display()
                    )],
                    false,
                );

                if auto_fix_all && zip_multi && rep.total_files > 1 {
                    let zip_path = output_dir.join(format!("GeoFlow_Validated_{}files.zip", rep.total_files));
                    let _ = zip_output_dir(&output_dir, &zip_path);
                }

                let toast_msg = i18n::tr(&lang, "audit_toast_done")
                    .replace("{valid}", &rep.valid_count.to_string())
                    .replace("{invalid}", &rep.invalid_count.to_string())
                    .replace("{require}", &rep.require_update_count.to_string());
                {
                    let mut g = ctrl_worker.inner.lock().unwrap();
                    g.busy = false;
                    g.audit_running = false;
                    g.fix_all_running = false;
                    g.stopping = false;
                    g.elapsed_secs = elapsed;
                    g.phase = "done".to_string();
                    g.phase_title = i18n::tr(&g.language, "state_done").to_string();
                    if g.val_steps.len() >= 4 {
                        g.val_steps[3].status = "done".to_string();
                    }
                    g.audit_report = Some(rep);
                    g.val_view = "results".to_string();
                }
                push_toast(&ctrl_worker, &toast_msg, false);
                push_state(&ctrl_worker);

                if open_on_finish {
                    let _ = std::process::Command::new("xdg-open")
                        .arg(&output_dir)
                        .spawn();
                }
            }
            Err(err) => {
                {
                    let mut g = ctrl_worker.inner.lock().unwrap();
                    g.busy = false;
                    g.audit_running = false;
                    g.fix_all_running = false;
                    g.stopping = false;
                    g.elapsed_secs = elapsed;
                    g.phase = "error".to_string();
                    g.phase_title = err.clone();
                    g.val_view = "idle".to_string();
                }
                push_log_batch(&ctrl_worker, vec![format!("ERROR: {err}")], false);
                push_toast(&ctrl_worker, &err, true);
                push_state(&ctrl_worker);
            }
        }
    });
}

fn handle_run_fix_all(ctrl: Arc<AppController>) {
    let (current_report, input_dir, output_dir, keep_structure, lang, metadata_table) = {
        let mut g = ctrl.inner.lock().unwrap();
        if g.busy || g.audit_running || g.fix_all_running {
            return;
        }
        let rep = match g.audit_report.clone() {
            Some(r) => r,
            None => return,
        };
        if rep.invalid_count == 0 {
            return;
        }
        g.busy = true;
        g.fix_all_running = true;
        g.stopping = false;
        g.phase = "running".to_string();
        g.phase_title = i18n::tr(&g.language, "val_live_phase_fix").to_string();
        g.val_current_stage = 3;
        g.progress_done = 0;
        g.progress_total = rep.invalid_count;
        g.val_view = "running".to_string();
        g.val_steps = InnerState::default_val_steps(&g.language, true, true);
        if g.val_steps.len() >= 3 {
            g.val_steps[0].status = "done".to_string();
            g.val_steps[1].status = "done".to_string();
            g.val_steps[2].status = "running".to_string();
        }
        (
            rep,
            g.input_dir.clone(),
            g.output_dir.clone(),
            g.keep_structure,
            g.language.clone(),
            g.metadata_table.clone(),
        )
    };

    ctrl.cancel_flag.store(false, Ordering::SeqCst);
    let toast_start = i18n::tr(&lang, "fix_toast_started")
        .replace("{n}", &current_report.invalid_count.to_string());
    push_toast(&ctrl, &toast_start, false);
    push_state(&ctrl);

    let ctrl_worker = Arc::clone(&ctrl);
    std::thread::spawn(move || {
        let started = Instant::now();
        let abs_in = fs::canonicalize(&input_dir).unwrap_or_else(|_| input_dir.clone());
        let any_from_input = current_report.items.iter().any(|it| {
            let p = Path::new(&it.path);
            let abs_p = fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
            abs_p.starts_with(&abs_in)
        });
        if any_from_input {
            let _ = orchestrator::clear_visible_output(&output_dir);
        }
        let route = crate::task8_audit::FixRouteOptions {
            input_root: Some(input_dir),
            output_root: Some(output_dir.clone()),
            keep_structure,
            metadata: metadata_table,
        };

        let ctrl_progress = Arc::clone(&ctrl_worker);
        let last_push = Arc::new(Mutex::new(Instant::now()));
        let on_prog = move |done: usize, total: usize, fname: &str| {
            {
                let mut g = ctrl_progress.inner.lock().unwrap();
                g.progress_done = done;
                g.progress_total = total;
                g.current_project = fname.to_string();
                g.live_step_text = fname.to_string();
                g.phase_title = i18n::tr(&g.language, "progress_at")
                    .replace("{project}", fname)
                    .replace("{n}", &done.to_string())
                    .replace("{total}", &total.to_string());
                g.elapsed_secs = started.elapsed().as_secs();
            }
            push_log_batch(
                &ctrl_progress,
                vec![format!("[fix-all] ({done}/{total}) {fname}")],
                false,
            );
            let should_push = {
                let mut lp = last_push.lock().unwrap();
                if done >= total || lp.elapsed() >= Duration::from_millis(450) {
                    *lp = Instant::now();
                    true
                } else {
                    false
                }
            };
            if should_push {
                push_state(&ctrl_progress);
            }
        };

        match crate::task8_audit::run_batch_fix_all_routed(
            &current_report,
            Some(&route),
            Some(&ctrl_worker.cancel_flag),
            Some(&on_prog),
        ) {
            Ok(new_rep) => {
                let report_path = output_dir.join("VERDICT_REPORT.md");
                let _ = crate::task8_audit::export_verdict_report_markdown(&new_rep, &report_path);
                let toast_msg = i18n::tr(&lang, "fix_toast_done")
                    .replace("{fixed}", &new_rep.fixed_count.to_string());
                {
                    let mut g = ctrl_worker.inner.lock().unwrap();
                    g.busy = false;
                    g.fix_all_running = false;
                    g.stopping = false;
                    g.elapsed_secs = started.elapsed().as_secs();
                    g.phase = "done".to_string();
                    g.phase_title = i18n::tr(&g.language, "state_done").to_string();
                    g.val_current_stage = 4;
                    if g.val_steps.len() >= 4 {
                        g.val_steps[2].status = "done".to_string();
                        g.val_steps[3].status = "done".to_string();
                    }
                    g.audit_report = Some(new_rep);
                    g.val_view = "results".to_string();
                }
                push_toast(&ctrl_worker, &toast_msg, false);
                push_state(&ctrl_worker);
            }
            Err(err) => {
                {
                    let mut g = ctrl_worker.inner.lock().unwrap();
                    g.busy = false;
                    g.fix_all_running = false;
                    g.stopping = false;
                    g.phase = "error".to_string();
                    g.phase_title = err.clone();
                    g.val_view = "results".to_string();
                }
                push_toast(&ctrl_worker, &err, true);
                push_state(&ctrl_worker);
            }
        }
    });
}

fn handle_run_fix_single(ctrl: Arc<AppController>, target_path: String) {
    if target_path.is_empty() {
        return;
    }
    let (current_report, input_dir, output_dir, keep_structure, lang, metadata_table) = {
        let mut g = ctrl.inner.lock().unwrap();
        if g.busy || g.audit_running || g.fix_all_running {
            return;
        }
        let Some(rep) = g.audit_report.clone() else {
            return;
        };
        g.fix_all_running = true;
        (
            rep,
            g.input_dir.clone(),
            g.output_dir.clone(),
            g.keep_structure,
            g.language.clone(),
            g.metadata_table.clone(),
        )
    };
    push_state(&ctrl);

    let ctrl_worker = Arc::clone(&ctrl);
    std::thread::spawn(move || {
        let route = crate::task8_audit::FixRouteOptions {
            input_root: Some(input_dir),
            output_root: Some(output_dir.clone()),
            keep_structure,
            metadata: metadata_table,
        };
        match crate::task8_audit::run_single_item_fix(&current_report, &target_path, Some(&route)) {
            Ok((new_rep, fixed_item)) => {
                let report_path = output_dir.join("VERDICT_REPORT.md");
                let _ = crate::task8_audit::export_verdict_report_markdown(&new_rep, &report_path);
                let prev_blk = fixed_item.previous_blocking.unwrap_or(fixed_item.blocking_count);
                let toast_msg = i18n::tr(&lang, "single_fix_toast_done")
                    .replace("{name}", &fixed_item.filename)
                    .replace("{prev}", &prev_blk.to_string())
                    .replace("{now}", &fixed_item.blocking_count.to_string());
                {
                    let mut g = ctrl_worker.inner.lock().unwrap();
                    g.fix_all_running = false;
                    g.audit_report = Some(new_rep);
                }
                push_log_batch(
                    &ctrl_worker,
                    vec![format!(
                        "[fix-single] {} -> {} ({prev_blk} -> {} blockers)",
                        fixed_item.filename, fixed_item.verdict_label, fixed_item.blocking_count
                    )],
                    false,
                );
                push_toast(&ctrl_worker, &toast_msg, false);
                push_state(&ctrl_worker);
            }
            Err(err) => {
                {
                    let mut g = ctrl_worker.inner.lock().unwrap();
                    g.fix_all_running = false;
                }
                push_toast(&ctrl_worker, &err, true);
                push_state(&ctrl_worker);
            }
        }
    });
}

extern "C" fn on_ready(
    ctx: *mut c_void,
    bridge: *mut c_void,
    theme_ptr: *const c_char,
    lang_ptr: *const c_char,
) {
    if ctx.is_null() {
        return;
    }
    // SAFETY: ctx points to Arc::into_raw(AppController) kept alive for geoflow_qt_run_app.
    let ctrl = unsafe { &*(ctx as *const AppController) };
    let init_theme = if theme_ptr.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(theme_ptr) }.to_string_lossy().into_owned()
    };
    let init_lang = if lang_ptr.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(lang_ptr) }.to_string_lossy().into_owned()
    };

    {
        let mut g = ctrl.inner.lock().unwrap();
        g.bridge_ptr = bridge as usize;
        g.apply_initial_theme_lang(&init_theme, &init_lang);
    }

    if ctrl.smoke_test {
        {
            let mut g = ctrl.inner.lock().unwrap();
            g.perform_initial_scan();
        }
        push_state(ctrl);
        return;
    }

    push_state_fast(ctrl);

    let ctrl_arc = unsafe {
        Arc::increment_strong_count(ctx as *const AppController);
        Arc::from_raw(ctx as *const AppController)
    };
    std::thread::spawn(move || {
        let (input_dir, output_dir) = {
            let g = ctrl_arc.inner.lock().unwrap();
            (g.input_dir.clone(), g.output_dir.clone())
        };
        let staging = resume::staging_dir(&output_dir);
        let scanned = orchestrator::resolve_inputs(&input_dir, &[staging]).unwrap_or_default();
        let force_idle = std::env::var("GEOFLOW_SCREENSHOT_VIEW").as_deref() == Ok("idle");
        let existing_summaries =
            if !force_idle && !orchestrator::inspect_output_entries(&output_dir).is_empty() {
                let mut s = load_existing_summaries(&output_dir);
                s.sort_by(|a, b| a.project.cmp(&b.project));
                s
            } else {
                Vec::new()
            };

        {
            let mut g = ctrl_arc.inner.lock().unwrap();
            g.removed_queue.retain(|p| p.is_file());
            g.queue_files = scanned
                .into_iter()
                .filter(|p| !g.removed_queue.contains(p))
                .collect();
            if !g.busy && g.results.is_empty() && !existing_summaries.is_empty() {
                g.results = existing_summaries;
                if g.std_view == "idle" {
                    g.std_view = "results".to_string();
                    g.active_view = "results".to_string();
                }
            }
        }
        push_state(&ctrl_arc);
    });
}

extern "C" fn on_dispatch(ctx: *mut c_void, cmd_ptr: *const c_char, args_ptr: *const c_char) {
    if ctx.is_null() || cmd_ptr.is_null() {
        return;
    }
    // SAFETY: ctx lives throughout geoflow_qt_run_app; C strings are NUL-terminated UTF-8.
    let ctrl_ref = unsafe { &*(ctx as *const AppController) };
    let cmd = unsafe { CStr::from_ptr(cmd_ptr) }.to_string_lossy().into_owned();
    let args_str = if args_ptr.is_null() {
        "{}".to_string()
    } else {
        unsafe { CStr::from_ptr(args_ptr) }.to_string_lossy().into_owned()
    };
    let args: Value = serde_json::from_str(&args_str).unwrap_or_else(|_| json!({}));

    // Increment refcount temporarily for worker spawns without taking ownership from main.
    let ctrl_arc = unsafe {
        Arc::increment_strong_count(ctx as *const AppController);
        Arc::from_raw(ctx as *const AppController)
    };

    match cmd.as_str() {
        "init" => {
            {
                let mut g = ctrl_ref.inner.lock().unwrap();
                if let Some(t) = args.get("theme").and_then(|v| v.as_str())
                    && matches!(t, "dark" | "light")
                {
                    g.theme = t.to_string();
                }
                if let Some(l) = args.get("language").and_then(|v| v.as_str())
                    && matches!(l, "en" | "id")
                {
                    g.language = l.to_string();
                    if !g.busy && g.phase == "idle" {
                        g.phase_title = i18n::tr(&g.language, "state_idle").to_string();
                    }
                }
                if let Ok(t) = std::env::var("GEOFLOW_SCREENSHOT_THEME")
                    && matches!(t.as_str(), "dark" | "light")
                {
                    g.theme = t;
                }
                if let Ok(v) = std::env::var("GEOFLOW_SCREENSHOT_VIEW") {
                    if v == "idle" {
                        g.active_view = "idle".to_string();
                    } else if v == "results" {
                        if g.results.is_empty()
                            && !orchestrator::inspect_output_entries(&g.output_dir).is_empty()
                        {
                            let mut existing_summaries = load_existing_summaries(&g.output_dir);
                            existing_summaries.sort_by(|a, b| a.project.cmp(&b.project));
                            g.results = existing_summaries;
                        }
                        g.active_view = "results".to_string();
                    }
                }
                g.rescan_queue();
            }
            push_state(ctrl_ref);
        }
        "scan" => {
            let lang = {
                let mut g = ctrl_ref.inner.lock().unwrap();
                g.removed_queue.clear();
                g.rescan_queue();
                (g.language.clone(), g.queue_files.len())
            };
            push_state(ctrl_ref);
            let msg = i18n::tr(&lang.0, "scan_result").replace("{n}", &lang.1.to_string());
            push_toast(ctrl_ref, &msg, false);
        }
        "setFilter" => {
            let side = args.get("side").and_then(|v| v.as_str()).unwrap_or("input");
            let txt = args.get("text").and_then(|v| v.as_str()).unwrap_or("");
            {
                let mut g = ctrl_ref.inner.lock().unwrap();
                if side == "output" {
                    g.output_filter = txt.to_string();
                } else {
                    g.input_filter = txt.to_string();
                }
            }
            push_state(ctrl_ref);
        }
        "toggleExpand" => {
            let side = args.get("side").and_then(|v| v.as_str()).unwrap_or("input");
            let rel = args.get("relPath").and_then(|v| v.as_str()).unwrap_or("");
            if !rel.is_empty() {
                let mut g = ctrl_ref.inner.lock().unwrap();
                let set = if side == "output" {
                    &mut g.output_expanded
                } else {
                    &mut g.input_expanded
                };
                if !set.remove(rel) {
                    set.insert(rel.to_string());
                }
            }
            push_state(ctrl_ref);
        }
        "expandAll" => {
            let side = args.get("side").and_then(|v| v.as_str()).unwrap_or("input");
            {
                let mut g = ctrl_ref.inner.lock().unwrap();
                if side == "output" {
                    g.output_expanded = collect_all_folder_rels(&g.output_dir, true);
                } else {
                    g.input_expanded = collect_all_folder_rels(&g.input_dir, false);
                }
            }
            push_state(ctrl_ref);
        }
        "collapseAll" => {
            let side = args.get("side").and_then(|v| v.as_str()).unwrap_or("input");
            {
                let mut g = ctrl_ref.inner.lock().unwrap();
                if side == "output" {
                    g.output_expanded.clear();
                } else {
                    g.input_expanded.clear();
                }
            }
            push_state(ctrl_ref);
        }
        "addDroppedPaths" | "addFiles" => {
            let paths: Vec<String> = args
                .get("paths")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            handle_add_paths(ctrl_ref, &paths);
        }
        "removeFromQueue" => {
            if let Some(p) = args.get("path").and_then(|v| v.as_str()) {
                let mut g = ctrl_ref.inner.lock().unwrap();
                g.removed_queue.insert(PathBuf::from(p));
                g.rescan_queue();
            }
            push_state(ctrl_ref);
        }
        "renameEntry" => {
            let side = args.get("side").and_then(|v| v.as_str()).unwrap_or("input");
            let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
            let name = args.get("newName").and_then(|v| v.as_str()).unwrap_or("");
            handle_rename(ctrl_ref, side, path, name);
        }
        "moveEntry" => {
            let side = args.get("side").and_then(|v| v.as_str()).unwrap_or("input");
            let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
            let dst = args
                .get("targetFolder")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            handle_move(ctrl_ref, side, path, dst);
        }
        "deleteEntry" => {
            let side = args.get("side").and_then(|v| v.as_str()).unwrap_or("input");
            let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
            handle_delete(ctrl_ref, side, path);
        }
        "clearFolder" => {
            let side = args.get("side").and_then(|v| v.as_str()).unwrap_or("input");
            handle_clear_folder(ctrl_ref, side);
        }
        "toggleStage" => {
            if let Some(st) = args.get("stage").and_then(|v| v.as_u64())
                && (1..=4).contains(&st)
            {
                let idx = (st - 1) as usize;
                let lang = {
                    let mut g = ctrl_ref.inner.lock().unwrap();
                    let next = !g.stages[idx];
                    let active_cnt = g.stages.iter().filter(|&&b| b).count();
                    if !next && active_cnt <= 1 {
                        g.stage_blocked_count += 1;
                        g.stage_blocked_stage = st as u8;
                        Some(g.language.clone())
                    } else {
                        g.stages[idx] = next;
                        None
                    }
                };
                if let Some(l) = lang {
                    push_toast(ctrl_ref, i18n::tr(&l, "stage_min_one"), true);
                }
                push_state(ctrl_ref);
            }
        }
        "selectAllStages" => {
            {
                let mut g = ctrl_ref.inner.lock().unwrap();
                g.stages = [true, true, true, true];
            }
            push_state(ctrl_ref);
        }
        "setOption" => {
            let key = args.get("key").and_then(|v| v.as_str()).unwrap_or("");
            let val = args.get("value").and_then(|v| v.as_bool()).unwrap_or(false);
            {
                let mut g = ctrl_ref.inner.lock().unwrap();
                match key {
                    "keepStructure" => g.keep_structure = val,
                    "preFixName" => g.pre_fix_name = val,
                    "preMerge" => g.pre_merge = val,
                    "openOnFinish" => g.open_on_finish = val,
                    "zipMulti" => g.zip_multi = val,
                    "wantResume" => g.want_resume = val,
                    "autoFixAll" => {
                        g.auto_fix_all = val;
                        g.val_steps = InnerState::default_val_steps(&g.language, g.auto_fix_all, g.busy);
                    }
                    _ => {}
                }
            }
            push_state(ctrl_ref);
        }
        "setMode" => {
            if let Some(m) = args.get("mode").and_then(|v| v.as_str())
                && matches!(m, "standardize" | "validate")
            {
                let mut g = ctrl_ref.inner.lock().unwrap();
                if !g.busy {
                    g.app_mode = m.to_string();
                    if m == "validate"
                        && !collect_output_kmz_files(&g.output_dir).is_empty()
                    {
                        g.validate_source = "output".to_string();
                    }
                }
            }
            push_state(ctrl_ref);
        }
        "setValidateSource" => {
            if let Some(src) = args.get("source").and_then(|v| v.as_str())
                && matches!(src, "input" | "output")
            {
                let mut g = ctrl_ref.inner.lock().unwrap();
                if !g.busy {
                    g.validate_source = src.to_string();
                }
            }
            push_state(ctrl_ref);
        }
        "toggleValStage" => {
            if let Some(st) = args.get("stage").and_then(|v| v.as_u64())
                && (1..=4).contains(&st)
            {
                let lang_opt = {
                    let mut g = ctrl_ref.inner.lock().unwrap();
                    if st == 3 {
                        g.auto_fix_all = !g.auto_fix_all;
                        g.val_steps = InnerState::default_val_steps(&g.language, g.auto_fix_all, g.busy);
                        None
                    } else {
                        g.stage_blocked_count += 1;
                        g.stage_blocked_stage = st as u8;
                        Some(g.language.clone())
                    }
                };
                if let Some(l) = lang_opt {
                    push_toast(ctrl_ref, i18n::tr(&l, "val_stage_locked"), false);
                }
                push_state(ctrl_ref);
            }
        }
        "setTheme" => {
            if let Some(t) = args.get("theme").and_then(|v| v.as_str())
                && matches!(t, "dark" | "light")
            {
                let mut g = ctrl_ref.inner.lock().unwrap();
                g.theme = t.to_string();
            }
            push_state(ctrl_ref);
        }
        "setLanguage" => {
            if let Some(l) = args.get("language").and_then(|v| v.as_str())
                && matches!(l, "en" | "id")
            {
                let mut g = ctrl_ref.inner.lock().unwrap();
                g.language = l.to_string();
                if !g.busy && g.phase == "idle" {
                    g.phase_title = i18n::tr(&g.language, "state_idle").to_string();
                }
            }
            push_state(ctrl_ref);
        }
        "discardResume" => {
            {
                let mut g = ctrl_ref.inner.lock().unwrap();
                let staging = resume::staging_dir(&g.output_dir);
                if staging.exists() {
                    let _ = fs::remove_dir_all(&staging);
                }
                g.want_resume = false;
            }
            push_state(ctrl_ref);
        }
        "requestRun" => {
            handle_request_run(Arc::clone(&ctrl_arc));
        }
        "confirmRun" => {
            let res_prev = args
                .get("resumePrevious")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let clear_out = args
                .get("clearOutput")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            start_pipeline_worker(Arc::clone(&ctrl_arc), res_prev, clear_out);
        }
        "stopPipeline" => {
            ctrl_ref.cancel_flag.store(true, Ordering::SeqCst);
            {
                let mut g = ctrl_ref.inner.lock().unwrap();
                if g.busy {
                    g.stopping = true;
                    g.phase = "stopping".to_string();
                    g.phase_title = i18n::tr(&g.language, "stopping_status").to_string();
                }
            }
            push_state(ctrl_ref);
        }
        "clearLog" => {
            push_log_batch(ctrl_ref, Vec::new(), true);
            push_state(ctrl_ref);
        }
        "exportCsv" => {
            if let Some(dest) = args.get("dest").and_then(|v| v.as_str())
                && !dest.is_empty()
            {
                let (results, lang) = {
                    let g = ctrl_ref.inner.lock().unwrap();
                    (g.results.clone(), g.language.clone())
                };
                match write_csv_results(Path::new(dest), &results) {
                    Ok(()) => {
                        let msg = i18n::tr(&lang, "save_msg").replace("{path}", dest);
                        push_toast(ctrl_ref, &msg, false);
                    }
                    Err(e) => push_toast(ctrl_ref, &e, true),
                }
            }
        }
        "exportZip" => {
            if let Some(dest) = args.get("dest").and_then(|v| v.as_str())
                && !dest.is_empty()
            {
                let dest_path = PathBuf::from(dest);
                let (out_dir, lang) = {
                    let g = ctrl_ref.inner.lock().unwrap();
                    (g.output_dir.clone(), g.language.clone())
                };
                let c2 = Arc::clone(&ctrl_arc);
                std::thread::spawn(move || {
                    match zip_output_dir(&out_dir, &dest_path) {
                        Ok(_) => {
                            let msg = i18n::tr(&lang, "save_msg")
                                .replace("{path}", &dest_path.to_string_lossy());
                            push_toast(&c2, &msg, false);
                        }
                        Err(e) => push_toast(&c2, &e, true),
                    }
                });
            }
        }
        "exportOutput" => {
            if let Some(dest) = args.get("dest").and_then(|v| v.as_str())
                && !dest.is_empty()
            {
                let dest_path = PathBuf::from(dest);
                let (out_dir, lang) = {
                    let g = ctrl_ref.inner.lock().unwrap();
                    (g.output_dir.clone(), g.language.clone())
                };
                let c2 = Arc::clone(&ctrl_arc);
                std::thread::spawn(move || {
                    match export_single_or_zip_output(&out_dir, &dest_path) {
                        Ok(_) => {
                            push_state(&c2);
                            let msg = i18n::tr(&lang, "save_msg")
                                .replace("{path}", &dest_path.to_string_lossy());
                            push_toast(&c2, &msg, false);
                        }
                        Err(e) => push_toast(&c2, &e, true),
                    }
                });
            }
        }
        "startAudit" => {
            handle_start_audit(Arc::clone(&ctrl_arc));
        }
        "validateOutput" => {
            {
                let mut g = ctrl_ref.inner.lock().unwrap();
                if !g.busy {
                    g.app_mode = "validate".to_string();
                    g.validate_source = "output".to_string();
                }
            }
            handle_start_audit(Arc::clone(&ctrl_arc));
        }
        "runFixAll" => {
            handle_run_fix_all(Arc::clone(&ctrl_arc));
        }
        "runFixSingle" => {
            let path = args
                .get("path")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            handle_run_fix_single(Arc::clone(&ctrl_arc), path);
        }
        "inspectMetadata" => {
            let path = args
                .get("path")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let sheet = args
                .get("sheet")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string());
            if !path.is_empty() {
                match crate::metadata_table::inspect_metadata_file(
                    Path::new(&path),
                    sheet.as_deref(),
                ) {
                    Ok(prev) => {
                        {
                            let mut g = ctrl_ref.inner.lock().unwrap();
                            g.metadata_preview = Some(prev);
                        }
                        push_state(ctrl_ref);
                    }
                    Err(e) => push_toast(ctrl_ref, &e, true),
                }
            }
        }
        "dismissMetadataPreview" => {
            {
                let mut g = ctrl_ref.inner.lock().unwrap();
                g.metadata_preview = None;
            }
            push_state(ctrl_ref);
        }
        "applyMetadata" => {
            let path = args
                .get("path")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let sheet = args
                .get("sheet")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string());
            let fdt_col = args.get("fdtCol").and_then(|v| v.as_i64()).unwrap_or(-1);
            let po_col = args
                .get("poCol")
                .and_then(|v| v.as_i64())
                .filter(|&i| i >= 0)
                .map(|i| i as usize);
            let vendor_col = args
                .get("vendorCol")
                .and_then(|v| v.as_i64())
                .filter(|&i| i >= 0)
                .map(|i| i as usize);
            if fdt_col < 0 || path.is_empty() {
                push_toast(ctrl_ref, "Please select a valid FDT column.", true);
            } else {
                match crate::metadata_table::load_metadata_table(
                    Path::new(&path),
                    sheet.as_deref(),
                    fdt_col as usize,
                    po_col,
                    vendor_col,
                ) {
                    Ok(tbl) => {
                        let count = tbl.len();
                        let fname = tbl.source_name.clone();
                        let lang = {
                            let mut g = ctrl_ref.inner.lock().unwrap();
                            g.metadata_table = Some(Arc::new(tbl));
                            g.metadata_preview = None;
                            g.language.clone()
                        };
                        let msg = i18n::tr(&lang, "meta_toast_loaded")
                            .replace("{n}", &count.to_string())
                            .replace("{file}", &fname);
                        push_toast(ctrl_ref, &msg, false);
                        push_state(ctrl_ref);
                    }
                    Err(e) => push_toast(ctrl_ref, &e, true),
                }
            }
        }
        "clearMetadata" => {
            let lang = {
                let mut g = ctrl_ref.inner.lock().unwrap();
                g.metadata_table = None;
                g.metadata_preview = None;
                g.language.clone()
            };
            push_toast(ctrl_ref, i18n::tr(&lang, "meta_toast_cleared"), false);
            push_state(ctrl_ref);
        }
        "openMetadataTemplate" => {
            let tpl = {
                let g = ctrl_ref.inner.lock().unwrap();
                g.workspace_dir.join("Metadata_Template.xlsx")
            };
            if tpl.is_file() {
                let _ = std::process::Command::new("xdg-open").arg(&tpl).spawn();
            } else {
                push_toast(
                    ctrl_ref,
                    &format!("Template not found: {}", tpl.display()),
                    true,
                );
            }
        }
        "openAuditView" => {
            {
                let mut g = ctrl_ref.inner.lock().unwrap();
                g.app_mode = "validate".to_string();
                if g.audit_report.is_some() {
                    g.val_view = "results".to_string();
                }
            }
            push_state(ctrl_ref);
        }
        "closeAuditView" => {
            {
                let mut g = ctrl_ref.inner.lock().unwrap();
                g.app_mode = "standardize".to_string();
            }
            push_state(ctrl_ref);
        }
        "exportAuditReport" => {
            let (rep_opt, out_dir, lang) = {
                let g = ctrl_ref.inner.lock().unwrap();
                (g.audit_report.clone(), g.output_dir.clone(), g.language.clone())
            };
            if let Some(rep) = rep_opt {
                let dest = out_dir.join("VERDICT_REPORT.md");
                match crate::task8_audit::export_verdict_report_markdown(&rep, &dest) {
                    Ok(()) => {
                        let msg = i18n::tr(&lang, "audit_export_done")
                            .replace("{path}", &dest.to_string_lossy());
                        push_toast(ctrl_ref, &msg, false);
                    }
                    Err(e) => push_toast(ctrl_ref, &e, true),
                }
            }
        }
        _ => {}
    }
}

pub fn launch_gui(workspace: PathBuf, smoke_test: bool) -> i32 {
    let ctrl = Arc::new(AppController {
        inner: Mutex::new(InnerState::new(workspace)),
        cancel_flag: Arc::new(AtomicBool::new(false)),
        smoke_test,
    });
    let raw_ptr = Arc::into_raw(Arc::clone(&ctrl)) as *mut c_void;
    let entry = CString::new(
        std::env::var("GEOFLOW_QML_ENTRY").unwrap_or_else(|_| "qrc:/qml/Main.qml".to_string()),
    )
    .expect("valid CString");

    // SAFETY: raw_ptr remains valid while geoflow_qt_run_app runs; reclaimed right after return.
    let rc = unsafe {
        geoflow_qt_run_app(
            entry.as_ptr(),
            smoke_test,
            raw_ptr,
            on_dispatch,
            on_ready,
        )
    };
    let _ = unsafe { Arc::from_raw(raw_ptr as *const AppController) };
    rc
}
