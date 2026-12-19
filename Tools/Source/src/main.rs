use std::env;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use tempfile::tempdir_in;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

fn resolve_workspace(args: &[String]) -> PathBuf {
    let mut i = 1;
    while i < args.len() {
        let a = &args[i];
        if a == "--dir" {
            if let Some(val) = args.get(i + 1) {
                return PathBuf::from(val);
            }
        } else if !a.starts_with('-') {
            return PathBuf::from(a);
        }
        i += 1;
    }
    if let Ok(ws) = env::var("GEOFLOW_WORKSPACE")
        && !ws.trim().is_empty()
    {
        return PathBuf::from(ws);
    }
    env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn synthetic_smoke_pipeline(workspace: &Path) -> Result<(), String> {
    let base_dir = if workspace.join("Tools").is_dir() {
        workspace.join("Tools").join("Logs")
    } else if let Ok(exe) = env::current_exe()
        && let Some(p) = exe.parent()
    {
        p.to_path_buf()
    } else {
        workspace.to_path_buf()
    };
    fs::create_dir_all(&base_dir).map_err(|e| format!("smoke base dir: {e}"))?;
    let td = tempdir_in(&base_dir).map_err(|e| format!("smoke tempdir: {e}"))?;
    let in_dir = td.path().join("Input");
    let out_dir = td.path().join("Output");
    fs::create_dir_all(&in_dir).map_err(|e| e.to_string())?;
    fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;

    let kml = r#"<?xml version="1.0" encoding="UTF-8"?>
<kml xmlns="http://www.opengis.net/kml/2.2">
<Document>
  <name>TNG-SMOKE-D01</name>
  <Folder><name>TNG-SMOKE-D01</name>
    <Folder><name>CLUSTER</name>
      <Folder><name>FAT</name>
        <Placemark><name>TNG-SMOKE-D01-S01-A01</name><Point><coordinates>106.7,-6.2,0</coordinates></Point></Placemark>
      </Folder>
    </Folder>
  </Folder>
</Document>
</kml>"#;
    let kmz_path = in_dir.join("TNG-SMOKE-D01.kmz");
    {
        let f = File::create(&kmz_path).map_err(|e| e.to_string())?;
        let mut zw = ZipWriter::new(f);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        zw.start_file("doc.kml", opts).map_err(|e| e.to_string())?;
        zw.write_all(kml.as_bytes()).map_err(|e| e.to_string())?;
        zw.finish().map_err(|e| e.to_string())?;
    }

    let opts = geoflow::orchestrator::PipelineOptions::new(in_dir, out_dir.clone());
    let mut on_log = |_line: &str| {};
    let mut on_stage = |_s: u8| {};
    let res = geoflow::orchestrator::run_pipeline(&opts, None, &mut on_log, &mut on_stage)?;
    if res.projects.is_empty() || !out_dir.join("summary.json").is_file() {
        return Err("smoke pipeline produced no output".to_string());
    }
    let out_files = geoflow::task8_audit::collect_kmz_files(&out_dir);
    let rep = geoflow::task8_audit::run_batch_audit(&out_files, None, None)?;
    if rep.total_files == 0 {
        return Err("smoke validation produced zero audited files".to_string());
    }
    let _ = geoflow::task8_audit::run_batch_fix_all(&rep, None, None)?;
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    if let Some(code) = geoflow::cli::run_cli_args(&args) {
        return code;
    }

    let smoke_test = args.iter().any(|a| a == "--smoke-test");
    let workspace = resolve_workspace(&args);

    if smoke_test {
        eprintln!("Testing KMZ pipeline");
        if let Err(e) = synthetic_smoke_pipeline(&workspace) {
            eprintln!("smoke pipeline failed: {e}");
            return ExitCode::from(1);
        }
        eprintln!("Testing Qt window");
        let rc = geoflow::ui::launch_gui(workspace, true);
        eprintln!("Qt exited with {rc}");
        return if rc == 0 {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(rc as u8)
        };
    }

    let crash_dir = geoflow::config::default_crash_log_path(Some(&workspace));
    if let Some(ref p) = crash_dir
        && let Some(par) = p.parent()
    {
        let _ = fs::create_dir_all(par);
    }

    let rc = geoflow::ui::launch_gui(workspace, false);
    if rc == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(rc as u8)
    }
}
