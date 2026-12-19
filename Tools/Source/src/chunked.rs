use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::span_index::{SpanIndex, document_region, inner_range, unescape_xml};

fn read_doc_and_assets(kmz: &Path) -> Result<(String, Vec<(String, Vec<u8>)>), String> {
    let f = File::open(kmz).map_err(|e| format!("open {}: {e}", kmz.display()))?;
    let mut zf = ZipArchive::new(BufReader::with_capacity(256 * 1024, f))
        .map_err(|e| format!("zip {}: {e}", kmz.display()))?;
    let mut doc_kml = None;
    let mut assets = Vec::new();
    for i in 0..zf.len() {
        let mut entry = zf.by_index(i).map_err(|e| format!("zip entry {i}: {e}"))?;
        let name = entry.name().to_string();
        if entry.is_dir() {
            continue;
        }
        let mut buf = Vec::with_capacity(entry.size() as usize);
        entry
            .read_to_end(&mut buf)
            .map_err(|e| format!("read {name}: {e}"))?;
        if name == "doc.kml" {
            doc_kml = Some(String::from_utf8_lossy(&buf).into_owned());
        } else {
            assets.push((name, buf));
        }
    }
    let doc = doc_kml.ok_or_else(|| format!("{} missing doc.kml", kmz.display()))?;
    Ok((doc, assets))
}

fn folder_name_from_span(kml: &str, start: usize, end: usize) -> Option<String> {
    let (fs, fe) = inner_range(kml, start, end, "Folder")?;
    let sub = &kml[fs..fe];
    let n_open = sub.find("<name>")?;
    let rest = &sub[n_open + 6..];
    let n_close = rest.find("</name>")?;
    let name = unescape_xml(rest[..n_close].trim());
    if name.is_empty() { None } else { Some(name) }
}

/// Fast project count inside a KMZ `<Document>` via `SpanIndex`.
pub fn count_projects(kmz: &Path) -> Option<usize> {
    let f = File::open(kmz).ok()?;
    let mut zf = ZipArchive::new(BufReader::with_capacity(128 * 1024, f)).ok()?;
    let mut doc_entry = zf.by_name("doc.kml").ok()?;
    let mut kml = String::with_capacity(doc_entry.size() as usize);
    doc_entry.read_to_string(&mut kml).ok()?;
    let (ds, de) = document_region(&kml)?;
    let idx = SpanIndex::build(&kml);
    let mut count = 0usize;
    for ch in idx.children(ds, de) {
        if ch.name(&kml) == "Folder" && folder_name_from_span(&kml, ch.start, ch.end).is_some() {
            count += 1;
        }
    }
    Some(count)
}

/// Return true when a KMZ exceeds `threshold_mb` AND holds more than `per_chunk` projects.
pub fn should_chunk(kmz: &Path, threshold_mb: u64, per_chunk: usize) -> bool {
    let Ok(meta) = fs::metadata(kmz) else {
        return false;
    };
    if meta.len() < threshold_mb * 1024 * 1024 {
        return false;
    }
    matches!(count_projects(kmz), Some(n) if n > per_chunk)
}

/// Split a large merged KMZ into `chunk_NN.kmz` slices under `chunk_dir`, reading the source once.
pub fn write_chunks(
    kmz: &Path,
    chunk_dir: &Path,
    label_stem: &str,
    per_chunk: usize,
    on_log: &mut dyn FnMut(&str),
) -> Result<Vec<PathBuf>, String> {
    fs::create_dir_all(chunk_dir)
        .map_err(|e| format!("create {}: {e}", chunk_dir.display()))?;
    let (kml, assets) = read_doc_and_assets(kmz)?;
    let (ds, de) = document_region(&kml)
        .ok_or_else(|| format!("{}: missing <Document> element", kmz.display()))?;
    let idx = SpanIndex::build(&kml);

    let doc_open_prefix = &kml[..ds];
    let doc_close_suffix = &kml[de..];

    let mut header_buf = String::new();
    let mut folders: Vec<(String, usize, usize)> = Vec::new();
    for ch in idx.children(ds, de) {
        if ch.name(&kml) == "Folder"
            && let Some(pname) = folder_name_from_span(&kml, ch.start, ch.end)
        {
            folders.push((pname, ch.start, ch.end));
        } else {
            header_buf.push_str(ch.raw(&kml));
        }
    }

    let step = per_chunk.max(1);
    let mut out_paths = Vec::new();
    let total_chunks = folders.len().div_ceil(step);
    on_log(&format!(
        "chunking  : {} -> {} chunk(s) of ~{} project(s)",
        kmz.file_name().and_then(|s| s.to_str()).unwrap_or("input.kmz"),
        total_chunks,
        step
    ));

    let opts = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(1));
    for (ci, slice) in folders.chunks(step).enumerate() {
        let c_label = format!("chunk_{:02}", ci + 1);
        let c_path = chunk_dir.join(format!("{label_stem}__{c_label}.kmz"));

        let extra_len: usize = slice.iter().map(|(_, s, e)| e - s).sum();
        let mut doc_out = String::with_capacity(
            doc_open_prefix.len() + header_buf.len() + extra_len + doc_close_suffix.len(),
        );
        doc_out.push_str(doc_open_prefix);
        doc_out.push_str(&header_buf);
        for (_, s, e) in slice {
            doc_out.push_str(&kml[*s..*e]);
        }
        doc_out.push_str(doc_close_suffix);

        let fh = File::create(&c_path).map_err(|e| format!("create {}: {e}", c_path.display()))?;
        let mut zw = ZipWriter::new(BufWriter::with_capacity(256 * 1024, fh));
        zw.start_file("doc.kml", opts)
            .map_err(|e| format!("zip start doc.kml: {e}"))?;
        zw.write_all(doc_out.as_bytes())
            .map_err(|e| format!("zip write doc.kml: {e}"))?;
        for (name, bytes) in &assets {
            zw.start_file(name, opts)
                .map_err(|e| format!("zip start {name}: {e}"))?;
            zw.write_all(bytes)
                .map_err(|e| format!("zip write {name}: {e}"))?;
        }
        zw.finish().map_err(|e| format!("zip finish: {e}"))?;

        on_log(&format!(
            "  chunk   : {} ({} project(s))",
            c_path.file_name().and_then(|s| s.to_str()).unwrap_or(&c_label),
            slice.len()
        ));
        out_paths.push(c_path);
    }

    Ok(out_paths)
}

/// Remove scratch chunk files (only inside `chunks/` dirs) and return bytes freed.
pub fn discard(paths: &[PathBuf]) -> u64 {
    let mut freed = 0u64;
    for p in paths {
        let is_chunk = p
            .parent()
            .and_then(|d| d.file_name())
            .and_then(|n| n.to_str())
            == Some("chunks");
        if !is_chunk || !p.is_file() {
            continue;
        }
        if let Ok(meta) = fs::metadata(p) {
            freed += meta.len();
        }
        let _ = fs::remove_file(p);
    }
    freed
}
