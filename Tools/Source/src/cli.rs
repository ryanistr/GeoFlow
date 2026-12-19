use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::config;
use crate::merge;
use crate::orchestrator::{self, PipelineOptions};
use crate::organize;
use crate::pipeline;

fn parse_stages(raw: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    for part in raw.split(',') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let n: u8 = trimmed
            .parse()
            .map_err(|_| format!("invalid stage '{trimmed}'"))?;
        if !(1..=4).contains(&n) {
            return Err(format!("stage out of range 1..4: {n}"));
        }
        out.push(n);
    }
    Ok(config::normalize_stages(Some(&out)))
}

fn usage() {
    println!(
        "GeoFlow {} — KMZ Organizer & Autoformer (Rust + Qt Quick)\n\
         Usage:\n\
         \tgeoflow [WORKSPACE_DIR]                         Launch Qt Quick GUI\n\
         \tgeoflow --cli <INPUT> <OUTPUT> [OPTIONS]        Run full orchestrator pipeline\n\
         \tgeoflow --engine <MERGED_KMZ> <OUTDIR> [OPTS]   Run raw 4-stage engine\n\
         \tgeoflow --organize [--fix-name] <SRC> [DST]     Fix project folder names via FDT table\n\
         \tgeoflow --merge --input <DIR> --output-dir <D> [-o NAME.kmz]\n\
         \tgeoflow --validate <DIR> [--fix-all] [-o OUT]   Run native FTTH validation & Fix All\n\
         \tgeoflow --audit <DIR> [--fix-all] [-o OUT]      Alias for --validate\n\
         \tgeoflow --smoke-test                            Run offscreen Qt + pipeline sanity check\n\n\
         Options for --cli:\n\
         \t--stages 1,2,3,4                                Run specific stages (default 1,2,3,4)\n\
         \t--validate / --audit                            Run FTTH validation audit after completion\n\
         \t--fix-all                                       Run batch FIX ALL on invalid files\n\
         \t--keep-structure                                Preserve folder hierarchy\n\
         \t--workers N                                     Worker count\n",
        config::APP_VERSION
    );
}

pub fn run_cli_args(args: &[String]) -> Option<ExitCode> {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        usage();
        return Some(ExitCode::SUCCESS);
    }

    if args.iter().any(|a| a == "--cli") {
        return Some(cmd_cli(args));
    }
    if args.iter().any(|a| a == "--audit" || a == "--validate") {
        return Some(cmd_audit_standalone(args));
    }
    if args.iter().any(|a| a == "--engine") {
        return Some(cmd_engine(args));
    }
    if args.iter().any(|a| a == "--organize") {
        return Some(cmd_organize(args));
    }
    if args.iter().any(|a| a == "--merge") {
        return Some(cmd_merge(args));
    }
    None
}

fn cmd_cli(args: &[String]) -> ExitCode {
    let mut positional: Vec<String> = Vec::new();
    let mut stages: Vec<u8> = vec![1, 2, 3, 4];
    let mut keep_structure = false;
    let mut pre_merge = true;
    let mut pre_fix_name = true;
    let mut resume_prev = false;
    let mut verbose = true;
    let mut workers: Option<usize> = None;
    let mut do_audit = false;
    let mut do_fix_all = false;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--cli" => {}
            "--keep-structure" => keep_structure = true,
            "--no-merge" => pre_merge = false,
            "--no-fix-name" => pre_fix_name = false,
            "--resume" => resume_prev = true,
            "--quiet" => verbose = false,
            "--audit" | "--validate" => do_audit = true,
            "--fix-all" => {
                do_audit = true;
                do_fix_all = true;
            }
            "--stages" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("--stages requires a value");
                    return ExitCode::from(2);
                }
                match parse_stages(&args[i]) {
                    Ok(s) => stages = s,
                    Err(e) => {
                        eprintln!("{e}");
                        return ExitCode::from(2);
                    }
                }
            }
            "--workers" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("--workers requires a value");
                    return ExitCode::from(2);
                }
                workers = args[i].parse::<usize>().ok();
            }
            v if v.starts_with('-') => {
                eprintln!("unknown option: {v}");
                return ExitCode::from(2);
            }
            v => positional.push(v.to_string()),
        }
        i += 1;
    }

    if positional.len() < 2 {
        eprintln!("--cli requires <INPUT> and <OUTPUT>");
        return ExitCode::from(2);
    }

    let mut opts = PipelineOptions::new(PathBuf::from(&positional[0]), PathBuf::from(&positional[1]));
    opts.want = stages;
    opts.keep_structure = keep_structure;
    opts.pre_merge = pre_merge;
    opts.pre_fix_name = pre_fix_name;
    opts.resume_previous = resume_prev;
    opts.verbose = verbose;
    opts.workers = workers;

    let mut on_log = |line: &str| {
        if verbose || !line.starts_with("  scanning :") {
            println!("{line}");
        }
    };
    let mut on_stage = |s: u8| {
        println!("[stage done] Tahap {s}");
    };

    match orchestrator::run_pipeline(&opts, None, &mut on_log, &mut on_stage) {
        Ok(res) => {
            println!(
                "Completed {} project(s) -> {}",
                res.projects.len(),
                res.output_root.display()
            );

            if do_audit {
                run_cli_audit_flow(&res.output_root, None, keep_structure, do_fix_all);
            }

            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

fn print_verdict_table(rep: &crate::task8_audit::Task8AuditReport) {
    println!("\nAudit Verdict Summary: {}", rep.summary_text);
    println!("{:<4} {:<38} {:<20} {:<16} {:<10}", "No", "File Name", "Verdict", "Blockers", "PO");
    println!("{:-<92}", "");
    for (i, it) in rep.items.iter().enumerate() {
        let blk = if let (Some(prev), true) = (it.previous_blocking, it.fixed) {
            format!("{prev} -> {} (Fixed)", it.blocking_count)
        } else {
            it.blocking_count.to_string()
        };
        let trunc_name = if it.filename.len() > 36 {
            format!("{}...", &it.filename[..33])
        } else {
            it.filename.clone()
        };
        println!("{:<4} {:<38} {:<20} {:<16} {:<10}", i + 1, trunc_name, it.verdict_label, blk, if it.po.is_empty() { "-" } else { &it.po });
    }
}

fn run_cli_audit_flow(
    target_dir: &Path,
    out_dir_override: Option<&Path>,
    keep_structure: bool,
    do_fix_all: bool,
) {
    println!("\n=== Running Native FTTH Validation Audit ===");
    let out_kmz = if target_dir.is_file() {
        vec![target_dir.to_path_buf()]
    } else {
        crate::task8_audit::collect_kmz_files(target_dir)
    };
    if out_kmz.is_empty() {
        println!("No KMZ/KML files found in {} to validate.", target_dir.display());
        return;
    }
    println!("Validating {} file(s)...", out_kmz.len());
    let on_p = |done: usize, total: usize, fname: &str| {
        println!("  [{done}/{total}] {fname}");
    };
    let mut rep = match crate::task8_audit::run_batch_audit(&out_kmz, None, Some(&on_p)) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("Validation failed: {e}");
            return;
        }
    };
    print_verdict_table(&rep);

    let report_base_dir = out_dir_override.unwrap_or_else(|| {
        if target_dir.is_dir() {
            target_dir
        } else {
            target_dir.parent().unwrap_or_else(|| Path::new("."))
        }
    });

    if rep.invalid_count > 0 && do_fix_all {
        println!(
            "\n=== Running Batch FIX ALL on {} invalid file(s) ===",
            rep.invalid_count
        );
        let on_f = |done: usize, total: usize, fname: &str| {
            println!("  [fix {done}/{total}] {fname}");
        };
        let route = out_dir_override.map(|od| crate::task8_audit::FixRouteOptions {
            input_root: Some(if target_dir.is_dir() {
                target_dir.to_path_buf()
            } else {
                target_dir.parent().unwrap_or_else(|| Path::new(".")).to_path_buf()
            }),
            output_root: Some(od.to_path_buf()),
            keep_structure,
            metadata: None,
        });
        rep = match crate::task8_audit::run_batch_fix_all_routed(
            &rep,
            route.as_ref(),
            None,
            Some(&on_f),
        ) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("Fix all failed: {e}");
                return;
            }
        };
        println!("\n=== Updated Verdict After Batch FIX ALL ===");
        print_verdict_table(&rep);
    }

    let report_md = report_base_dir.join("VERDICT_REPORT.md");
    if let Err(e) = crate::task8_audit::export_verdict_report_markdown(&rep, &report_md) {
        eprintln!("Failed to save report: {e}");
    } else {
        println!("\nVerdict report saved to: {}", report_md.display());
    }
}

fn cmd_audit_standalone(args: &[String]) -> ExitCode {
    let mut dir: Option<PathBuf> = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut keep_structure = false;
    let mut do_fix_all = false;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--audit" | "--validate" => {}
            "--fix-all" => do_fix_all = true,
            "--keep-structure" => keep_structure = true,
            "-o" | "--output" => {
                i += 1;
                if i < args.len() {
                    out_dir = Some(PathBuf::from(&args[i]));
                }
            }
            v if v.starts_with('-') => {
                eprintln!("unknown option: {v}");
                return ExitCode::from(2);
            }
            v => {
                if dir.is_none() {
                    dir = Some(PathBuf::from(v));
                } else if out_dir.is_none() {
                    out_dir = Some(PathBuf::from(v));
                }
            }
        }
        i += 1;
    }

    let target_dir = dir.unwrap_or_else(|| PathBuf::from("Output"));
    if !target_dir.exists() {
        eprintln!("Target path does not exist: {}", target_dir.display());
        return ExitCode::from(1);
    }

    run_cli_audit_flow(&target_dir, out_dir.as_deref(), keep_structure, do_fix_all);
    ExitCode::SUCCESS
}

fn cmd_engine(args: &[String]) -> ExitCode {
    let mut positional: Vec<String> = Vec::new();
    let mut stages: Vec<u8> = vec![1, 2, 3, 4];
    let mut only_project: Option<String> = None;
    let mut workers: Option<usize> = None;
    let mut verbose = false;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--engine" => {}
            "--verbose" | "-v" => verbose = true,
            "--stages" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("--stages requires a value");
                    return ExitCode::from(2);
                }
                match parse_stages(&args[i]) {
                    Ok(s) => stages = s,
                    Err(e) => {
                        eprintln!("{e}");
                        return ExitCode::from(2);
                    }
                }
            }
            "--project" => {
                i += 1;
                if i < args.len() {
                    only_project = Some(args[i].clone());
                }
            }
            "--workers" => {
                i += 1;
                if i < args.len() {
                    workers = args[i].parse::<usize>().ok();
                }
            }
            v if v.starts_with('-') => {
                eprintln!("unknown option: {v}");
                return ExitCode::from(2);
            }
            v => positional.push(v.to_string()),
        }
        i += 1;
    }

    if positional.len() < 2 {
        eprintln!("--engine requires <MERGED_KMZ> and <OUTDIR>");
        return ExitCode::from(2);
    }

    let _ = verbose;
    match pipeline::run_engine(
        Path::new(&positional[0]),
        Path::new(&positional[1]),
        Some(&stages),
        only_project.as_deref(),
        workers,
        |line| println!("{line}"),
    ) {
        Ok(summs) => {
            println!("Done {} project(s)", summs.len());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

fn cmd_organize(args: &[String]) -> ExitCode {
    let mut positional = Vec::new();
    let mut fix_name = false;
    for arg in &args[1..] {
        match arg.as_str() {
            "--organize" => {}
            "--fix-name" => fix_name = true,
            v if v.starts_with('-') => {
                eprintln!("unknown option: {v}");
                return ExitCode::from(2);
            }
            v => positional.push(v.to_string()),
        }
    }
    if !fix_name || positional.is_empty() {
        eprintln!("usage: --organize --fix-name <SRC_FILE_OR_DIR> [DST_FILE]");
        return ExitCode::from(2);
    }
    let src = Path::new(&positional[0]);
    let res = if src.is_dir() {
        organize::fix_tree_dir(src)
    } else {
        let dst = positional
            .get(1)
            .map(PathBuf::from)
            .unwrap_or_else(|| src.to_path_buf());
        organize::fix_kmz_file(src, &dst)
    };
    match res {
        Ok(out) => {
            for (o, n) in &out.renamed {
                println!("renamed: {o} -> {n}");
            }
            println!(
                "renamed={}, skipped={}, unchanged={}",
                out.renamed.len(),
                out.skipped.len(),
                out.unchanged
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

fn cmd_merge(args: &[String]) -> ExitCode {
    let mut input_dir: Option<String> = None;
    let mut out_dir: Option<String> = None;
    let mut out_name = config::MERGED_BASENAME.to_string();

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--merge" => {}
            "--input" | "-i" => {
                i += 1;
                if i < args.len() {
                    input_dir = Some(args[i].clone());
                }
            }
            "--output-dir" => {
                i += 1;
                if i < args.len() {
                    out_dir = Some(args[i].clone());
                }
            }
            "-o" => {
                i += 1;
                if i < args.len() {
                    out_name = args[i].clone();
                }
            }
            v => {
                eprintln!("unknown option: {v}");
                return ExitCode::from(2);
            }
        }
        i += 1;
    }

    let (Some(inp), Some(outd)) = (input_dir, out_dir) else {
        eprintln!("--merge requires --input <DIR> and --output-dir <DIR>");
        return ExitCode::from(2);
    };
    let out_kmz = Path::new(&outd).join(out_name);
    match merge::merge_and_normalize(Path::new(&inp), &out_kmz) {
        Ok((n_proj, n_sty, n_map)) => {
            println!(
                "Merged {n_proj} project(s), {n_sty} styles, {n_map} stylemaps -> {}",
                out_kmz.display()
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}
