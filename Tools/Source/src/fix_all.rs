// Native Rust port of `buildConvertedDraftFtth` (Fix All, up to AppJS v4.70).
// Replaces the Node.js JSDOM `engine_worker.js` bottleneck with pure Rust DOM execution.

use crate::kml::model::{NodeId, Tree};
use crate::kml::{parse, to_string};
use crate::validator::{assets_cables as ac, bridge, dom, dup, item_rules};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read, Write};
use std::sync::LazyLock;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

const KML_NS: &str = "http://www.opengis.net/kml/2.2";
const ICON_BASE: &str = "http://maps.google.com/mapfiles/kml/shapes/";
const SLACK_COLOCATION_M: f64 = 1.0;
const SLACK_FIX_RADIUS_M: f64 = 10.0;
const SLACK_POLE_TOLERANCE_M: f64 = 10.0;
const SLACK_POLE_SNAP_RADIUS_M: f64 = 30.0;
const SLACK_POLE_TYPE_RADIUS_M: f64 = 150.0;
const SUBFEEDER_RADIUS_M: f64 = 50.0;

#[inline]
fn kml_tag(local: &str) -> String {
    format!("{{{KML_NS}}}{local}")
}

#[inline]
fn rgb_kml(rgb: &str) -> String {
    let clean = rgb.trim().trim_start_matches('#');
    if clean.len() == 6 {
        let r = &clean[0..2];
        let g = &clean[2..4];
        let b = &clean[4..6];
        format!("ff{}{}{}", b.to_ascii_lowercase(), g.to_ascii_lowercase(), r.to_ascii_lowercase())
    } else if clean.len() == 8 {
        clean.to_ascii_lowercase()
    } else {
        "ffffffff".to_string()
    }
}

fn cable_core_color(core: usize) -> Option<&'static str> {
    match core {
        12 => Some("00AAFF"),
        24 => Some("00FF00"),
        36 => Some("FF00FF"),
        48 => Some("AA00FF"),
        72 => Some("550000"),
        96 => Some("FF0000"),
        144 => Some("FFFF00"),
        288 => Some("FFAA00"),
        _ => None,
    }
}

fn fdt_core_color(core: usize) -> &'static str {
    match core {
        288 => "FFAA00",
        144 => "FFFF00",
        96 => "FF0000",
        72 => "550000",
        48 => "AA00FF",
        _ => "FFFF00",
    }
}

fn fat_core_color(core: usize) -> &'static str {
    match core {
        48 => "AA00FF",
        32 => "FF00FF",
        24 => "FF0000",
        16 => "FFFF00",
        8 => "00FF00",
        _ => "FFFF00",
    }
}

fn jc_core_color(core: usize) -> &'static str {
    match core {
        288 => "FFAA00",
        144 => "FFFF00",
        96 => "FF0000",
        72 => "550000",
        48 => "AA00FF",
        36 => "FF00FF",
        24 => "00FF00",
        _ => "00FF00",
    }
}

fn pole_preset_color_aabbggrr(ptype: &str) -> &'static str {
    match ptype {
        "7-2.5" => "ffff00aa",
        "7-3" => "ffffff00",
        "7-4" => "ff00ff00",
        "9-4" => "ff0000ff",
        _ => "ff00ff00",
    }
}

fn add_text_el(tree: &mut Tree, parent: NodeId, local: &str, text: &str) -> NodeId {
    let id = tree.create(kml_tag(local));
    tree.set_text(id, Some(text.to_string()));
    tree.append_child(parent, id);
    id
}

fn set_placemark_name(tree: &mut Tree, pm: NodeId, value: &str) {
    if let Some(n) = dom::child(tree, pm, "name") {
        tree.set_text(n, Some(value.to_string()));
    } else {
        let n = tree.create(kml_tag("name"));
        tree.set_text(n, Some(value.to_string()));
        tree.insert_child(pm, 0, n);
    }
}

fn remove_styles(tree: &mut Tree, pm: NodeId) {
    let to_remove: Vec<NodeId> = tree
        .children(pm)
        .into_iter()
        .filter(|&c| {
            let loc = dom::local_name(tree.tag(c));
            loc == "Style" || loc == "styleUrl"
        })
        .collect();
    for c in to_remove {
        tree.remove(c);
    }
}

fn first_geom_index(tree: &Tree, pm: NodeId) -> usize {
    let kids = &tree.nodes[pm].as_ref().unwrap().children;
    for (idx, &c) in kids.iter().enumerate() {
        let loc = dom::local_name(tree.tag(c));
        if matches!(loc, "Point" | "LineString" | "Polygon" | "MultiGeometry") {
            return idx;
        }
    }
    kids.len()
}

fn set_preset_point_style(tree: &mut Tree, pm: NodeId, icon: &str, color_aabbggrr: &str) {
    remove_styles(tree, pm);
    let style = tree.create(kml_tag("Style"));
    let is_el = tree.create(kml_tag("IconStyle"));
    tree.append_child(style, is_el);
    add_text_el(tree, is_el, "color", color_aabbggrr);
    add_text_el(tree, is_el, "scale", ".8");
    let ic = tree.create(kml_tag("Icon"));
    tree.append_child(is_el, ic);
    add_text_el(tree, ic, "href", &format!("{ICON_BASE}{icon}"));
    let idx = first_geom_index(tree, pm);
    tree.insert_child(pm, idx, style);
}

fn ensure_folder_path(tree: &mut Tree, root: NodeId, path: &[String]) -> NodeId {
    let mut cur = root;
    for seg in path {
        let seg_trimmed = seg.trim();
        if seg_trimmed.is_empty() {
            continue;
        }
        let existing = dom::children(tree, cur, "Folder")
            .into_iter()
            .find(|&f| dom::txt(tree, f, "name").eq_ignore_ascii_case(seg_trimmed));
        if let Some(found) = existing {
            cur = found;
        } else {
            let f = tree.create(kml_tag("Folder"));
            add_text_el(tree, f, "name", seg_trimmed);
            tree.append_child(cur, f);
            cur = f;
        }
    }
    cur
}

fn remove_empty_folders(tree: &mut Tree, parent: NodeId) {
    for f in dom::children(tree, parent, "Folder") {
        remove_empty_folders(tree, f);
    }
    for f in dom::children(tree, parent, "Folder") {
        if dom::children(tree, f, "Folder").is_empty() && dom::children(tree, f, "Placemark").is_empty() {
            tree.remove(f);
        }
    }
}

fn level_order(name: &str) -> usize {
    match name.trim().to_ascii_uppercase().as_str() {
        "CLUSTER" => 0,
        "SUBFEEDER" => 1,
        "FEEDER" => 2,
        "REVIEW" => 3,
        _ => 99,
    }
}

fn sort_level_folders(tree: &mut Tree, root: NodeId) {
    let mut fs = dom::children(tree, root, "Folder");
    fs.sort_by(|&a, &b| {
        let na = dom::txt(tree, a, "name");
        let nb = dom::txt(tree, b, "name");
        level_order(na)
            .cmp(&level_order(nb))
            .then_with(|| na.cmp(nb))
    });
    for &f in &fs {
        tree.detach(f);
        tree.append_child(root, f);
    }
    for f in fs {
        let mut sub = dom::children(tree, f, "Folder");
        sub.sort_by(|&a, &b| dom::txt(tree, a, "name").cmp(dom::txt(tree, b, "name")));
        for &s in &sub {
            tree.detach(s);
            tree.append_child(f, s);
        }
    }
}

fn ownership_from_text(text: &str) -> &'static str {
    static RE_THIRD: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)(?:^|[^A-Z0-9])(3RD|THIRD|SHARING)(?:$|[^A-Z0-9])").unwrap());
    static RE_EX: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)(?:^|[^A-Z0-9])(EX|EXT|EXIST|EXISTING)(?:$|[^A-Z0-9])").unwrap());
    static RE_NEW: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)(?:^|[^A-Z0-9])NEW(?:$|[^A-Z0-9])").unwrap());
    let u = text.to_uppercase();
    if RE_THIRD.is_match(&u) {
        return "THIRD PARTY";
    }
    if RE_EX.is_match(&u) {
        return "EXISTING";
    }
    if RE_NEW.is_match(&u) {
        return "NEW";
    }
    ""
}

fn ownership_metadata(tree: &Tree, pm: NodeId) -> String {
    let Some(ext) = dom::child(tree, pm, "ExtendedData") else {
        return String::new();
    };
    for d in dom::children(tree, ext, "Data") {
        let k = tree.get(d, "name").unwrap_or("").trim().to_uppercase();
        if !matches!(k.as_str(), "OWNERSHIP_TYPE" | "OWNED TYPE" | "OWNERSHIP" | "STATUS ASSET" | "ASSET STATUS") {
            continue;
        }
        let val = dom::txt(tree, d, "value");
        let v = ownership_from_text(val);
        if !v.is_empty() {
            return v.to_string();
        }
        let raw = val.trim().to_uppercase();
        if matches!(raw.as_str(), "EXISTING" | "NEW" | "THIRD PARTY") {
            return raw;
        }
    }
    for sd in dom::descendants_by_local(tree, ext, "SimpleData") {
        let k = tree.get(sd, "name").unwrap_or("").trim().to_uppercase();
        if !matches!(k.as_str(), "OWNERSHIP_TYPE" | "OWNED TYPE" | "OWNERSHIP" | "STATUS ASSET" | "ASSET STATUS") {
            continue;
        }
        let raw = dom::el_text(tree, sd);
        let v = ownership_from_text(raw);
        if !v.is_empty() {
            return v.to_string();
        }
        let up = raw.trim().to_uppercase();
        if matches!(up.as_str(), "EXISTING" | "NEW" | "THIRD PARTY") {
            return up;
        }
    }
    String::new()
}

fn ownership_context(tree: &Tree, pm: NodeId, file_name: &str) -> String {
    static RE_POLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)POLE|TIANG").unwrap());
    static RE_MTI: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(?:^|\W)(MTI|EMR)(?:\W|$)").unwrap());
    let fp = dom::folders_path(tree, pm);
    for f in fp.iter().rev() {
        let v = ownership_from_text(f);
        if !v.is_empty() {
            return v.to_string();
        }
    }
    let meta = ownership_metadata(tree, pm);
    if !meta.is_empty() {
        return meta;
    }
    let name = dom::txt(tree, pm, "name");
    let from_name = ownership_from_text(name);
    if !from_name.is_empty() {
        return from_name.to_string();
    }
    let from_file = ownership_from_text(file_name);
    if !from_file.is_empty() {
        return from_file.to_string();
    }
    let ctx = format!("{} / {}", fp.join(" / "), name).to_uppercase();
    if dom::has_geom(tree, pm, "Point") && RE_POLE.is_match(&ctx) {
        if RE_MTI.is_match(&ctx) {
            return "NEW".to_string();
        }
        return "EXISTING".to_string();
    }
    String::new()
}

fn owned_type_for(tree: &Tree, pm: NodeId, folder: &str) -> String {
    let o = ownership_context(tree, pm, "");
    if !o.is_empty() {
        return o;
    }
    if folder.starts_with("NEW POLE") {
        return "NEW".to_string();
    }
    if folder.starts_with("EXISTING POLE") {
        return "EXISTING".to_string();
    }
    String::new()
}

fn set_ownership_only(tree: &mut Tree, pm: NodeId, value: &str) {
    if value.is_empty() {
        return;
    }
    let ext = if let Some(e) = dom::child(tree, pm, "ExtendedData") {
        e
    } else {
        let e = tree.create(kml_tag("ExtendedData"));
        let idx = first_geom_index(tree, pm);
        tree.insert_child(pm, idx, e);
        e
    };
    let existing_d = dom::children(tree, ext, "Data")
        .into_iter()
        .find(|&d| tree.get(d, "name").unwrap_or("").trim().eq_ignore_ascii_case("OWNERSHIP_TYPE"));
    let d = if let Some(found) = existing_d {
        let kids = tree.children(found);
        for c in kids {
            tree.remove(c);
        }
        found
    } else {
        let new_d = tree.create(kml_tag("Data"));
        tree.set(new_d, "name", "OWNERSHIP_TYPE");
        tree.append_child(ext, new_d);
        new_d
    };
    add_text_el(tree, d, "value", value);
}

fn is_existing_context(s: &str) -> bool {
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:^|[^A-Z0-9])(EX|EXT|EXIST|EXISTING|PARTNER|SHARING|3RD|THIRD)(?:$|[^A-Z0-9])").unwrap()
    });
    RE.is_match(s)
}

fn apply_point_style(tree: &mut Tree, pm: NodeId, folder: &str, ownership: &str) {
    if folder == "SLACK HANGER" {
        return;
    }
    static RE_UNCOVER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)UNCOVER|NOT\s*COVER").unwrap());
    let nm = dom::txt(tree, pm, "name").to_string();
    let core = ac::core_from_item(tree, pm).0;
    let own = if ownership.is_empty() {
        owned_type_for(tree, pm, folder)
    } else {
        ownership.to_string()
    };
    let existing = own == "EXISTING" || own == "THIRD PARTY" || is_existing_context(&format!("{nm} {folder}"));

    let mut icon = "placemark_circle.png";
    let mut color = "FFFFFF";
    if folder == "POP" {
        icon = "ranger_station.png";
    } else if folder == "FDT" {
        icon = "cross-hairs.png";
        color = if existing { "FFFFFF" } else { fdt_core_color(core) };
    } else if folder == "FAT" {
        icon = "triangle.png";
        color = if existing { "FFFFFF" } else { fat_core_color(core) };
    } else if folder == "CUSTOMER" {
        icon = "homegardenbusiness.png";
        color = if RE_UNCOVER.is_match(&nm) { "FF0000" } else { "00FF00" };
    } else if folder == "JOINT CLOSURE" {
        icon = "forbidden.png";
        color = if existing { "FFFFFF" } else { jc_core_color(core) };
    } else if folder == "HANDHOLE" {
        icon = "square.png";
        color = "FFAA00";
    } else if folder.starts_with("NEW POLE") {
        icon = "placemark_circle.png";
        color = if folder.ends_with("7-2.5") {
            "AA00FF"
        } else if folder.ends_with("7-3") {
            "00FFFF"
        } else if folder.ends_with("9-4") {
            "FF0000"
        } else {
            "00FF00"
        };
    } else if folder.starts_with("EXISTING POLE") {
        icon = "placemark_circle.png";
        color = "FFFFFF";
    }
    set_preset_point_style(tree, pm, icon, &rgb_kml(color));
}

fn apply_line_style(
    tree: &mut Tree,
    pm: NodeId,
    core: usize,
    original: &bridge::LineStyleInfo,
    ownership: &str,
) {
    remove_styles(tree, pm);
    let style = tree.create(kml_tag("Style"));
    let ls = tree.create(kml_tag("LineStyle"));
    tree.append_child(style, ls);
    let own = if ownership.is_empty() {
        owned_type_for(tree, pm, "")
    } else {
        ownership.to_string()
    };
    let existing = own == "EXISTING" || own == "THIRD PARTY";
    let color = if existing {
        rgb_kml("FFFFFF")
    } else if core > 0 {
        rgb_kml(cable_core_color(core).unwrap_or("00FF00"))
    } else if !original.color.is_empty() {
        original.color.clone()
    } else {
        rgb_kml("FFFFFF")
    };
    add_text_el(tree, ls, "color", &color);
    add_text_el(tree, ls, "width", "3");
    let idx = first_geom_index(tree, pm);
    tree.insert_child(pm, idx, style);
}

fn apply_utility_line_style(
    tree: &mut Tree,
    pm: NodeId,
    utility: &bridge::UtilityAudit,
    original: &bridge::LineStyleInfo,
) {
    remove_styles(tree, pm);
    let style = tree.create(kml_tag("Style"));
    let ls = tree.create(kml_tag("LineStyle"));
    tree.append_child(style, ls);
    let rgb = if utility.kind == "SEWER" {
        "00FFFF"
    } else if utility.sub_type == "32/28" {
        "FF00FF"
    } else if utility.sub_type == "40/34" {
        "FF0000"
    } else {
        ""
    };
    let color = if !rgb.is_empty() {
        format!("4d{}", &rgb_kml(rgb)[2..])
    } else if !original.color.is_empty() {
        original.color.clone()
    } else {
        rgb_kml("FFFFFF")
    };
    let width = if utility.kind == "SEWER" {
        "20"
    } else if !utility.sub_type.is_empty() {
        "10"
    } else if !original.width.is_empty() {
        original.width.as_str()
    } else {
        "10"
    };
    add_text_el(tree, ls, "color", &color);
    add_text_el(tree, ls, "width", width);
    let idx = first_geom_index(tree, pm);
    tree.insert_child(pm, idx, style);
}

fn point_coord_text(tree: &Tree, pm: NodeId) -> Option<String> {
    let pt = dom::first_descendant_by_local(tree, pm, "Point")?;
    let c = dom::child(tree, pt, "coordinates")?;
    let t = tree.text(c).unwrap_or("").trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

fn set_point_coords(tree: &mut Tree, pm: NodeId, coord_text: &str) -> bool {
    let Some(pt) = dom::first_descendant_by_local(tree, pm, "Point") else {
        return false;
    };
    if let Some(c) = dom::child(tree, pt, "coordinates") {
        tree.set_text(c, Some(coord_text.to_string()));
    } else {
        add_text_el(tree, pt, "coordinates", coord_text);
    }
    true
}

fn doc_root_folder(tree: &Tree) -> Option<(NodeId, NodeId)> {
    let doc_el = dom::document_root(tree);
    let root = dom::children(tree, doc_el, "Folder").into_iter().next()?;
    Some((doc_el, root))
}

fn is_slack_pm(tree: &Tree, pm: NodeId) -> bool {
    ac::ftth_asset_type(tree, pm) == "SLACK HANGER" || ac::is_slack_hanger(tree, pm)
}

fn unique_slack_name(base: &str, names: &mut HashSet<String>) -> String {
    let clean: String = base.split_whitespace().collect::<Vec<_>>().join(" ");
    let stem = if clean.is_empty() {
        "SLACK HANGER".to_string()
    } else {
        format!("{clean}-SLACK")
    };
    if names.insert(stem.clone()) {
        return stem;
    }
    let mut i = 2usize;
    loop {
        let cand = format!("{stem}-{i:02}");
        if names.insert(cand.clone()) {
            return cand;
        }
        i += 1;
    }
}

fn unique_pole_name(stem: &str, names: &mut HashSet<String>) -> String {
    let clean: String = stem.split_whitespace().collect::<Vec<_>>().join(" ");
    let base = if clean.is_empty() {
        "POLE".to_string()
    } else {
        format!("{clean}-POLE")
    };
    if names.insert(base.clone()) {
        return base;
    }
    let mut i = 2usize;
    loop {
        let cand = format!("{base}-{i:02}");
        if names.insert(cand.clone()) {
            return cand;
        }
        i += 1;
    }
}

fn line_name_from_sec(sec: usize) -> Option<String> {
    if sec == 0 || sec > 26 {
        return None;
    }
    let ch = (b'A' + (sec as u8 - 1)) as char;
    Some(format!("LINE {ch}"))
}

fn nearest_cable_sec(tree: &Tree, pm: NodeId, refs: &[ac::CableRef]) -> usize {
    let Some(pt) = dom::point_lon_lat(tree, pm) else {
        return 0;
    };
    let mut best = f64::INFINITY;
    let mut best_sec = 0usize;
    for r in refs {
        if r.pts.len() < 2 || r.sec == 0 {
            continue;
        }
        for &q in &r.pts {
            let d = dom::dist_meters(pt, q);
            if d.is_finite() && d < best {
                best = d;
                best_sec = r.sec;
            }
        }
    }
    best_sec
}

fn slack_target_path(
    tree: &Tree,
    pm: NodeId,
    refs: &[ac::CableRef],
    slack_index: &item_rules::SlackAnchorIndex,
    pms: &[NodeId],
) -> Vec<String> {
    let mut sec = 0usize;
    let mut level = String::new();
    if let Some(near) = bridge::nearest_cable_match(tree, pm, refs) {
        if near.sec > 0 {
            sec = near.sec;
        }
    }
    if sec == 0 {
        sec = nearest_cable_sec(tree, pm, refs);
    }
    if let Some(ll) = dom::point_lon_lat(tree, pm) {
        if let Some(c) = slack_index
            .clusters
            .iter()
            .filter(|a| dom::dist_meters(ll, a.point) <= SLACK_COLOCATION_M)
            .min_by(|a, b| {
                dom::dist_meters(ll, a.point)
                    .partial_cmp(&dom::dist_meters(ll, b.point))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
        {
            level = "CLUSTER".to_string();
            if c.sec > 0 {
                sec = c.sec;
            }
        } else if let Some(p) = slack_index
            .poles
            .iter()
            .filter(|a| dom::dist_meters(ll, a.point) <= SLACK_POLE_TOLERANCE_M)
            .min_by(|a, b| {
                dom::dist_meters(ll, a.point)
                    .partial_cmp(&dom::dist_meters(ll, b.point))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
        {
            level = p.level.clone();
            if p.sec > 0 {
                sec = p.sec;
            }
        }
    }
    if level.is_empty() {
        let r = bridge::resolve_asset_class(tree, pm, refs);
        if !r.level.is_empty() && r.level != "REVIEW" {
            level = r.level;
        }
    }
    if level.is_empty() {
        let p = bridge::existing_converted_path(tree, pm);
        if let Some(first) = p.first() {
            let lv = ac::canonical_asset_class_folder(&first.to_uppercase());
            if !lv.is_empty() {
                level = lv.to_string();
            }
        }
    }
    if level.is_empty() {
        return Vec::new();
    }
    if level == "CLUSTER" {
        if sec == 0 {
            if let Some(ll) = dom::point_lon_lat(tree, pm) {
                let mut best = f64::INFINITY;
                let mut best_sec = 0usize;
                for &a2 in pms {
                    if is_slack_pm(tree, a2) || !dom::has_geom(tree, a2, "Point") {
                        continue;
                    }
                    let asset = ac::ftth_asset_type(tree, a2);
                    if !matches!(asset.as_str(), "FDT" | "FAT" | "JOINT CLOSURE") {
                        continue;
                    }
                    let Some(l2) = dom::point_lon_lat(tree, a2) else {
                        continue;
                    };
                    let d = dom::dist_meters(ll, l2);
                    if d < best {
                        best = d;
                        let ns = nearest_cable_sec(tree, a2, refs);
                        best_sec = if ns > 0 { ns } else { ac::section_ftth(tree, a2) };
                    }
                }
                sec = best_sec;
            }
        }
        if sec == 0 {
            let secs: HashSet<usize> = refs.iter().map(|r| r.sec).filter(|&s| s > 0).collect();
            if secs.len() == 1 {
                sec = *secs.iter().next().unwrap();
            }
        }
        if sec == 0 {
            let p = bridge::existing_converted_path(tree, pm);
            if p.len() >= 3 && p[1].to_ascii_uppercase().starts_with("LINE ") {
                return vec!["CLUSTER".to_string(), p[1].clone(), "SLACK HANGER".to_string()];
            }
            return Vec::new();
        }
        let Some(line) = line_name_from_sec(sec) else {
            return Vec::new();
        };
        return vec!["CLUSTER".to_string(), line, "SLACK HANGER".to_string()];
    }
    if level == "FEEDER" || level == "SUBFEEDER" {
        return vec![level, "SLACK HANGER".to_string()];
    }
    Vec::new()
}

// ---- Post-pass 1: normalizeCableNamesInDocFtthV320 (v4.42 + v4.46 + v4.48) ----

fn is_unnamed_default_name(name: &str) -> bool {
    let t = name.trim();
    if t.is_empty() {
        return true;
    }
    let lower = t.to_ascii_lowercase();
    let base = if let Some(idx) = lower.find(" [") {
        lower[..idx].trim()
    } else {
        lower.as_str()
    };
    base.is_empty()
        || base == "untitled"
        || base == "untitled placemark"
        || base == "untitled-placemark"
        || base == "untitled polygon"
        || base == "untitled path"
        || base == "untitled point"
        || base == "(tanpa nama)"
        || base == "tanpa nama"
        || base == "no name"
        || base == "placemark"
        || base.starts_with("untitled")
}

fn cable_folder_level_v431(tree: &Tree, pm: NodeId) -> &'static str {
    for seg in dom::folders_path(tree, pm) {
        let lv = ac::canonical_asset_class_folder(&seg);
        if matches!(lv, "FEEDER" | "SUBFEEDER" | "CLUSTER") {
            return lv;
        }
    }
    ""
}

fn kml_color_to_rgb_hex(kml: &str) -> String {
    let s = kml.trim().trim_start_matches('#').to_uppercase();
    if s.len() == 8 {
        format!("{}{}{}", &s[6..8], &s[4..6], &s[2..4])
    } else if s.len() == 6 {
        s
    } else {
        String::new()
    }
}

fn style_core_cable_v336(tree: &Tree, pm: NodeId, styles: &dom::StyleIndex) -> usize {
    let src = bridge::source_line_style(tree, pm, styles);
    match kml_color_to_rgb_hex(&src.color).as_str() {
        "00AAFF" => 12,
        "00FF00" => 24,
        "FF00FF" => 36,
        "AA00FF" => 48,
        "550000" => 72,
        "FF0000" => 96,
        "FFFF00" => 144,
        "FFAA00" => 288,
        _ => 0,
    }
}

fn sibling_core_v445(tree: &Tree, pm: NodeId) -> usize {
    static RE_C: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)(?:^|-)(\d{1,3})C(?:-|$)").unwrap());
    static RE_S: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)(?:^|-)(\d{1,3})-S\d{1,3}(?:-|$)").unwrap());
    let mut node = tree.parent_of(pm);
    for _ in 0..3 {
        let Some(n) = node else { break };
        for sib in dom::placemarks(tree, n) {
            if sib == pm || !ac::is_cable(tree, sib) {
                continue;
            }
            let sn = dom::txt(tree, sib, "name");
            if let Some(cap) = RE_C.captures(sn).or_else(|| RE_S.captures(sn)) {
                if let Ok(c) = cap[1].parse::<usize>() {
                    if c > 0 {
                        return c;
                    }
                }
            }
        }
        node = tree.parent_of(n);
    }
    0
}

fn cable_spec_name(
    tree: &Tree,
    pm: NodeId,
    refs: &[ac::CableRef],
    styles: &dom::StyleIndex,
    all_pms: &[NodeId],
) -> String {
    static RE_CORE_TOK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)(?:^|[-_\s])\d{1,3}\s*C(?:$|[-_\s])").unwrap());
    static RE_TOPO_TOK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:^|[-_\s])(?:AE|UG|HB|AE&UG|AERIAL|UNDERGROUND|HYBRID)(?:$|[-_\s])").unwrap()
    });
    static RE_LEN_TOK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)(?:^|[-_\s])\d+(?:[.,]\d+)?\s*M(?:ETER)?(?:$|[-_\s])").unwrap());
    static RE_PLACEHOLDER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)X{2,}|TBD|PLACEHOLDER").unwrap());
    static RE_SEG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^S\d{1,3}$").unwrap());
    static RE_SEG_IN_NAME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)(?:^|-)(S\d{1,3})(?:-|$)").unwrap());
    static RE_TOPO_EXACT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^(?:AE|UG|AE&UG|HB|AERIAL|UNDERGROUND|HYBRID)$").unwrap());
    static RE_LEN_EXACT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^[0-9]+(?:[.,][0-9]+)?M$").unwrap());

    if !ac::is_cable(tree, pm) || ac::is_drop_wire(tree, pm) {
        return String::new();
    }
    let original = dom::txt(tree, pm, "name").trim();
    let upper = original.to_uppercase();
    let bogus = original.is_empty() || is_unnamed_default_name(original) || upper.starts_with("UNTITLED");
    let has_core = RE_CORE_TOK.is_match(&upper);
    let has_topo = RE_TOPO_TOK.is_match(&upper);
    let has_len = RE_LEN_TOK.is_match(&upper);
    let placeholder = RE_PLACEHOLDER.is_match(original);
    if !bogus && has_core && has_topo && has_len && !placeholder {
        return String::new();
    }

    let mut core = style_core_cable_v336(tree, pm, styles);
    if core == 0 {
        core = bridge::audit_core(tree, pm).core;
    }
    if core == 0 {
        core = ac::cable_core_ftth(tree, pm);
    }
    if core == 0 {
        core = sibling_core_v445(tree, pm);
    }
    if core == 0 {
        return String::new();
    }

    let topo_full = item_rules::resolve_topology(tree, pm, refs).value;
    let topo = match topo_full.to_uppercase().as_str() {
        "AERIAL" => "AE",
        "UNDERGROUND" => "UG",
        "HYBRID" => "AE&UG",
        _ => return String::new(),
    };

    let (mut len, _) = item_rules::cable_length_v320(tree, pm);
    if len <= 0.0 {
        let pts = dom::coord_list_ftth(tree, pm, "LineString");
        if pts.len() > 1 {
            let mut sum = 0.0;
            for i in 1..pts.len() {
                sum += dom::dist_meters(pts[i - 1], pts[i]);
            }
            len = sum;
        }
    }
    if len <= 0.0 {
        return String::new();
    }

    let tokens: Vec<&str> = original
        .split(|c: char| c == '-' || c == '_' || c.is_whitespace())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let is_core_tok = |t: &str| {
        let tu = t.to_uppercase();
        if let Some(num) = tu.strip_suffix('C') {
            if let Ok(v) = num.parse::<usize>() {
                return v == core;
            }
        }
        t.parse::<usize>().ok() == Some(core)
    };
    let core_idx = tokens.iter().position(|t| is_core_tok(t));
    let seg_idx = tokens.iter().position(|t| RE_SEG.is_match(t));

    let (raw_head, raw_rest) = if let Some(ci) = core_idx {
        (&tokens[..ci], &tokens[ci + 1..])
    } else if let Some(si) = seg_idx {
        (&tokens[..si], &tokens[si + 1..])
    } else {
        (&[][..], &[][..])
    };

    let is_generic = |t: &str| {
        matches!(
            t.to_uppercase().as_str(),
            "CABLE" | "KABEL" | "FO" | "LINE" | "JALUR" | "DISTRIBUTION" | "SUBDUCT" | "SEWER"
                | "SLACK" | "HANGER" | "TRENCH" | "BORING" | "MANUAL" | "MACHINE" | "OPEN"
                | "BOUNDARY" | "CLUSTER" | "FEEDER" | "SUBFEEDER" | "HP" | "COVER" | "DROP"
                | "WIRE" | "SLING"
        )
    };

    let head: Vec<&str> = raw_head
        .iter()
        .copied()
        .filter(|t| !is_core_tok(t) && !is_generic(t))
        .collect();
    let seg_tok_upper = seg_idx.map(|si| tokens[si].to_uppercase()).unwrap_or_default();
    let rest: Vec<&str> = raw_rest
        .iter()
        .copied()
        .filter(|t| {
            !bogus
                && !is_core_tok(t)
                && !is_generic(t)
                && !(seg_idx.is_some() && t.to_uppercase() == seg_tok_upper)
                && !RE_TOPO_EXACT.is_match(t)
                && !RE_LEN_EXACT.is_match(t)
        })
        .collect();

    let mut code = if !head.is_empty() { head.join("-") } else { String::new() };
    if !code.is_empty() && !code.chars().any(|c| c.is_ascii_digit()) {
        code.clear();
    }
    if code.is_empty() || RE_PLACEHOLDER.is_match(&code) {
        // Sibling fallback: find nearest cable with valid code
        if let Some(pts) = Some(dom::coord_list_ftth(tree, pm, "LineString")).filter(|p| !p.is_empty()) {
            let p0 = pts[0];
            let mut best = f64::INFINITY;
            for &opm in all_pms {
                if opm == pm || !ac::is_cable(tree, opm) {
                    continue;
                }
                let oc = ac::fdt_code_ftth(tree, opm);
                if oc.is_empty() || RE_PLACEHOLDER.is_match(&oc) {
                    continue;
                }
                if let Some(op) = dom::coord_list_ftth(tree, opm, "LineString").first().copied() {
                    let d = dom::dist_meters(p0, op);
                    if d < best {
                        best = d;
                        code = oc;
                    }
                }
            }
        }
    }
    if code.is_empty() || RE_PLACEHOLDER.is_match(&code) {
        return String::new();
    }

    let folder_lvl = cable_folder_level_v431(tree, pm);
    let is_feeder_cls = folder_lvl == "FEEDER" || folder_lvl == "SUBFEEDER" || core >= 36;
    let mut seg = String::new();
    if !is_feeder_cls {
        if let Some(si) = seg_idx {
            seg = tokens[si].to_uppercase();
        }
        if seg.is_empty() || RE_PLACEHOLDER.is_match(&seg) {
            if let Some(near) = bridge::nearest_cable_match(tree, pm, refs) {
                let near_name = if let Some(r) = refs.iter().find(|r| r.sec == near.sec && !r.code.is_empty()) {
                    dom::txt(tree, r.pm, "name")
                } else {
                    ""
                };
                if let Some(c) = RE_SEG_IN_NAME.captures(near_name) {
                    seg = c[1].to_uppercase();
                }
            }
        }
        if seg.is_empty() || RE_PLACEHOLDER.is_match(&seg) {
            return String::new();
        }
    }

    let rounded = (len * 100.0).round() / 100.0;
    let len_tok = if (rounded - rounded.round()).abs() < 1e-6 {
        format!("{}M", rounded.round() as i64)
    } else {
        format!("{}M", rounded.to_string().replace('.', ","))
    };

    let mut parts = if is_feeder_cls {
        vec![code, format!("{core}C"), topo.to_string(), len_tok]
    } else {
        vec![code, format!("{core}C"), seg, topo.to_string(), len_tok]
    };
    for r in rest {
        parts.push(r.to_string());
    }
    parts.join("-")
}

fn normalize_cable_names(tree: &mut Tree) {
    let _g = ac::begin_doc_cache(tree);
    let refs = ac::cable_refs_ftth(tree);
    let styles = dom::StyleIndex::build(tree);
    let pms = dom::placemarks(tree, tree.root);
    let mut updates = Vec::new();
    for &pm in &pms {
        let spec = cable_spec_name(tree, pm, &refs, &styles, &pms);
        if !spec.is_empty() && spec != dom::txt(tree, pm, "name") {
            updates.push((pm, spec));
        }
    }
    drop(_g);
    for (pm, spec) in updates {
        set_placemark_name(tree, pm, &spec);
    }
}

// ---- Post-pass 2: ftthFixSlackHangersV444 ----

fn fix_slack_hangers(tree: &mut Tree) {
    let _g = ac::begin_doc_cache(tree);
    let (_doc_el, root) = match doc_root_folder(tree) {
        Some(x) => x,
        None => return,
    };
    let refs = ac::cable_refs_ftth(tree);
    let styles = dom::StyleIndex::build(tree);
    let pms = dom::placemarks(tree, tree.root);
    let slack_index = bridge::settled_slack_anchor_index(tree, &refs);
    let dup_index = dup::build_duplicate_spatial_index(tree, &|pm| ac::ftth_asset_type(tree, pm));
    let mut dup_members: HashMap<String, Vec<NodeId>> = HashMap::new();
    for (&pm, k) in &dup_index {
        dup_members.entry(k.clone()).or_default().push(pm);
    }
    let mut dup_count: HashMap<String, usize> = HashMap::new();
    for k in dup_index.values() {
        *dup_count.entry(k.clone()).or_default() += 1;
    }

    struct Anchor {
        pm: NodeId,
        ll: (f64, f64),
        coord: String,
        name: String,
    }
    struct Slack {
        pm: NodeId,
        ll: (f64, f64),
    }

    let mut anchors = Vec::new();
    let mut slacks = Vec::new();
    let mut names = HashSet::new();

    for &pm in &pms {
        let nm = dom::txt(tree, pm, "name");
        if !nm.is_empty() {
            names.insert(nm.to_string());
        }
        if !dom::has_geom(tree, pm, "Point") {
            continue;
        }
        let asset = ac::ftth_asset_type(tree, pm);
        if matches!(asset.as_str(), "FDT" | "FAT" | "JOINT CLOSURE") {
            if let (Some(ll), Some(coord)) = (dom::point_lon_lat(tree, pm), point_coord_text(tree, pm)) {
                anchors.push(Anchor {
                    pm,
                    ll,
                    coord,
                    name: nm.to_string(),
                });
            }
        } else if asset == "SLACK HANGER" {
            if let Some(ll) = dom::point_lon_lat(tree, pm) {
                slacks.push(Slack { pm, ll });
            }
        }
    }

    if anchors.is_empty() {
        return;
    }

    for a in &anchors {
        if slacks.iter().any(|s| dom::dist_meters(a.ll, s.ll) <= SLACK_COLOCATION_M) {
            continue;
        }
        let mut cand_idx = None;
        for (idx, s) in slacks.iter().enumerate() {
            let free = !anchors
                .iter()
                .any(|o| o.pm != a.pm && dom::dist_meters(o.ll, s.ll) <= SLACK_COLOCATION_M);
            if free && dom::dist_meters(a.ll, s.ll) <= SLACK_FIX_RADIUS_M {
                cand_idx = Some(idx);
                break;
            }
        }
        if let Some(idx) = cand_idx {
            let spm = slacks[idx].pm;
            if set_point_coords(tree, spm, &a.coord) {
                slacks[idx].ll = a.ll;
                set_preset_point_style(tree, spm, "target.png", "ff0000ff");
                continue;
            }
        }

        let tp = bridge::existing_converted_path(tree, a.pm);
        let mut p = if !tp.is_empty() {
            tp
        } else {
            let v = item_rules::validate_item_ftth(
                tree,
                a.pm,
                &styles,
                &dup_index,
                &dup_members,
                &dup_count,
                &refs,
                &slack_index,
            );
            v.target_path
        };
        if p.is_empty() {
            continue;
        }
        let lv = ac::canonical_asset_class_folder(&p[0].to_uppercase());
        if lv.is_empty() || lv == "REVIEW" {
            continue;
        }
        if let Some(last) = p.last_mut() {
            *last = "SLACK HANGER".to_string();
        }
        if lv == "CLUSTER" {
            let ok = p.len() == 3 && p[1].to_uppercase().starts_with("LINE ");
            if !ok {
                let alt = slack_target_path(tree, a.pm, &refs, &slack_index, &pms);
                let alt_ok = alt.len() == 3
                    && alt[0].eq_ignore_ascii_case("CLUSTER")
                    && alt[1].to_uppercase().starts_with("LINE ")
                    && alt[2].eq_ignore_ascii_case("SLACK HANGER");
                if !alt_ok {
                    continue;
                }
                p = alt;
            }
        }

        let parent = ensure_folder_path(tree, root, &p);
        let pm_new = tree.create(kml_tag("Placemark"));
        let nm_new = unique_slack_name(&a.name, &mut names);
        set_placemark_name(tree, pm_new, &nm_new);
        let pt = tree.create(kml_tag("Point"));
        add_text_el(tree, pt, "coordinates", &a.coord);
        tree.append_child(pm_new, pt);
        set_preset_point_style(tree, pm_new, "target.png", "ff0000ff");
        tree.append_child(parent, pm_new);
        slacks.push(Slack { pm: pm_new, ll: a.ll });
    }
}

// ---- Post-pass 3: ftthPlaceSlacksV445 ----

fn place_slacks(tree: &mut Tree) {
    let _g = ac::begin_doc_cache(tree);
    let (_doc_el, root) = match doc_root_folder(tree) {
        Some(x) => x,
        None => return,
    };
    let refs = ac::cable_refs_ftth(tree);
    let slack_index = bridge::settled_slack_anchor_index(tree, &refs);
    let pms = dom::placemarks(tree, tree.root);
    let mut moves = Vec::new();
    for &pm in &pms {
        if !is_slack_pm(tree, pm) || !dom::has_geom(tree, pm, "Point") {
            continue;
        }
        let issues = item_rules::folder_structure_issues(tree, pm);
        if !issues.iter().any(|x| x.to_lowercase().contains("struktur folder")) {
            continue;
        }
        let p = slack_target_path(tree, pm, &refs, &slack_index, &pms);
        if !p.is_empty() {
            moves.push((pm, p));
        }
    }
    for (pm, p) in moves {
        let parent = ensure_folder_path(tree, root, &p);
        if tree.parent_of(pm) != Some(parent) {
            tree.detach(pm);
            tree.append_child(parent, pm);
        }
    }
}

// ---- Post-pass 4: ftthFixSlacksOnPolesV447 (+ v4.63) ----

fn slack_pole_level(tree: &Tree, pm: NodeId, refs: &[ac::CableRef]) -> String {
    let lv = bridge::resolve_asset_class(tree, pm, refs).level;
    if lv == "FEEDER" || lv == "SUBFEEDER" {
        return lv;
    }
    for seg in dom::folders_path(tree, pm) {
        let f = ac::canonical_asset_class_folder(&seg);
        if f == "FEEDER" || f == "SUBFEEDER" {
            return f.to_string();
        }
    }
    lv
}

fn fix_slacks_on_poles(tree: &mut Tree) {
    struct PolePt {
        ll: (f64, f64),
        level: String,
        coord: String,
    }
    struct AnchorPt {
        pm: NodeId,
        ll: (f64, f64),
        coord: String,
    }
    let mut slacks: Vec<(NodeId, String, (f64, f64))> = Vec::new();
    let mut all_slacks: Vec<(NodeId, (f64, f64))> = Vec::new();
    let mut poles: Vec<PolePt> = Vec::new();
    let mut anchors: Vec<AnchorPt> = Vec::new();
    {
        let _g = ac::begin_doc_cache(tree);
        let refs = ac::cable_refs_ftth(tree);
        let pms = dom::placemarks(tree, tree.root);
        for &pm in &pms {
            if !dom::has_geom(tree, pm, "Point") {
                continue;
            }
            let Some(ll) = dom::point_lon_lat(tree, pm) else {
                continue;
            };
            if is_slack_pm(tree, pm) {
                all_slacks.push((pm, ll));
                let level = slack_pole_level(tree, pm, &refs);
                if level == "FEEDER" || level == "SUBFEEDER" {
                    slacks.push((pm, level, ll));
                }
            }
            let asset = ac::ftth_asset_type(tree, pm);
            if asset == "POLE" {
                let Some(coord) = point_coord_text(tree, pm) else {
                    continue;
                };
                let alv = slack_pole_level(tree, pm, &refs);
                poles.push(PolePt { ll, level: alv, coord });
            } else if matches!(asset.as_str(), "FDT" | "FAT" | "JOINT CLOSURE") {
                let Some(coord) = point_coord_text(tree, pm) else {
                    continue;
                };
                anchors.push(AnchorPt { pm, ll, coord });
            }
        }
    }

    let is_occupied = |all_slacks: &[(NodeId, (f64, f64))], me: NodeId, target_ll: (f64, f64)| -> bool {
        all_slacks
            .iter()
            .any(|&(opm, oll)| opm != me && dom::dist_meters(oll, target_ll) <= SLACK_COLOCATION_M)
    };
    let update_slack_ll = |all_slacks: &mut [(NodeId, (f64, f64))], me: NodeId, new_ll: (f64, f64)| {
        if let Some(entry) = all_slacks.iter_mut().find(|(opm, _)| *opm == me) {
            entry.1 = new_ll;
        }
    };

    for (pm, level, ll) in slacks {
        let mut anchored = false;
        let mut best_pole: Option<(usize, f64)> = None;
        for (idx, p) in poles.iter().enumerate() {
            if p.level != level {
                continue;
            }
            let d = dom::dist_meters(ll, p.ll);
            if d <= SLACK_COLOCATION_M {
                anchored = true;
                break;
            }
            if d <= SLACK_POLE_TOLERANCE_M
                && !is_occupied(&all_slacks, pm, p.ll)
                && best_pole.is_none_or(|(_, bd)| d < bd)
            {
                best_pole = Some((idx, d));
            }
        }
        if anchored {
            continue;
        }
        let mut stick = false;
        let mut nearest_anchor: Option<(usize, f64)> = None;
        for (idx, a) in anchors.iter().enumerate() {
            if a.pm == pm {
                continue;
            }
            let d = dom::dist_meters(ll, a.ll);
            if d <= SLACK_COLOCATION_M {
                stick = true;
                break;
            }
            if !is_occupied(&all_slacks, pm, a.ll) && nearest_anchor.is_none_or(|(_, nd)| d < nd) {
                nearest_anchor = Some((idx, d));
            }
        }
        if stick {
            continue;
        }
        if let Some((bp_idx, _)) = best_pole {
            if set_point_coords(tree, pm, &poles[bp_idx].coord) {
                update_slack_ll(&mut all_slacks, pm, poles[bp_idx].ll);
            }
        } else if let Some((na_idx, nd)) = nearest_anchor {
            if nd <= SLACK_FIX_RADIUS_M && set_point_coords(tree, pm, &anchors[na_idx].coord) {
                update_slack_ll(&mut all_slacks, pm, anchors[na_idx].ll);
            }
        }
    }
}

// ---- Post-pass 5: ftthFixSlacksToPolesV453 (+ v4.66) ----

fn pole_is_new(tree: &Tree, pm: NodeId) -> bool {
    static RE_MTI: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(?:^|\W)(MTI|EMR)(?:\W|$)").unwrap());
    static RE_NEW_FOLDER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)(?:^|/)NEW POLE(?:\s|$|/)").unwrap());
    let s = ac::ftth_context(tree, pm);
    RE_MTI.is_match(&s) || RE_NEW_FOLDER.is_match(&s)
}

fn fix_slacks_to_poles(tree: &mut Tree) {
    let (_doc_el, root) = match doc_root_folder(tree) {
        Some(x) => x,
        None => return,
    };

    struct PoleEntry {
        pm: NodeId,
        ll: (f64, f64),
        coord: String,
        is_new: bool,
        ptype: String,
        raw_ptype: String,
        level: String,
        eligible: bool,
    }
    struct SlackEntry {
        pm: NodeId,
        ll: (f64, f64),
        level: String,
        coord: String,
        name: String,
    }

    let mut poles = Vec::new();
    let mut anchors: Vec<(NodeId, (f64, f64))> = Vec::new();
    let mut slack_entries: Vec<SlackEntry> = Vec::new();
    let mut names = HashSet::new();
    {
        let _g = ac::begin_doc_cache(tree);
        let refs = ac::cable_refs_ftth(tree);
        let pms = dom::placemarks(tree, tree.root);
        for &pm in &pms {
            let nm = dom::txt(tree, pm, "name");
            if !nm.is_empty() {
                names.insert(nm.to_string());
            }
            if !dom::has_geom(tree, pm, "Point") {
                continue;
            }
            let Some(ll) = dom::point_lon_lat(tree, pm) else { continue };
            if is_slack_pm(tree, pm) {
                if let Some(coord) = point_coord_text(tree, pm) {
                    let level = slack_pole_level(tree, pm, &refs);
                    slack_entries.push(SlackEntry {
                        pm,
                        ll,
                        level,
                        coord,
                        name: nm.to_string(),
                    });
                }
            }
            let asset = ac::ftth_asset_type(tree, pm);
            if matches!(asset.as_str(), "FDT" | "FAT" | "JOINT CLOSURE") {
                anchors.push((pm, ll));
            }
            if asset != "POLE" {
                continue;
            }
            let Some(coord) = point_coord_text(tree, pm) else { continue };
            let is_new = pole_is_new(tree, pm);
            let raw_ptype = ac::pole_type_strict_pm(tree, pm, "").to_string();
            let mut ptype = raw_ptype.clone();
            if ptype.is_empty() && is_new {
                ptype = "7-4".to_string();
            }
            let eligible = !ptype.is_empty();
            let level = slack_pole_level(tree, pm, &refs);
            poles.push(PoleEntry {
                pm,
                ll,
                coord,
                is_new,
                ptype,
                raw_ptype,
                level,
                eligible,
            });
        }
    }

    let mut slack_grid: HashMap<(i64, i64), Vec<usize>> = HashMap::with_capacity(slack_entries.len());
    let cell_of = |ll: (f64, f64)| -> (i64, i64) {
        ((ll.0 * 5000.0).floor() as i64, (ll.1 * 5000.0).floor() as i64)
    };
    for (i, s) in slack_entries.iter().enumerate() {
        slack_grid.entry(cell_of(s.ll)).or_default().push(i);
    }

    for s_idx in 0..slack_entries.len() {
        let level = slack_entries[s_idx].level.clone();
        if level != "FEEDER" && level != "SUBFEEDER" {
            continue;
        }
        let pm = slack_entries[s_idx].pm;
        let ll = slack_entries[s_idx].ll;

        // (1) Already at same-level pole <= 0.5m
        if let Some(anchor) = poles
            .iter()
            .find(|p| p.eligible && p.level == level && dom::dist_meters(ll, p.ll) <= 0.5)
        {
            set_preset_point_style(
                tree,
                pm,
                "target.png",
                if anchor.is_new { "ff0000ff" } else { "ffffffff" },
            );
            continue;
        }

        // (2) Snap to nearest unoccupied same-level pole <= 30m (unless stuck to FDT/FAT/JC <= 1m)
        let stick = anchors
            .iter()
            .any(|&(a, all)| a != pm && dom::dist_meters(ll, all) <= SLACK_COLOCATION_M);

        let mut best_idx = None;
        if stick {
            let near = poles.iter().any(|p| {
                p.eligible
                    && (p.level.is_empty() || p.level == level)
                    && dom::dist_meters(ll, p.ll) <= SLACK_POLE_TOLERANCE_M
            });
            if near {
                continue;
            }
        } else {
            let mut best_d = f64::INFINITY;
            for (idx, p) in poles.iter().enumerate() {
                if !p.eligible || (!p.level.is_empty() && p.level != level) {
                    continue;
                }
                let d = dom::dist_meters(ll, p.ll);
                if d > SLACK_POLE_SNAP_RADIUS_M {
                    continue;
                }
                let pc = cell_of(p.ll);
                let mut occupied = false;
                'cell_scan: for dx in -1..=1 {
                    for dy in -1..=1 {
                        if let Some(bucket) = slack_grid.get(&(pc.0 + dx, pc.1 + dy)) {
                            for &oi in bucket {
                                let o = &slack_entries[oi];
                                if o.pm != pm && dom::dist_meters(o.ll, p.ll) <= SLACK_COLOCATION_M {
                                    occupied = true;
                                    break 'cell_scan;
                                }
                            }
                        }
                    }
                }
                if !occupied && d < best_d {
                    best_d = d;
                    best_idx = Some(idx);
                }
            }
        }
        if let Some(idx) = best_idx {
            let coord = poles[idx].coord.clone();
            let new_ll = poles[idx].ll;
            let is_new = poles[idx].is_new;
            if set_point_coords(tree, pm, &coord) {
                let old_c = cell_of(slack_entries[s_idx].ll);
                let new_c = cell_of(new_ll);
                if old_c != new_c {
                    if let Some(v) = slack_grid.get_mut(&old_c) {
                        v.retain(|&i| i != s_idx);
                    }
                    slack_grid.entry(new_c).or_default().push(s_idx);
                }
                slack_entries[s_idx].ll = new_ll;
                slack_entries[s_idx].coord = coord;
                set_preset_point_style(tree, pm, "target.png", if is_new { "ff0000ff" } else { "ffffffff" });
            }
            continue;
        }

        let coord = slack_entries[s_idx].coord.clone();

        // (3) Existing pole <= 1.0m at slack point
        let existing_idx = poles
            .iter()
            .position(|p| p.pm != pm && dom::dist_meters(ll, p.ll) <= SLACK_COLOCATION_M);
        if let Some(ex_i) = existing_idx {
            let ex = poles[ex_i].pm;
            let e_new = poles[ex_i].is_new;
            let ex_level = poles[ex_i].level.clone();
            if ex_level == level {
                set_preset_point_style(tree, pm, "target.png", if e_new { "ff0000ff" } else { "ffffffff" });
                continue;
            }
            let ept = poles[ex_i].ll;
            let conflict = slack_entries.iter().any(|s| {
                s.pm != pm
                    && s.level == ex_level
                    && dom::dist_meters(ept, s.ll) <= SLACK_COLOCATION_M
            });
            if !conflict {
                let ptype = if poles[ex_i].raw_ptype.is_empty() {
                    "7-4".to_string()
                } else {
                    poles[ex_i].raw_ptype.clone()
                };
                let fname = format!("{}{}", if e_new { "NEW POLE " } else { "EXISTING POLE PARTNER " }, ptype);
                let parent = ensure_folder_path(tree, root, &[level.clone(), fname]);
                tree.detach(ex);
                tree.append_child(parent, ex);
                set_preset_point_style(
                    tree,
                    ex,
                    "placemark_circle.png",
                    if e_new { pole_preset_color_aabbggrr(&ptype) } else { "ffffffff" },
                );
                poles[ex_i].level = level.clone();
            }
            set_preset_point_style(tree, pm, "target.png", if e_new { "ff0000ff" } else { "ffffffff" });
            continue;
        }

        // (4) Create new pole at slack point
        let mut tp_idx = None;
        let mut td = f64::INFINITY;
        for (idx, p) in poles.iter().enumerate() {
            if !p.eligible {
                continue;
            }
            let d = dom::dist_meters(ll, p.ll);
            if d <= SLACK_POLE_TYPE_RADIUS_M && d < td {
                td = d;
                tp_idx = Some(idx);
            }
        }
        let is_new = tp_idx.map_or(true, |i| poles[i].is_new);
        let ptype = tp_idx
            .map(|i| poles[i].ptype.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "7-4".to_string());
        let fname = format!("{}{}", if is_new { "NEW POLE " } else { "EXISTING POLE PARTNER " }, ptype);
        let parent = ensure_folder_path(tree, root, &[level.clone(), fname]);
        static RE_SLACK_SUFFIX: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?i)-SLACK(?:-\d{1,2})?$").unwrap());
        let stem = RE_SLACK_SUFFIX.replace(&slack_entries[s_idx].name, "").trim().to_string();
        let pm_new = tree.create(kml_tag("Placemark"));
        let nm_new = unique_pole_name(&stem, &mut names);
        set_placemark_name(tree, pm_new, &nm_new);
        let pt = tree.create(kml_tag("Point"));
        add_text_el(tree, pt, "coordinates", &coord);
        tree.append_child(pm_new, pt);
        set_preset_point_style(
            tree,
            pm_new,
            "placemark_circle.png",
            if is_new { pole_preset_color_aabbggrr(&ptype) } else { "ffffffff" },
        );
        tree.append_child(parent, pm_new);
        poles.push(PoleEntry {
            pm: pm_new,
            ll,
            coord: coord.clone(),
            is_new,
            ptype: ptype.clone(),
            raw_ptype: ptype,
            level: level.clone(),
            eligible: true,
        });
        set_preset_point_style(tree, pm, "target.png", if is_new { "ff0000ff" } else { "ffffffff" });
    }
}

// ---- Post-pass 6 & 12: flatten & cleanup ----

fn flatten_project_wrapper(tree: &mut Tree) {
    let doc_el = dom::document_root(tree);
    for wrapper in dom::children(tree, doc_el, "Folder") {
        let kids = dom::children(tree, wrapper, "Folder");
        if kids.is_empty() {
            continue;
        }
        let has_level = kids
            .iter()
            .any(|&f| !ac::canonical_asset_class_folder(dom::txt(tree, f, "name")).is_empty());
        if !has_level {
            continue;
        }
        for f in kids {
            if !ac::canonical_asset_class_folder(dom::txt(tree, f, "name")).is_empty() {
                tree.detach(f);
                tree.append_child(doc_el, f);
            }
        }
        if dom::children(tree, wrapper, "Folder").is_empty()
            && dom::children(tree, wrapper, "Placemark").is_empty()
        {
            tree.remove(wrapper);
        }
    }
}

fn cleanup_empty_folders(tree: &mut Tree) {
    let doc_el = dom::document_root(tree);
    remove_empty_folders(tree, doc_el);
    sort_level_folders(tree, doc_el);
}

// ---- Post-pass 7: ftthSubfeederFolderingV451 ----

fn subfeeder_foldering(tree: &mut Tree) {
    let _g = ac::begin_doc_cache(tree);
    let doc_el = dom::document_root(tree);
    let pms = dom::placemarks(tree, tree.root);
    let mut cables: Vec<(NodeId, Vec<(f64, f64)>)> = Vec::new();
    for &pm in &pms {
        if !dom::has_geom(tree, pm, "LineString") || !ac::is_cable(tree, pm) || ac::is_drop_wire(tree, pm) {
            continue;
        }
        let mut core = ac::cable_core_ftth(tree, pm);
        if core == 0 {
            core = bridge::audit_core(tree, pm).core;
        }
        if core == 0 {
            core = ac::cable_core_ftth(tree, pm);
        }
        if core != 48 {
            continue;
        }
        let pts = dom::coord_list_ftth(tree, pm, "LineString");
        if pts.len() > 1 {
            cables.push((pm, pts));
        }
    }
    if cables.is_empty() {
        return;
    }
    drop(_g);
    let cable_parent = ensure_folder_path(tree, doc_el, &["SUBFEEDER".to_string(), "CABLE".to_string()]);
    for &(cpm, _) in &cables {
        tree.detach(cpm);
        tree.append_child(cable_parent, cpm);
    }
    let mut sub_moves: Vec<(NodeId, String)> = Vec::new();
    {
        let _g2 = ac::begin_doc_cache(tree);
        let refs = ac::cable_refs_ftth(tree);
        let styles = dom::StyleIndex::build(tree);
        let pms2 = dom::placemarks(tree, tree.root);
        let mut renames: Vec<(NodeId, String)> = Vec::new();
        for &(cpm, _) in &cables {
            let spec = cable_spec_name(tree, cpm, &refs, &styles, &pms2);
            if !spec.is_empty() && spec != dom::txt(tree, cpm, "name") {
                renames.push((cpm, spec));
            }
        }
        for (cpm, spec) in renames {
            set_placemark_name(tree, cpm, &spec);
        }
        for &pm in &pms2 {
            if ac::is_cable(tree, pm) {
                continue;
            }
            let has_geom = dom::has_geom(tree, pm, "Point")
                || dom::has_geom(tree, pm, "LineString")
                || dom::has_geom(tree, pm, "Polygon");
            if !has_geom {
                continue;
            }
            let fp = dom::folders_path(tree, pm);
            let under_cluster_or_sub = fp.iter().any(|part| {
                matches!(
                    ac::canonical_asset_class_folder(part),
                    "CLUSTER" | "SUBFEEDER"
                )
            });
            if under_cluster_or_sub {
                continue;
            }
            let asset = ac::ftth_asset_type(tree, pm);
            if asset.is_empty() || matches!(asset.as_str(), "OLT" | "FDT" | "FAT" | "CUSTOMER" | "BOUNDARY" | "UNKNOWN") {
                continue;
            }
            let leaf = bridge::expected_material_leaf_v362(tree, pm, "SUBFEEDER");
            if leaf.is_empty() {
                continue;
            }
            let pts = dom::coord_list_ftth(tree, pm, "Point")
                .into_iter()
                .chain(dom::coord_list_ftth(tree, pm, "LineString"))
                .collect::<Vec<_>>();
            if pts.is_empty() {
                continue;
            }
            let mut min_d = f64::INFINITY;
            for (_, ls) in &cables {
                for i in 1..ls.len() {
                    let a = ls[i - 1];
                    let b = ls[i];
                    let dx = b.0 - a.0;
                    let dy = b.1 - a.1;
                    let len2 = dx * dx + dy * dy;
                    for &p in &pts {
                        let proj = if len2 == 0.0 {
                            a
                        } else {
                            let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0);
                            (a.0 + t * dx, a.1 + t * dy)
                        };
                        let d = dom::dist_meters(p, proj);
                        if d < min_d {
                            min_d = d;
                        }
                    }
                }
            }
            if min_d <= SUBFEEDER_RADIUS_M {
                sub_moves.push((pm, leaf));
            }
        }
    }
    for (pm, leaf) in sub_moves {
        let parent = ensure_folder_path(tree, doc_el, &["SUBFEEDER".to_string(), leaf]);
        tree.detach(pm);
        tree.append_child(parent, pm);
    }
}

// ---- Post-pass 8: ftthDedupeSamePointV453 ----

fn dedupe_keeper_score(asset: &str, name: &str, idx: usize) -> (i32, usize) {
    static RE_FIXER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)-\s?POLE(?:-\d{1,2})?$").unwrap());
    static RE_FAT_LETTER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)-[A-Z]\d{2,3}$").unwrap());
    static RE_FDT_CODE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^[A-Z]{2,5}-[A-Z]{2,5}-[DF]\d{2}$").unwrap());

    let u = name.trim().to_uppercase();
    let mut score = 0i32;
    if !RE_FIXER.is_match(name) {
        score += 100;
    }
    if !u.is_empty() && !u.starts_with("NN") && !u.starts_with("UNTITLED") {
        score += 50;
    }
    match asset {
        "FAT" => {
            if RE_FAT_LETTER.is_match(name.trim()) {
                score += 40;
            }
        }
        "FDT" => {
            if RE_FDT_CODE.is_match(name.trim()) {
                score += 40;
            }
        }
        "JOINT CLOSURE" => {
            if u.contains("JB") && !u.starts_with("SL ") {
                score += 40;
            }
        }
        "SLACK HANGER" => {
            if u.ends_with("-SLACK") {
                score += 20;
            }
        }
        _ => {}
    }
    // Prefer higher score, then earlier document order (smaller idx)
    (score, usize::MAX - idx)
}

fn dedupe_same_point(tree: &mut Tree) {
    let to_remove: Vec<NodeId> = {
        let _g = ac::begin_doc_cache(tree);
        let dup_index = crate::validator::dup::build_duplicate_spatial_index(tree, &|pm| {
            ac::ftth_asset_type(tree, pm)
        });
        let mut groups: HashMap<String, Vec<(NodeId, String, String, usize)>> = HashMap::new();
        let pms = dom::placemarks(tree, tree.root);
        for (idx, &pm) in pms.iter().enumerate() {
            if let Some(key) = dup_index.get(&pm) {
                let asset = ac::ftth_asset_type(tree, pm).trim().to_uppercase();
                let nm = dom::txt(tree, pm, "name").trim().to_string();
                groups.entry(key.clone()).or_default().push((pm, asset, nm, idx));
            }
        }
        let mut rem = Vec::new();
        for (_key, members) in groups {
            if members.len() < 2 {
                continue;
            }
            let keeper_pm = members
                .iter()
                .max_by_key(|(_, asset, nm, idx)| dedupe_keeper_score(asset, nm, *idx))
                .map(|(pm, _, _, _)| *pm)
                .unwrap_or(members[0].0);
            for (pm, _, _, _) in members {
                if pm != keeper_pm {
                    rem.push(pm);
                }
            }
        }
        rem
    };
    for pm in to_remove {
        tree.remove(pm);
    }
}

// ---- Post-pass 9: ftthFixUnnamedPolesV455 ----

fn pole_title_case(raw: &str) -> String {
    static RE_ALLCAPS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Z][A-Z0-9.\-]*$").unwrap());
    let skip = ["NEW", "EXISTING", "POLE", "PARTNER", "BOUNDARY", "CLUSTER", "FEEDER", "SUBFEEDER", "CABLE", "UTILITY", "LINE"];
    raw.split_whitespace()
        .map(|w| {
            if w.len() > 1 && RE_ALLCAPS.is_match(w) && !skip.contains(&w) {
                w.to_string()
            } else {
                let mut chs = w.chars();
                match chs.next() {
                    Some(first) => format!("{}{}", first.to_uppercase(), chs.as_str().to_lowercase()),
                    None => String::new(),
                }
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn fix_unnamed_placemarks(tree: &mut Tree) {
    let _g = ac::begin_doc_cache(tree);
    static RE_POLE_LEAF: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^(?:NEW|EXISTING)\s+POLE\b").unwrap());
    let pms = dom::placemarks(tree, tree.root);
    let mut names: HashSet<String> = pms
        .iter()
        .map(|&pm| dom::txt(tree, pm, "name").to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let mut renames = Vec::new();
    for &pm in &pms {
        let nm = dom::txt(tree, pm, "name");
        if !nm.is_empty() && !is_unnamed_default_name(nm) {
            continue;
        }

        let folders = dom::folders_path(tree, pm);
        let leaf = folders.last().cloned().unwrap_or_default();
        let leaf_upper = leaf.to_ascii_uppercase();
        let in_folder = |keyword: &str| {
            folders.iter().any(|f| f.to_ascii_uppercase().contains(keyword))
        };

        let target_name = if leaf_upper.contains("HP COVER") || leaf_upper.contains("HP UNCOVER") || in_folder("HP COVER") || in_folder("HOMEPASS") {
            if leaf_upper.contains("HP UNCOVER") { "HP UNCOVER".to_string() } else { "HP COVER".to_string() }
        } else if leaf_upper.contains("SLACK") || in_folder("SLACK HANGER") {
            "SLACK".to_string()
        } else if leaf_upper.contains("BOUNDARY") || in_folder("BOUNDARY CLUSTER") {
            "BOUNDARY CLUSTER".to_string()
        } else if ac::ftth_asset_type(tree, pm) == "POLE" || leaf_upper.contains("POLE") || leaf_upper.contains("TIANG") {
            let pole_leaf = folders
                .iter()
                .rev()
                .find(|p| RE_POLE_LEAF.is_match(p.trim()))
                .cloned()
                .unwrap_or_else(|| {
                    let pf = bridge::pole_target_folder(tree, pm, "");
                    if !pf.is_empty() {
                        pf
                    } else {
                        let pt = ac::pole_type_strict_pm(tree, pm, "");
                        if !pt.is_empty() {
                            format!(
                                "{}{}",
                                if pole_is_new(tree, pm) { "NEW POLE " } else { "EXISTING POLE PARTNER " },
                                pt
                            )
                        } else {
                            "POLE".to_string()
                        }
                    }
                });
            pole_title_case(&pole_leaf)
        } else if leaf_upper.contains("HANDHOLE") || leaf_upper == "HH" {
            "HANDHOLE".to_string()
        } else if leaf_upper.contains("FAT") {
            "FAT".to_string()
        } else if leaf_upper == "FDT" {
            "FDT".to_string()
        } else if leaf_upper.contains("JOINT CLOSURE") || leaf_upper == "JC" {
            "JOINT CLOSURE".to_string()
        } else if leaf_upper == "OLT" {
            "OLT".to_string()
        } else if leaf_upper.contains("CABLE") {
            "CABLE".to_string()
        } else if leaf_upper.contains("SUBDUCT") {
            "SUBDUCT".to_string()
        } else if !leaf.is_empty() && leaf != "REVIEW" && leaf != "REVIEW_UNCLASSIFIED" {
            leaf.clone()
        } else {
            String::new()
        };

        if target_name.is_empty() {
            continue;
        }

        let mut target = target_name;
        if target.starts_with("NEW POLE") || target.starts_with("EXISTING POLE") || target == "POLE" {
            if names.contains(&target) {
                let mut i = 2usize;
                loop {
                    let cand = format!("{target}-{i:02}");
                    if !names.contains(&cand) {
                        target = cand;
                        break;
                    }
                    i += 1;
                }
            }
        }

        if target != nm {
            names.insert(target.clone());
            renames.push((pm, target));
        }
    }
    for (pm, target) in renames {
        set_placemark_name(tree, pm, &target);
    }
}

// ---- Post-pass 10: ftthMovePolygonsToBoundaryClusterV455 ----

fn default_boundary_style(tree: &mut Tree, pm: NodeId) {
    remove_styles(tree, pm);
    let style = tree.create(kml_tag("Style"));
    let ls = tree.create(kml_tag("LineStyle"));
    tree.append_child(style, ls);
    add_text_el(tree, ls, "color", "ffffffff");
    add_text_el(tree, ls, "width", "2");
    let ps = tree.create(kml_tag("PolyStyle"));
    tree.append_child(style, ps);
    add_text_el(tree, ps, "color", "7f2e5bd4");
    add_text_el(tree, ps, "outline", "1");
    add_text_el(tree, ps, "fill", "0");
    let idx = first_geom_index(tree, pm);
    tree.insert_child(pm, idx, style);
}

fn move_polygons_to_boundary_cluster(tree: &mut Tree) {
    let _g = ac::begin_doc_cache(tree);
    let doc_el = dom::document_root(tree);
    let target = ensure_folder_path(tree, doc_el, &["CLUSTER".to_string(), "BOUNDARY CLUSTER".to_string()]);
    let styles = dom::StyleIndex::build(tree);
    let pms = dom::placemarks(tree, tree.root);
    let mut to_style = Vec::new();
    let mut to_move = Vec::new();
    for pm in pms {
        if !dom::has_geom(tree, pm, "Polygon") {
            continue;
        }
        if !ac::boundary_style_renderable(tree, pm, &styles) {
            to_style.push(pm);
        }
        if tree.parent_of(pm) != Some(target) {
            to_move.push(pm);
        }
    }
    for pm in to_style {
        default_boundary_style(tree, pm);
    }
    for pm in to_move {
        tree.detach(pm);
        tree.append_child(target, pm);
    }
}

// ---- Post-pass 11: ftthFilterCompanyPolesV458 (+ v4.70) ----

fn contains_word_ascii_ci(haystack_low: &str, needle: &str) -> bool {
    let hb = haystack_low.as_bytes();
    let nb = needle.as_bytes();
    if nb.is_empty() || nb.len() > hb.len() {
        return false;
    }
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut i = 0;
    while i + nb.len() <= hb.len() {
        if &hb[i..i + nb.len()] == nb {
            let left_ok = i == 0 || !is_word(hb[i - 1]);
            let right_ok = i + nb.len() == hb.len() || !is_word(hb[i + nb.len()]);
            if left_ok && right_ok {
                return true;
            }
        }
        i += 1;
    }
    false
}

fn company_brand_v458(name: &str, leaf: &str) -> String {
    static RE_T7: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)t7\s*"?\s*"?(\d+)"?"#).unwrap());
    static RE_MTI: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(?:^|\W)(MTI|EMR)(?:\W|$)").unwrap());
    static RE_LN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bln\s*\d*\b").unwrap());
    static RE_BRAND_FOLDER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^EXISTING\s+POLE\s+([A-Za-z][A-Za-z0-9]*)(?:\s+(\d+(?:\.\d+)?-\d+(?:\.\d+)?))?$").unwrap()
    });
    let low = name.to_lowercase();
    let hit = |kws: &[&str]| -> bool {
        kws.iter().any(|&k| {
            if k.contains(' ') {
                low.contains(k)
            } else {
                contains_word_ascii_ci(&low, k)
            }
        })
    };
    if RE_T7.is_match(name) || low.contains("penanda") || hit(&["new pole", "np"]) {
        return String::new();
    }
    if RE_MTI.is_match(name) {
        return String::new();
    }
    let brands: [(&str, &[&str]); 6] = [
        ("TELKOM", &["telkom", "tlkm", "tel"]),
        ("PLN", &["pln", "pju"]),
        ("INDIHOME", &["indihome"]),
        ("LINKNET", &["linknet", "link net", "lingnet", "linket", "linmet", "ln"]),
        ("BIZNET", &["biznet", "biz net"]),
        ("FMI", &["fmi"]),
    ];
    for (b, kws) in brands {
        if hit(kws) {
            return b.to_string();
        }
    }
    if RE_LN.is_match(name) {
        return "LINKNET".to_string();
    }
    if let Some(c) = RE_BRAND_FOLDER.captures(leaf.trim()) {
        let b = c[1].to_uppercase();
        if !matches!(b.as_str(), "PARTNER" | "BOUNDARY" | "MTI" | "EMR") {
            return b;
        }
    }
    String::new()
}

fn filter_company_poles(tree: &mut Tree) {
    let _g = ac::begin_doc_cache(tree);
    static RE_BRAND_FOLDER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^EXISTING\s+POLE\s+([A-Za-z][A-Za-z0-9]*)(?:\s+(\d+(?:\.\d+)?-\d+(?:\.\d+)?))?$").unwrap()
    });
    static RE_OWN_BRAND: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)(?:^|\W)(MTI|EMR)(?:\W|$)").unwrap());
    let pms = dom::placemarks(tree, tree.root);
    let mut moves: Vec<(NodeId, NodeId, Vec<String>)> = Vec::new();
    for pm in pms {
        if !dom::has_geom(tree, pm, "Point") || ac::ftth_asset_type(tree, pm) != "POLE" {
            continue;
        }
        let mut chain = Vec::new();
        let mut cur = tree.parent_of(pm);
        while let Some(pid) = cur {
            if dom::local_name(tree.tag(pid)) == "Folder" {
                chain.push(pid);
            }
            cur = tree.parent_of(pid);
        }
        chain.reverse();
        let Some(li) = chain
            .iter()
            .position(|&fid| !ac::canonical_asset_class_folder(dom::txt(tree, fid, "name")).is_empty())
        else {
            continue;
        };
        let rel: Vec<String> = chain[li + 1..]
            .iter()
            .map(|&fid| dom::txt(tree, fid, "name").trim().to_string())
            .collect();
        let Some(leaf) = rel.last() else { continue };
        let brand = company_brand_v458(dom::txt(tree, pm, "name"), leaf);
        if brand.is_empty() {
            continue;
        }
        let mut ptype = RE_BRAND_FOLDER
            .captures(leaf)
            .and_then(|c| c.get(2).map(|m| m.as_str().to_string()))
            .unwrap_or_default();
        if ptype.is_empty() {
            ptype = ac::pole_type_strict_pm(tree, pm, "").to_string();
        }
        if ptype.is_empty() {
            ptype = "7-4".to_string();
        }
        if brand == "PLN" {
            ptype = "9-4".to_string();
        }
        let mut target = format!("EXISTING POLE PARTNER {ptype}");
        // v4.70: preserve MTI/EMR ownership family when context points to MTI/EMR
        let own = ownership_context(tree, pm, "");
        let ctx = ac::ftth_context(tree, pm);
        if own == "EXISTING" && RE_OWN_BRAND.is_match(&ctx) {
            if ctx.to_uppercase().contains("MTI") {
                target = format!("EXISTING POLE MTI {ptype}");
            } else {
                target = format!("EXISTING POLE EMR {ptype}");
            }
        }
        if leaf == &target {
            continue;
        }
        let mut sub_path = rel[..rel.len() - 1].to_vec();
        sub_path.push(target);
        moves.push((pm, chain[li], sub_path));
    }
    for (pm, level_el, sub_path) in moves {
        let parent = ensure_folder_path(tree, level_el, &sub_path);
        tree.detach(pm);
        tree.append_child(parent, pm);
    }
}

/// Pure Rust implementation of `buildConvertedDraftFtth` (Fix All).
pub fn build_converted_draft(src: &Tree, file_name: &str) -> Tree {
    let _guard = ac::begin_doc_cache(src);
    let raw_pname = ac::get_project_name(src, file_name);
    let project_name = if raw_pname.is_empty() {
        file_name.trim_end_matches(".kmz").trim_end_matches(".KMZ").to_string()
    } else {
        raw_pname
    };

    let mut out = Tree::new(kml_tag("kml"));
    out.prefixes = if src.prefixes.is_empty() {
        vec![(KML_NS.to_string(), String::new())]
    } else {
        src.prefixes.clone()
    };
    let doc_el = out.create(kml_tag("Document"));
    out.append_child(out.root, doc_el);
    add_text_el(&mut out, doc_el, "name", file_name);

    let source_doc = dom::document_root(src);
    for st in dom::children(src, source_doc, "Style") {
        let copied = out.copy_subtree_from(src, st);
        out.append_child(doc_el, copied);
    }
    for sm in dom::children(src, source_doc, "StyleMap") {
        let copied = out.copy_subtree_from(src, sm);
        out.append_child(doc_el, copied);
    }

    let project_root = out.create(kml_tag("Folder"));
    add_text_el(&mut out, project_root, "name", &project_name);
    out.append_child(doc_el, project_root);

    let styles = dom::StyleIndex::build(src);
    let refs = ac::cable_refs_ftth(src);
    let dup_index = dup::build_duplicate_spatial_index(src, &|pm| ac::ftth_asset_type(src, pm));
    let mut dup_members: HashMap<String, Vec<NodeId>> = HashMap::new();
    for (&pm, k) in &dup_index {
        dup_members.entry(k.clone()).or_default().push(pm);
    }
    let mut dup_count: HashMap<String, usize> = HashMap::new();
    for k in dup_index.values() {
        *dup_count.entry(k.clone()).or_default() += 1;
    }
    let slack_index = bridge::settled_slack_anchor_index(src, &refs);

    for source_pm in dom::placemarks(src, source_doc) {
        let val = item_rules::validate_item_ftth(
            src,
            source_pm,
            &styles,
            &dup_index,
            &dup_members,
            &dup_count,
            &refs,
            &slack_index,
        );
        let path = if !val.target_path.is_empty() {
            val.target_path
        } else {
            bridge::target_resolution(src, source_pm, &refs).path
        };
        let target = ensure_folder_path(&mut out, project_root, &path);
        let pm = out.copy_subtree_from(src, source_pm);
        let own = ownership_context(src, source_pm, file_name);
        set_ownership_only(&mut out, pm, &own);
        out.append_child(target, pm);

        if dom::has_geom(&out, pm, "Point") {
            let asset = ac::ftth_asset_type(src, source_pm);
            let folder = bridge::classify_lastmile(src, source_pm);
            let style_folder = if asset == "POLE" {
                let pf = bridge::pole_target_folder(src, source_pm, "");
                if pf.is_empty() { folder } else { pf }
            } else {
                folder
            };
            if !style_folder.is_empty() && style_folder != "REVIEW" {
                apply_point_style(&mut out, pm, &style_folder, &own);
            }
        } else if dom::has_geom(&out, pm, "LineString") {
            let original = bridge::source_line_style(src, source_pm, &styles);
            let utility = bridge::utility_audit(src, source_pm);
            if !utility.kind.is_empty() {
                apply_utility_line_style(&mut out, pm, &utility, &original);
            } else if ac::is_cable(src, source_pm) {
                let core = bridge::audit_core(src, source_pm).core;
                apply_line_style(&mut out, pm, core, &original, &own);
            }
        }
    }

    remove_empty_folders(&mut out, project_root);
    sort_level_folders(&mut out, project_root);
    drop(_guard);

    let prof = std::env::var_os("APV_PROFILE_FIX").is_some();
    macro_rules! step {
        ($name:expr, $call:expr) => {{
            let st = std::time::Instant::now();
            if prof { eprintln!("[fix_all] start {}", $name); }
            $call;
            if prof { eprintln!("[fix_all] done {} in {:.3}s", $name, st.elapsed().as_secs_f64()); }
        }};
    }

    // v4.42 - v4.58 post-passes
    step!("normalize_cable_names", normalize_cable_names(&mut out));
    step!("fix_slack_hangers", fix_slack_hangers(&mut out));
    step!("place_slacks", place_slacks(&mut out));
    step!("fix_slacks_on_poles", fix_slacks_on_poles(&mut out));
    step!("fix_slacks_to_poles", fix_slacks_to_poles(&mut out));
    step!("flatten_project_wrapper", flatten_project_wrapper(&mut out));
    step!("subfeeder_foldering", subfeeder_foldering(&mut out));
    step!("dedupe_same_point", dedupe_same_point(&mut out));
    step!("fix_unnamed_placemarks", fix_unnamed_placemarks(&mut out));
    step!("move_polygons_to_boundary_cluster", move_polygons_to_boundary_cluster(&mut out));
    step!("filter_company_poles", filter_company_poles(&mut out));
    step!("cleanup_empty_folders", cleanup_empty_folders(&mut out));

    out
}

pub fn fix_kmz_bytes(kmz_bytes: &[u8], file_name: &str) -> Result<(Vec<u8>, Tree), String> {
    if let Ok(mut archive) = ZipArchive::new(Cursor::new(kmz_bytes)) {
        let mut kml_index: Option<usize> = None;
        for i in 0..archive.len() {
            let entry = archive.by_index(i).map_err(|e| format!("zip entry: {e}"))?;
            let name = entry.name();
            if name.eq_ignore_ascii_case("doc.kml") {
                kml_index = Some(i);
                break;
            }
            if kml_index.is_none() && name.to_ascii_lowercase().ends_with(".kml") {
                kml_index = Some(i);
            }
        }
        let idx = kml_index.ok_or_else(|| "no .kml entry in KMZ".to_string())?;
        let mut kml_str = String::new();
        {
            let mut entry = archive.by_index(idx).map_err(|e| format!("zip entry: {e}"))?;
            entry
                .read_to_string(&mut kml_str)
                .map_err(|e| format!("kml utf8 read: {e}"))?;
        }
        let parsed = parse(&kml_str)?;
        let fixed_tree = build_converted_draft(&parsed.tree, file_name);
        let fixed_kml = to_string(&fixed_tree);

        let mut out_buf = Cursor::new(Vec::new());
        {
            let mut zw = ZipWriter::new(&mut out_buf);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            zw.start_file("doc.kml", opts).map_err(|e| format!("zip write: {e}"))?;
            zw.write_all(fixed_kml.as_bytes()).map_err(|e| format!("zip write: {e}"))?;

            for i in 0..archive.len() {
                if i == idx {
                    continue;
                }
                let mut entry = archive.by_index(i).map_err(|e| format!("zip entry: {e}"))?;
                if entry.is_dir() {
                    continue;
                }
                let name = entry.name().to_string();
                let mut data = Vec::new();
                entry.read_to_end(&mut data).map_err(|e| format!("zip read: {e}"))?;
                zw.start_file(&name, opts).map_err(|e| format!("zip write: {e}"))?;
                zw.write_all(&data).map_err(|e| format!("zip write: {e}"))?;
            }
            zw.finish().map_err(|e| format!("zip finish: {e}"))?;
        }
        return Ok((out_buf.into_inner(), fixed_tree));
    }

    let kml_str = std::str::from_utf8(kmz_bytes)
        .map_err(|e| format!("not a valid KMZ archive or UTF-8 KML: {e}"))?;
    let parsed = parse(kml_str)?;
    let fixed_tree = build_converted_draft(&parsed.tree, file_name);
    let fixed_kml = to_string(&fixed_tree);
    let mut out_buf = Cursor::new(Vec::new());
    {
        let mut zw = ZipWriter::new(&mut out_buf);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        zw.start_file("doc.kml", opts).map_err(|e| format!("zip write: {e}"))?;
        zw.write_all(fixed_kml.as_bytes()).map_err(|e| format!("zip write: {e}"))?;
        zw.finish().map_err(|e| format!("zip finish: {e}"))?;
    }
    Ok((out_buf.into_inner(), fixed_tree))
}
