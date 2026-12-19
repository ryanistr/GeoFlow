use std::env;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;

pub const APP_NAME: &str = "GeoFlow";
pub const APP_VERSION: &str = "2.0.0";

pub const KML_NS: &str = "http://www.opengis.net/kml/2.2";
pub const GX_NS: &str = "http://www.google.com/kml/ext/2.2";
pub const ATOM_NS: &str = "http://www.w3.org/2005/Atom";

pub const CHUNK_THRESHOLD_MB: u64 = 240;
pub const CHUNK_PROJECTS: usize = 40;
pub const MERGED_BASENAME: &str = "GeoFlow_Merged_Input.kmz";
pub const INPUT_DIR_NAME: &str = "Input";
pub const OUTPUT_DIR_NAME: &str = "Output";

pub const STAGE_SUFFIXES: &[(u8, &str)] = &[
    (1, ""),
    (2, "_LEVELS"),
    (3, "_LEVELS_STD_FOLDERED"),
    (4, "_LEVELS_STD_FOLDERED_STD_ICONS"),
];

pub const STAGE_DIRS: &[(u8, &str)] = &[
    (1, "Tahap 1 Split Bulk Project"),
    (2, "Tahap 2 Kelompokkan level"),
    (3, "Tahap 3 Foldering Standar ITU-T"),
    (4, "Tahap 4 Standardisasi icon"),
];

pub static PROJECT_CODE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[A-Z]{2,4}(-[A-Z0-9]{1,5}){1,4}( & [A-Z]{2,4}(-[A-Z0-9]{1,5}){1,4})*$")
        .expect("valid project code regex")
});

pub fn stage_suffix(stage: u8) -> &'static str {
    STAGE_SUFFIXES
        .iter()
        .find(|(s, _)| *s == stage)
        .map(|(_, suf)| *suf)
        .unwrap_or("")
}

pub fn stage_dir_label(stage: u8) -> &'static str {
    STAGE_DIRS
        .iter()
        .find(|(s, _)| *s == stage)
        .map(|(_, name)| *name)
        .unwrap_or("")
}

pub fn normalize_stages(want: Option<&[u8]>) -> Vec<u8> {
    let mut out: Vec<u8> = match want {
        Some(list) if !list.is_empty() => list
            .iter()
            .copied()
            .filter(|s| (1..=4).contains(s))
            .collect(),
        _ => vec![1, 2, 3, 4],
    };
    out.sort_unstable();
    out.dedup();
    if out.is_empty() {
        vec![1, 2, 3, 4]
    } else {
        out
    }
}

pub fn env_mem_warn_mb() -> u64 {
    env::var("GEOFLOW_MEM_WARN_MB")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(512)
}

pub fn env_mem_hard_mb() -> u64 {
    env::var("GEOFLOW_MEM_HARD_MB")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(256)
}

pub fn default_crash_log_path(workspace: Option<&Path>) -> Option<PathBuf> {
    if let Ok(p) = env::var("GEOFLOW_CRASH_LOG")
        && !p.trim().is_empty()
    {
        return Some(PathBuf::from(p));
    }
    if let Ok(p) = env::var("GEOFLOW_LOG")
        && !p.trim().is_empty()
    {
        let p = PathBuf::from(p);
        if let Some(parent) = p.parent() {
            return Some(parent.join("geoflow_crash.log"));
        }
    }
    workspace.map(|w| w.join("Tools").join("Logs").join("geoflow_crash.log"))
}
