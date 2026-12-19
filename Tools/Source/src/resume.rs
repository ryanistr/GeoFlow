use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use crate::config;

const STATE_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InputSig {
    pub path: String,
    pub size: u64,
    pub mtime_ns: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResumeUnit {
    pub status: String,
    #[serde(default)]
    pub artifact: Option<String>,
    #[serde(default)]
    pub detail: Option<String>,
    #[serde(default)]
    pub updated_at: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResumeState {
    pub version: u32,
    pub status: String,
    pub want: Vec<u8>,
    pub keep_structure: bool,
    pub pre_merge: bool,
    pub pre_fix_name: bool,
    pub inputs: Vec<InputSig>,
    #[serde(default)]
    pub units: BTreeMap<String, ResumeUnit>,
    #[serde(default)]
    pub pre_code_map: BTreeMap<String, String>,
    pub created_at: f64,
    pub updated_at: f64,
}

#[derive(Debug, Clone)]
pub enum ResumeCheck {
    None,
    Stray,
    Resumable { done_units: usize, total_hint: usize },
}

fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

pub fn staging_dir(out_root: &Path) -> PathBuf {
    out_root.join("_staging")
}

pub fn state_path(out_root: &Path) -> PathBuf {
    staging_dir(out_root).join("_state.json")
}

pub fn fingerprint_inputs(inputs: &[PathBuf]) -> Vec<InputSig> {
    let mut sigs = Vec::with_capacity(inputs.len());
    for p in inputs {
        let abs = fs::canonicalize(p).unwrap_or_else(|_| p.clone());
        let (size, mtime_ns) = match fs::metadata(&abs) {
            Ok(m) => {
                let ns = m
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_nanos() as i64)
                    .unwrap_or(0);
                (m.len(), ns)
            }
            Err(_) => (0, 0),
        };
        sigs.push(InputSig {
            path: abs.to_string_lossy().into_owned(),
            size,
            mtime_ns,
        });
    }
    sigs.sort_by(|a, b| a.path.cmp(&b.path));
    sigs
}

fn save_state(out_root: &Path, state: &ResumeState) -> Result<(), String> {
    let staging = staging_dir(out_root);
    fs::create_dir_all(&staging).map_err(|e| format!("create {}: {e}", staging.display()))?;
    let json = serde_json::to_string_pretty(state)
        .map_err(|e| format!("serialize resume state: {e}"))?;
    let mut tmp = NamedTempFile::new_in(&staging)
        .map_err(|e| format!("temp state file: {e}"))?;
    tmp.write_all(json.as_bytes())
        .map_err(|e| format!("write state file: {e}"))?;
    tmp.persist(state_path(out_root))
        .map_err(|e| format!("persist state file: {e}"))?;
    Ok(())
}

pub fn load_state(out_root: &Path) -> Option<ResumeState> {
    let raw = fs::read_to_string(state_path(out_root)).ok()?;
    let parsed: ResumeState = serde_json::from_str(&raw).ok()?;
    if parsed.version != STATE_VERSION {
        return None;
    }
    Some(parsed)
}

pub fn begin(
    out_root: &Path,
    inputs: &[PathBuf],
    want: &[u8],
    keep_structure: bool,
    pre_merge: bool,
    pre_fix_name: bool,
) -> Result<(), String> {
    let now = now_secs();
    let state = ResumeState {
        version: STATE_VERSION,
        status: "running".to_string(),
        want: config::normalize_stages(Some(want)),
        keep_structure,
        pre_merge,
        pre_fix_name,
        inputs: fingerprint_inputs(inputs),
        units: BTreeMap::new(),
        pre_code_map: BTreeMap::new(),
        created_at: now,
        updated_at: now,
    };
    save_state(out_root, &state)
}

pub fn reopen(out_root: &Path) -> Result<(), String> {
    if let Some(mut state) = load_state(out_root) {
        state.status = "running".to_string();
        state.updated_at = now_secs();
        save_state(out_root, &state)?;
    }
    Ok(())
}

pub fn record(
    out_root: &Path,
    kind: &str,
    key: &str,
    status: &str,
    artifact: Option<&Path>,
    detail: Option<&str>,
) {
    let Some(mut state) = load_state(out_root) else {
        return;
    };
    let now = now_secs();
    state.updated_at = now;
    state.units.insert(
        format!("{kind}:{key}"),
        ResumeUnit {
            status: status.to_string(),
            artifact: artifact.map(|p| p.to_string_lossy().into_owned()),
            detail: detail.map(str::to_string),
            updated_at: now,
        },
    );
    let _ = save_state(out_root, &state);
}

pub fn store_code_map(out_root: &Path, map: &BTreeMap<String, String>) {
    let Some(mut state) = load_state(out_root) else {
        return;
    };
    state.pre_code_map = map.clone();
    state.updated_at = now_secs();
    let _ = save_state(out_root, &state);
}

pub fn pre_code_map(out_root: &Path) -> BTreeMap<String, String> {
    load_state(out_root)
        .map(|s| s.pre_code_map)
        .unwrap_or_default()
}

pub fn is_done(out_root: &Path, kind: &str, key: &str, expected_artifact: Option<&Path>) -> bool {
    let Some(state) = load_state(out_root) else {
        return false;
    };
    let Some(unit) = state.units.get(&format!("{kind}:{key}")) else {
        return false;
    };
    if unit.status != "done" {
        return false;
    }
    match expected_artifact {
        Some(p) => p.is_file(),
        None => unit
            .artifact
            .as_deref()
            .is_none_or(|a| Path::new(a).is_file()),
    }
}

pub fn finish(out_root: &Path) {
    if let Some(mut state) = load_state(out_root) {
        state.status = "completed".to_string();
        state.updated_at = now_secs();
        let _ = save_state(out_root, &state);
    }
}

pub fn inspect(
    out_root: &Path,
    inputs: &[PathBuf],
    want: &[u8],
    keep_structure: bool,
    pre_merge: bool,
    pre_fix_name: bool,
) -> ResumeCheck {
    let staging = staging_dir(out_root);
    if !staging.exists() {
        return ResumeCheck::None;
    }
    let Some(state) = load_state(out_root) else {
        return ResumeCheck::Stray;
    };
    if state.status == "completed" {
        return ResumeCheck::Stray;
    }
    let norm_want = config::normalize_stages(Some(want));
    let cur_sigs = fingerprint_inputs(inputs);
    if state.want != norm_want
        || state.keep_structure != keep_structure
        || state.pre_merge != pre_merge
        || state.pre_fix_name != pre_fix_name
        || state.inputs != cur_sigs
    {
        return ResumeCheck::Stray;
    }
    let done_units = state
        .units
        .values()
        .filter(|u| u.status == "done")
        .count();
    if done_units == 0 {
        return ResumeCheck::Stray;
    }
    ResumeCheck::Resumable {
        done_units,
        total_hint: inputs.len(),
    }
}
