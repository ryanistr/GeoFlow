use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::fdt_data;
use crate::xml_dom::{XmlNode, ensure_kml_root_attrs, parse_xml, serialize_node};

static RE_MULTI_SPACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("regex"));

pub fn norm_name(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.trim().to_ascii_lowercase().chars() {
        match ch {
            '\u{2013}' | '\u{2014}' | '_' => out.push('-'),
            _ => out.push(ch),
        }
    }
    let collapsed = RE_MULTI_SPACE.replace_all(&out, " ");
    let mut out2 = String::with_capacity(collapsed.len());
    let mut prev = '\0';
    for ch in collapsed.chars() {
        if (ch == ' ' && prev == '-') || (ch == '-' && prev == ' ') {
            if ch == '-' && out2.ends_with(' ') {
                out2.pop();
            }
            if prev == '-' && ch == ' ' {
                continue;
            }
        }
        out2.push(ch);
        prev = ch;
    }
    out2.trim().to_string()
}

pub fn fix_name_for(raw: &str) -> Option<&'static str> {
    if raw.trim().is_empty() {
        return None;
    }
    let key = raw.trim();
    if let Some(hit) = fdt_data::lookup_exact(key) {
        return Some(hit);
    }
    let nk = norm_name(key);
    fdt_data::lookup_norm(&nk)
}

#[derive(Debug, Clone, Default)]
pub struct FixOutcome {
    pub renamed: Vec<(String, String)>,
    pub skipped: Vec<String>,
    pub unchanged: usize,
}

/// Apply canonical FDT renames in place to top-level `<Folder>` elements of a `<Document>`.
pub fn apply_fix_to_doc(doc: &mut XmlNode) -> FixOutcome {
    let mut outcome = FixOutcome::default();

    let mut folders: Vec<usize> = Vec::new();
    let mut raw_names: Vec<String> = Vec::new();
    for (idx, child) in doc.children.iter().enumerate() {
        if child.local == "Folder" {
            let nm = child.child_text("name").unwrap_or("").to_string();
            folders.push(idx);
            raw_names.push(nm);
        }
    }

    let cands: Vec<Option<&'static str>> = raw_names.iter().map(|r| fix_name_for(r)).collect();

    let mut target_counts: BTreeMap<&str, usize> = BTreeMap::new();
    let existing: BTreeSet<&str> = raw_names.iter().map(|s| s.as_str()).collect();
    for (i, cand_opt) in cands.iter().enumerate() {
        if let Some(cand) = cand_opt
            && *cand != raw_names[i].as_str()
        {
            *target_counts.entry(*cand).or_insert(0) += 1;
        }
    }

    for (slot, &child_idx) in folders.iter().enumerate() {
        let cur = raw_names[slot].clone();
        let Some(cand) = cands[slot] else {
            outcome.unchanged += 1;
            continue;
        };
        if cand == cur {
            outcome.unchanged += 1;
            continue;
        }
        let dup_target = target_counts.get(cand).copied().unwrap_or(0) > 1;
        let collides_sibling = existing.contains(cand);
        if dup_target || collides_sibling {
            outcome.skipped.push(format!("{cur} -> {cand}"));
            outcome.unchanged += 1;
            continue;
        }
        let folder = &mut doc.children[child_idx];
        if let Some(name_el) = folder.child_mut("name") {
            name_el.text = Some(cand.to_string());
        } else {
            folder.children.insert(0, XmlNode::with_text("name", cand));
        }
        outcome.renamed.push((cur, cand.to_string()));
    }

    outcome
}

/// Apply canonical FDT renames to top-level `<Folder>` elements of a KML string.
/// Matches `organize.py::apply_fix_to_text`, including collision guard against sibling targets.
pub fn apply_fix_to_text(xml_text: &str) -> Result<(String, FixOutcome), String> {
    let mut root = parse_xml(xml_text)?;
    let Some(doc) = root.document_mut() else {
        return Ok((xml_text.to_string(), FixOutcome::default()));
    };

    let outcome = apply_fix_to_doc(doc);
    if outcome.renamed.is_empty() {
        return Ok((xml_text.to_string(), outcome));
    }

    ensure_kml_root_attrs(&mut root);
    let mut out = String::with_capacity(xml_text.len() + 256);
    out.push_str("<?xml version='1.0' encoding='utf-8'?>\n");
    serialize_node(&mut out, &root, true);
    Ok((out, outcome))
}

/// Apply `organize --fix-name` to a `.kmz` file (`dst` may equal `src`), optionally storing
/// entries uncompressed for internal scratch staging.
pub fn fix_kmz_file_opts(src: &Path, dst: &Path, stored: bool) -> Result<FixOutcome, String> {
    let f = File::open(src).map_err(|e| format!("open {}: {e}", src.display()))?;
    let mut archive = ZipArchive::new(BufReader::with_capacity(128 * 1024, f))
        .map_err(|e| format!("zip {}: {e}", src.display()))?;

    let mut kml_raw = Vec::new();
    let has_doc_kml = {
        match archive.by_name("doc.kml") {
            Ok(mut entry) => {
                entry
                    .read_to_end(&mut kml_raw)
                    .map_err(|e| format!("read doc.kml: {e}"))?;
                true
            }
            Err(_) => false,
        }
    };

    if !has_doc_kml {
        if src != dst {
            if let Some(parent) = dst.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            fs::copy(src, dst).map_err(|e| e.to_string())?;
        }
        return Ok(FixOutcome::default());
    }

    let kml_str = String::from_utf8_lossy(&kml_raw);
    let (new_kml, outcome) = match apply_fix_to_text(&kml_str) {
        Ok(res) => res,
        Err(_) => {
            if src != dst {
                if let Some(parent) = dst.parent() {
                    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                fs::copy(src, dst).map_err(|e| e.to_string())?;
            }
            return Ok(FixOutcome::default());
        }
    };

    if outcome.renamed.is_empty() {
        if src != dst {
            if let Some(parent) = dst.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            fs::copy(src, dst).map_err(|e| e.to_string())?;
        }
        return Ok(outcome);
    }

    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp_path = dst.with_extension("kmz.tmp");
    {
        let out_file = File::create(&tmp_path).map_err(|e| e.to_string())?;
        let mut writer = ZipWriter::new(BufWriter::with_capacity(256 * 1024, out_file));
        let opts = if stored {
            SimpleFileOptions::default().compression_method(CompressionMethod::Stored)
        } else {
            SimpleFileOptions::default().compression_method(CompressionMethod::Deflated)
        };
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
            let name = entry.name().to_string();
            writer.start_file(&name, opts).map_err(|e| e.to_string())?;
            if name == "doc.kml" {
                writer.write_all(new_kml.as_bytes()).map_err(|e| e.to_string())?;
            } else {
                let mut buf = Vec::new();
                entry.read_to_end(&mut buf).map_err(|e| e.to_string())?;
                writer.write_all(&buf).map_err(|e| e.to_string())?;
            }
        }
        writer.finish().map_err(|e| e.to_string())?;
    }
    fs::rename(&tmp_path, dst).map_err(|e| e.to_string())?;
    Ok(outcome)
}

/// Apply `organize --fix-name` to a `.kmz` file (`dst` may equal `src`).
/// Note: if `parse_xml` fails on unbound prefixes (just like Python ElementTree),
/// leaves the KMZ untouched, matching `organize.py`.
pub fn fix_kmz_file(src: &Path, dst: &Path) -> Result<FixOutcome, String> {
    fix_kmz_file_opts(src, dst, false)
}

fn fix_tree_dir_opts(dir: &Path, stored: bool) -> Result<FixOutcome, String> {
    let mut kmzs: Vec<_> = WalkDir::new(dir)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .filter(|e| {
            e.path()
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("kmz"))
        })
        .map(|e| e.into_path())
        .collect();
    kmzs.sort();

    let per_file: Vec<Result<FixOutcome, String>> = std::thread::scope(|scope| {
        let handles: Vec<_> = kmzs
            .iter()
            .map(|p| scope.spawn(move || fix_kmz_file_opts(p, p, stored)))
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_else(|_| Err("organize worker panicked".into())))
            .collect()
    });

    let mut total = FixOutcome::default();
    for res in per_file {
        let out = res?;
        total.renamed.extend(out.renamed);
        total.skipped.extend(out.skipped);
        total.unchanged += out.unchanged;
    }
    Ok(total)
}

/// Apply `organize --fix-name` in place to every `.kmz` under `dir`.
pub fn fix_tree_dir(dir: &Path) -> Result<FixOutcome, String> {
    fix_tree_dir_opts(dir, false)
}

/// Apply `organize --fix-name` in place to staged scratch `.kmz` files using stored ZIP entries.
pub fn fix_tree_dir_staging(dir: &Path) -> Result<FixOutcome, String> {
    fix_tree_dir_opts(dir, true)
}
