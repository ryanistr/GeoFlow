use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use rustc_hash::FxHashSet;
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::config::{ATOM_NS, GX_NS, KML_NS};
use crate::xml_dom::{
    XmlNode, ensure_kml_root_attrs, heal_unbound_prefixes, normalize_subtree_tags, parse_xml,
    serialize_document,
};

const MAPSTRAIN_KEYWORDS: &[&str] = &["housecount", "houscount", "mapstrain", "strainmap"];
const GEOM_TAGS: &[&str] = &["LineString", "MultiGeometry", "Point", "Polygon", "Track"];
const HC_ICON_HREF: &str = "http://maps.google.com/mapFiles/kml/shapes/homegardenbusiness.png";
const HC_COLOR: &str = "ff00ff00";
const HC_SCALE: &str = "0.8";
const HC_STYLE_ID: &str = "housecount_icon";
const ROOT_KEEP_TAGS: &[&str] = &["name", "open", "visibility", "Style", "StyleMap", "Schema"];
const SINGLE_CHECK_IGNORE: &[&str] = &[
    "name",
    "open",
    "visibility",
    "Style",
    "StyleMap",
    "Schema",
    "link",
    "LookAt",
];
const PU_FOLDER_NAMES: &[&str] = &["pu"];
const DROPWIRE_KEYWORDS: &[&str] = &["dropwire"];

#[inline]
pub fn squash_name(text: &str) -> String {
    text.chars()
        .filter_map(|c| {
            let lc = c.to_ascii_lowercase();
            if lc.is_ascii_alphanumeric() {
                Some(lc)
            } else {
                None
            }
        })
        .collect()
}

fn is_target_folder(folder: &XmlNode) -> bool {
    let sq = squash_name(folder.folder_name());
    MAPSTRAIN_KEYWORDS.iter().any(|k| sq.contains(k))
}

fn is_pu_folder(folder: &XmlNode) -> bool {
    let sq = squash_name(folder.folder_name());
    PU_FOLDER_NAMES.iter().any(|k| sq == *k)
}

fn is_dropwire_folder(folder: &XmlNode) -> bool {
    let sq = squash_name(folder.folder_name());
    DROPWIRE_KEYWORDS.iter().any(|k| sq.contains(k))
}

fn has_non_line_geom(node: &XmlNode) -> bool {
    if matches!(node.local.as_str(), "Point" | "Polygon" | "Track") {
        return true;
    }
    node.children.iter().any(has_non_line_geom)
}

fn folder_is_line_only(folder: &XmlNode) -> bool {
    for c in &folder.children {
        if c.local == "Placemark" && has_non_line_geom(c) {
            return false;
        }
        if c.local == "Folder" && !folder_is_line_only(c) {
            return false;
        }
    }
    true
}

fn remove_line_only_pu_folders_rec(node: &mut XmlNode) -> usize {
    let mut removed = 0;
    let mut i = 0;
    while i < node.children.len() {
        let should_remove = {
            let ch = &node.children[i];
            ch.local == "Folder"
                && (is_pu_folder(ch) || is_dropwire_folder(ch))
                && folder_is_line_only(ch)
        };
        if should_remove {
            node.children.remove(i);
            removed += 1;
        } else {
            removed += remove_line_only_pu_folders_rec(&mut node.children[i]);
            i += 1;
        }
    }
    removed
}

fn build_housecount_style() -> XmlNode {
    let mut st = XmlNode::new("Style");
    st.set_attr("id", HC_STYLE_ID);
    let mut ics = XmlNode::new("IconStyle");
    ics.children.push(XmlNode::with_text("color", HC_COLOR));
    ics.children.push(XmlNode::with_text("scale", HC_SCALE));
    let mut icon = XmlNode::new("Icon");
    icon.children.push(XmlNode::with_text("href", HC_ICON_HREF));
    ics.children.push(icon);
    st.children.push(ics);
    st
}

fn set_style_url(pm: &mut XmlNode) {
    let mut idx = 0usize;
    let mut found_idx = None;
    for (i, c) in pm.children.iter().enumerate() {
        if c.local == "styleUrl" {
            found_idx = Some(i);
        } else if matches!(
            c.local.as_str(),
            "name" | "open" | "visibility" | "address" | "phoneNumber" | "Snippet" | "description"
        ) {
            idx = i + 1;
        }
    }
    let val = format!("#{HC_STYLE_ID}");
    if let Some(fi) = found_idx {
        pm.children[fi].text = Some(val);
    } else {
        pm.children
            .insert(idx, XmlNode::with_text("styleUrl", val));
    }
}

fn normalize_mapstrain_folder(folder: &mut XmlNode) -> (usize, usize, usize) {
    let mut ls_removed = 0usize;
    let mut pm_removed = 0usize;
    let mut styled = 0usize;

    fn process_subtree(node: &mut XmlNode, ls_rm: &mut usize, pm_rm: &mut usize, st: &mut usize) {
        let mut i = 0usize;
        while i < node.children.len() {
            let is_pm = node.children[i].local == "Placemark";
            if is_pm {
                let pm = &mut node.children[i];
                let mut changed = false;
                let mut j = 0usize;
                while j < pm.children.len() {
                    let ltag = pm.children[j].local.as_str();
                    if ltag == "LineString" {
                        pm.children.remove(j);
                        *ls_rm += 1;
                        changed = true;
                        continue;
                    } else if ltag == "MultiGeometry" {
                        let mg = &mut pm.children[j];
                        let before = mg.children.len();
                        mg.children.retain(|c| c.local != "LineString");
                        let diff = before - mg.children.len();
                        if diff > 0 {
                            *ls_rm += diff;
                            changed = true;
                            if mg.children.is_empty() {
                                pm.children.remove(j);
                                continue;
                            }
                        }
                    }
                    j += 1;
                }
                if changed {
                    let has_geom = pm
                        .children
                        .iter()
                        .any(|c| GEOM_TAGS.contains(&c.local.as_str()));
                    if !has_geom {
                        node.children.remove(i);
                        *pm_rm += 1;
                        continue;
                    }
                }
                if node.children[i].child("Point").is_some() {
                    set_style_url(&mut node.children[i]);
                    *st += 1;
                }
            } else {
                process_subtree(&mut node.children[i], ls_rm, pm_rm, st);
            }
            i += 1;
        }
    }

    process_subtree(folder, &mut ls_removed, &mut pm_removed, &mut styled);
    let hit = usize::from(ls_removed > 0 || pm_removed > 0 || styled > 0);
    (hit, ls_removed, styled)
}

fn normalize_mapstrain(doc: &mut XmlNode) -> (usize, usize, usize) {
    let mut total_hit = 0usize;
    let mut total_ls = 0usize;
    let mut total_styled = 0usize;

    fn walk(
        node: &mut XmlNode,
        total_hit: &mut usize,
        total_ls: &mut usize,
        total_styled: &mut usize,
    ) {
        for i in 0..node.children.len() {
            if node.children[i].local == "Folder" && is_target_folder(&node.children[i]) {
                let (h, g, s) = normalize_mapstrain_folder(&mut node.children[i]);
                *total_hit += h;
                *total_ls += g;
                *total_styled += s;
            } else {
                walk(&mut node.children[i], total_hit, total_ls, total_styled);
            }
        }
    }

    walk(doc, &mut total_hit, &mut total_ls, &mut total_styled);
    (total_hit, total_ls, total_styled)
}

fn wrap_in_single_folder(doc: &mut XmlNode, seg_name: &str) {
    let movable_indices: Vec<usize> = doc
        .children
        .iter()
        .enumerate()
        .filter(|(_, c)| !SINGLE_CHECK_IGNORE.contains(&c.local.as_str()))
        .map(|(i, _)| i)
        .collect();

    if movable_indices.len() == 1 && doc.children[movable_indices[0]].local == "Folder" {
        let target = &mut doc.children[movable_indices[0]];
        if let Some(name_el) = target.child_mut("name") {
            name_el.text = Some(seg_name.to_string());
        } else {
            target
                .children
                .insert(0, XmlNode::with_text("name", seg_name));
        }
        return;
    }

    let mut wrapper = XmlNode::new("Folder");
    wrapper
        .children
        .push(XmlNode::with_text("name", seg_name));

    let mut kept = Vec::with_capacity(doc.children.len());
    for child in doc.children.drain(..) {
        if ROOT_KEEP_TAGS.contains(&child.local.as_str()) {
            kept.push(child);
        } else {
            wrapper.children.push(child);
        }
    }
    kept.push(wrapper);
    doc.children = kept;
}

fn convert_loose_kml_files_opts(base_dir: &Path, stored: bool) -> Result<usize, String> {
    let kmls: Vec<PathBuf> = WalkDir::new(base_dir)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .filter(|e| {
            e.path()
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("kml"))
        })
        .map(|e| e.into_path())
        .collect();

    let mut converted = 0usize;
    let opts = if stored {
        SimpleFileOptions::default().compression_method(CompressionMethod::Stored)
    } else {
        SimpleFileOptions::default().compression_method(CompressionMethod::Deflated)
    };
    for kml_path in kmls {
        let kmz_path = kml_path.with_extension("kmz");
        let bytes = fs::read(&kml_path).map_err(|e| format!("read {}: {e}", kml_path.display()))?;
        let out_f =
            File::create(&kmz_path).map_err(|e| format!("create {}: {e}", kmz_path.display()))?;
        let mut zw = ZipWriter::new(BufWriter::with_capacity(256 * 1024, out_f));
        zw.start_file("doc.kml", opts).map_err(|e| e.to_string())?;
        zw.write_all(&bytes).map_err(|e| e.to_string())?;
        zw.finish().map_err(|e| e.to_string())?;
        let _ = fs::remove_file(&kml_path);
        converted += 1;
    }
    Ok(converted)
}

fn auto_organize_loose_kmzs(base_dir: &Path) -> Result<(), String> {
    let mut dir_stems = FxHashSet::default();
    let mut loose = Vec::new();
    for entry in fs::read_dir(base_dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        if path.is_dir() {
            dir_stems.insert(name.to_ascii_lowercase());
        } else if path.is_file()
            && path
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("kmz"))
        {
            loose.push((name, path));
        }
    }
    for (fname, src) in loose {
        let stem = Path::new(&fname)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&fname)
            .to_string();
        if dir_stems.contains(&stem.to_ascii_lowercase()) {
            continue;
        }
        let dst_dir = base_dir.join(&stem);
        fs::create_dir_all(&dst_dir).map_err(|e| e.to_string())?;
        fs::rename(&src, dst_dir.join(&fname)).map_err(|e| e.to_string())?;
        dir_stems.insert(stem.to_ascii_lowercase());
    }
    Ok(())
}

/// Merge all normalized single-project `.kmz`/`.kml` folders under `input_base_dir`
/// into `output_kmz`, returning summary stats.
pub fn merge_and_normalize(
    input_base_dir: &Path,
    output_kmz: &Path,
) -> Result<(usize, usize, usize), String> {
    let (norm, styled, pu_rm, _, _, _) =
        merge_and_normalize_inner(input_base_dir, output_kmz, false, false, false)?;
    Ok((norm, styled, pu_rm))
}

/// Fast internal pre-stage merge: fixes pre- and post-merge folder names in memory without
/// re-opening KMZs on disk, writes deflate-level-1 ZIP, and returns the serialized `doc.kml`.
pub fn merge_and_normalize_prestage(
    input_base_dir: &Path,
    output_kmz: &Path,
    fix_name: bool,
) -> Result<
    (
        usize,
        usize,
        usize,
        crate::organize::FixOutcome,
        crate::organize::FixOutcome,
        String,
    ),
    String,
> {
    merge_and_normalize_inner(input_base_dir, output_kmz, fix_name, fix_name, true)
}

fn merge_and_normalize_inner(
    input_base_dir: &Path,
    output_kmz: &Path,
    fix_pre: bool,
    fix_post: bool,
    fast_deflate: bool,
) -> Result<
    (
        usize,
        usize,
        usize,
        crate::organize::FixOutcome,
        crate::organize::FixOutcome,
        String,
    ),
    String,
> {
    let _ = convert_loose_kml_files_opts(input_base_dir, fast_deflate)?;
    auto_organize_loose_kmzs(input_base_dir)?;

    let mut folder_names: Vec<String> = fs::read_dir(input_base_dir)
        .map_err(|e| format!("read {}: {e}", input_base_dir.display()))?
        .filter_map(Result::ok)
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    folder_names.sort();

    if let Some(parent) = output_kmz.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }

    let doc_stem = output_kmz
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("GeoFlow_Merged_Input");

    let mut master_kml = XmlNode::new("kml");
    master_kml.attrs = vec![
        ("xmlns".into(), KML_NS.into()),
        ("xmlns:gx".into(), GX_NS.into()),
        ("xmlns:kml".into(), KML_NS.into()),
        ("xmlns:atom".into(), ATOM_NS.into()),
    ];
    let mut master_doc = XmlNode::new("Document");
    master_doc
        .children
        .push(XmlNode::with_text("name", doc_stem));

    let mut styles_added: FxHashSet<String> = FxHashSet::default();
    let mut schemas_added: FxHashSet<String> = FxHashSet::default();
    let mut total_norm_folders = 0usize;
    let mut total_styled = 0usize;
    let mut total_pu_removed = 0usize;

    let out_file =
        File::create(output_kmz).map_err(|e| format!("create {}: {e}", output_kmz.display()))?;
    let mut zout = ZipWriter::new(BufWriter::with_capacity(256 * 1024, out_file));
    let zip_opts = if fast_deflate {
        SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .compression_level(Some(1))
    } else {
        SimpleFileOptions::default().compression_method(CompressionMethod::Deflated)
    };

    // Phase 1: parse each file cleanly in parallel per folder? Keep deterministic folder order for output insertion!
    // We read/parse each file and collect extra assets.
    struct ParsedEntry {
        doc: XmlNode,
        assets: Vec<(String, Vec<u8>)>,
        pre_fix: crate::organize::FixOutcome,
    }

    let mut all_tasks: Vec<(String, PathBuf)> = Vec::new();
    for folder_name in &folder_names {
        let folder_path = input_base_dir.join(folder_name);
        let mut kmzs: Vec<PathBuf> = fs::read_dir(&folder_path)
            .map_err(|e| e.to_string())?
            .filter_map(Result::ok)
            .filter(|e| {
                e.path().is_file()
                    && e.path()
                        .extension()
                        .and_then(|s| s.to_str())
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("kmz"))
            })
            .map(|e| e.path())
            .collect();
        kmzs.sort();
        for kmz_path in kmzs {
            all_tasks.push((folder_name.clone(), kmz_path));
        }
    }

    // Parallel parse + normalize across all files, then assemble into master_doc in exact folder order.
    let parsed: Vec<Result<Option<(String, ParsedEntry)>, String>> = std::thread::scope(|scope| {
        let handles: Vec<_> = all_tasks
            .iter()
            .map(|(folder_name, kmz_path)| {
                scope.spawn(move || -> Result<Option<(String, ParsedEntry)>, String> {
                    let f = File::open(kmz_path)
                        .map_err(|e| format!("open {}: {e}", kmz_path.display()))?;
                    let mut archive = ZipArchive::new(BufReader::with_capacity(128 * 1024, f))
                        .map_err(|e| format!("zip {}: {e}", kmz_path.display()))?;

                    let mut doc_bytes = Vec::new();
                    let found_doc = {
                        match archive.by_name("doc.kml") {
                            Ok(mut entry) => {
                                entry.read_to_end(&mut doc_bytes).map_err(|e| e.to_string())?;
                                true
                            }
                            Err(_) => false,
                        }
                    };
                    if !found_doc {
                        return Ok(None);
                    }

                    let mut kml_content = String::from_utf8_lossy(&doc_bytes).into_owned();
                    let has_ns1_link = kml_content.contains("ns1:link");
                    if has_ns1_link {
                        kml_content = kml_content.replace("ns1:link", "atom:link");
                    }
                    let healed = heal_unbound_prefixes(&kml_content);
                    let needs_heal = has_ns1_link || healed.len() != kml_content.len();
                    kml_content = healed;

                    let mut assets = Vec::new();
                    for i in 0..archive.len() {
                        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
                        let old_name = entry.name().to_string();
                        if old_name.eq_ignore_ascii_case("doc.kml") || old_name.ends_with('/') {
                            continue;
                        }
                        let new_name = if let Some((dir, base)) = old_name.rsplit_once('/') {
                            format!("{dir}/{folder_name}_{base}")
                        } else {
                            format!("{folder_name}_{old_name}")
                        };
                        let mut buf = Vec::new();
                        entry.read_to_end(&mut buf).map_err(|e| e.to_string())?;
                        kml_content = kml_content.replace(&old_name, &new_name);
                        assets.push((new_name, buf));
                    }

                    let mut root = parse_xml(&kml_content)?;
                    let mut doc = if let Some(d) = root.document_mut() {
                        std::mem::replace(d, XmlNode::new("Document"))
                    } else {
                        root
                    };
                    let pre_fix = if fix_pre && !needs_heal {
                        crate::organize::apply_fix_to_doc(&mut doc)
                    } else {
                        crate::organize::FixOutcome::default()
                    };
                    normalize_subtree_tags(&mut doc);

                    Ok(Some((
                        folder_name.clone(),
                        ParsedEntry {
                            doc,
                            assets,
                            pre_fix,
                        },
                    )))
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap_or_else(|_| Err("worker panicked".into()))).collect()
    });

    let mut current_folder_name = String::new();
    let mut cluster: Option<XmlNode> = None;
    let mut hoisted: Vec<XmlNode> = Vec::new();
    let mut clusters: Vec<XmlNode> = Vec::new();
    let mut pre_outcome = crate::organize::FixOutcome::default();

    for res in parsed {
        let Some((folder_name, mut entry)) = res? else {
            continue;
        };
        pre_outcome.renamed.extend(entry.pre_fix.renamed);
        pre_outcome.skipped.extend(entry.pre_fix.skipped);
        pre_outcome.unchanged += entry.pre_fix.unchanged;
        if folder_name != current_folder_name {
            if let Some(prev) = cluster.take() {
                clusters.push(prev);
            }
            current_folder_name = folder_name.clone();
        }

        for (name, bytes) in entry.assets {
            zout.start_file(&name, zip_opts).map_err(|e| e.to_string())?;
            zout.write_all(&bytes).map_err(|e| e.to_string())?;
        }

        let (f_hit, _g_rm, s_cnt) = normalize_mapstrain(&mut entry.doc);
        total_norm_folders += f_hit;
        total_styled += s_cnt;
        if s_cnt > 0
            && !entry
                .doc
                .children
                .iter()
                .any(|c| c.local == "Style" && c.attr("id") == Some(HC_STYLE_ID))
        {
            let pos = usize::from(!entry.doc.children.is_empty());
            entry.doc.children.insert(pos, build_housecount_style());
        }

        total_pu_removed += remove_line_only_pu_folders_rec(&mut entry.doc);

        let mut remaining = Vec::with_capacity(entry.doc.children.len());
        for child in entry.doc.children.drain(..) {
            match child.local.as_str() {
                "Style" | "StyleMap" => {
                    if let Some(id) = child.attr("id") {
                        if !styles_added.insert(id.to_string()) {
                            continue;
                        }
                    }
                    // Matches `master_doc.insert(1, child)`: newer entries prepend ahead of older ones.
                    hoisted.push(child);
                }
                "Schema" => {
                    let sid = child.attr("id").or_else(|| child.attr("name"));
                    if let Some(id) = sid {
                        if !schemas_added.insert(id.to_string()) {
                            continue;
                        }
                    }
                    hoisted.push(child);
                }
                _ => remaining.push(child),
            }
        }
        entry.doc.children = remaining;

        wrap_in_single_folder(&mut entry.doc, &folder_name);

        if let Some(pos) = entry.doc.children.iter().position(|c| c.local == "Folder") {
            let folder_node = entry.doc.children.remove(pos);
            if cluster.is_none() {
                cluster = Some(folder_node);
            } else if let Some(ref mut cnode) = cluster {
                for sub in folder_node.children {
                    if sub.local == "name" {
                        continue;
                    }
                    cnode.children.push(sub);
                }
            }
        }
    }
    if let Some(last) = cluster.take() {
        clusters.push(last);
    }

    // `hoisted` items were pushed in arrival order; reversing reproduces `insert(1, child)`.
    for h in hoisted.into_iter().rev() {
        master_doc.children.push(h);
    }
    master_doc.children.extend(clusters);

    let post_outcome = if fix_post {
        crate::organize::apply_fix_to_doc(&mut master_doc)
    } else {
        crate::organize::FixOutcome::default()
    };
    if !post_outcome.renamed.is_empty() {
        // Match Python organize.py re-serialization: strip `<atom:link>`/`link` in body (after BODY_START).
        for child in &mut master_doc.children {
            if child.local == "Folder" {
                let mut seen_body_start = false;
                child.children.retain(|c| {
                    if matches!(
                        c.local.as_str(),
                        "open" | "Folder" | "Placemark" | "MultiGeometry"
                    ) {
                        seen_body_start = true;
                    }
                    !(seen_body_start && (c.raw_tag == "atom:link" || c.local == "link"))
                });
            }
        }
    }
    master_kml.children.push(master_doc);
    if !post_outcome.renamed.is_empty() {
        ensure_kml_root_attrs(&mut master_kml);
    }

    let kml_str = serialize_document(&master_kml, true, false);
    zout.start_file("doc.kml", zip_opts).map_err(|e| e.to_string())?;
    zout.write_all(kml_str.as_bytes())
        .map_err(|e| e.to_string())?;
    zout.finish().map_err(|e| e.to_string())?;

    Ok((
        total_norm_folders,
        total_styled,
        total_pu_removed,
        pre_outcome,
        post_outcome,
        kml_str,
    ))
}
