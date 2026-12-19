use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::config::{default_crash_log_path, env_mem_hard_mb, env_mem_warn_mb};

static LOG_STATE: LazyLock<Mutex<Option<(File, PathBuf)>>> = LazyLock::new(|| Mutex::new(None));

fn timestamp_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // Keep lightweight ISO-like epoch/HMS without extra time crate dependencies.
    let s = secs % 86_400;
    let h = s / 3600;
    let m = (s % 3600) / 60;
    let sec = s % 60;
    format!("{h:02}:{m:02}:{sec:02}Z")
}

pub fn open_log(workspace: Option<&Path>) -> Option<PathBuf> {
    let path = default_crash_log_path(workspace)?;
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .ok()?;
    let mut guard = LOG_STATE.lock().ok()?;
    *guard = Some((file, path.clone()));
    drop(guard);
    log("INFO", "GeoFlow session started");
    Some(path)
}

pub fn close_log() {
    if let Ok(mut guard) = LOG_STATE.lock()
        && let Some((mut f, _)) = guard.take()
    {
        let _ = f.flush();
    }
}

pub fn log(tag: &str, msg: &str) {
    let ts = timestamp_now();
    if let Ok(mut guard) = LOG_STATE.lock()
        && let Some((ref mut f, _)) = *guard
    {
        let _ = writeln!(f, "[{ts}] [{tag}] {msg}");
        let _ = f.flush();
    }
}

pub fn phase(name: &str) {
    log("PHASE", name);
}

pub fn exc(where_ctx: &str, err: &str) {
    log("ERROR", &format!("{where_ctx}: {err}"));
}

#[derive(Debug, Clone, Copy, Default)]
pub struct MemSnapshot {
    pub rss_mb: Option<u64>,
    pub avail_mb: Option<u64>,
    pub swap_free_mb: Option<u64>,
}

pub fn read_mem_snapshot() -> MemSnapshot {
    let mut snap = MemSnapshot::default();
    if let Ok(status) = fs::read_to_string("/proc/self/status") {
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("VmRSS:") {
                snap.rss_mb = parse_kb_to_mb(rest);
                break;
            }
        }
    }
    if let Ok(meminfo) = fs::read_to_string("/proc/meminfo") {
        for line in meminfo.lines() {
            if let Some(rest) = line.strip_prefix("MemAvailable:") {
                snap.avail_mb = parse_kb_to_mb(rest);
            } else if let Some(rest) = line.strip_prefix("SwapFree:") {
                snap.swap_free_mb = parse_kb_to_mb(rest);
            }
        }
    }
    snap
}

fn parse_kb_to_mb(s: &str) -> Option<u64> {
    s.split_whitespace()
        .next()
        .and_then(|num| num.parse::<u64>().ok())
        .map(|kb| kb / 1024)
}

pub fn mem(label: &str) {
    let snap = read_mem_snapshot();
    log(
        "MEM",
        &format!(
            "{label}: rss={}MB avail={}MB swap_free={}MB",
            snap.rss_mb.map_or_else(|| "?".into(), |v| v.to_string()),
            snap.avail_mb.map_or_else(|| "?".into(), |v| v.to_string()),
            snap.swap_free_mb
                .map_or_else(|| "?".into(), |v| v.to_string()),
        ),
    );
}

/// Returns a warning/critical pressure message if host memory drops below thresholds.
pub fn check_mem_pressure() -> Option<String> {
    let snap = read_mem_snapshot();
    let avail = snap.avail_mb?;
    let hard = env_mem_hard_mb();
    let warn = env_mem_warn_mb();
    if avail <= hard {
        Some(format!("CRITICAL: MemAvailable={avail}MB <= {hard}MB"))
    } else if avail <= warn {
        Some(format!("LOW_MEM: MemAvailable={avail}MB <= {warn}MB"))
    } else {
        None
    }
}
