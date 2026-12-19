// Bridge structs & helpers connecting assets_cables.rs and item_rules.rs.

use crate::kml::model::{NodeId, Tree};
pub use crate::validator::assets_cables::{
    boundary_style_renderable, cable_core_ftth as cable_core, canonical_asset_class_folder,
    classify_lastmile, detect_topology_fallback, existing_converted_level,
    fdt_code_ftth as fdt_code, folder_item_asset_class, ftth_asset_type, ftth_context,
    geometry_name, harvest_metadata, is_cable, is_converted_doc, is_drop_wire, kml_color_to_hex,
    metadata_level, pole_target_folder, pole_type_strict_pm, section_ftth, CableRef,
};
use crate::validator::assets_cables as ac;
use crate::validator::dom;
use crate::validator::dom::StyleIndex;
use crate::validator::dup;
use crate::validator::item_rules::{SlackAnchorIndex, SlackClusterAnchor, SlackPoleAnchor};
use regex::Regex;
use std::sync::LazyLock;

#[derive(Debug, Clone, Default)]
pub struct ResolvedAssetClass {
    pub level: String,
    pub sec: usize,
    pub code: String,
    pub source: String,
}

#[derive(Debug, Clone, Default)]
pub struct TargetResolution {
    pub path: Vec<String>,
    pub level: String,
    pub source: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default)]
pub struct CableStation {
    pub distance: f64,
}

#[derive(Debug, Clone, Default)]
pub struct NearestCableMatch {
    pub topology: String,
    pub sec: usize,
    pub level: String,
    pub distance_meters: Option<f64>,
}

#[derive(Debug, Clone, Default)]
pub struct CoreAudit {
    pub core: usize,
    pub source: String,
}

#[derive(Debug, Clone, Default)]
pub struct UtilityAudit {
    pub kind: String,
    pub sub_type: String,
}

#[derive(Debug, Clone, Default)]
pub struct RawCableLevel {
    pub level: String,
    pub anchor_conflict: bool,
    pub missing_olt: bool,
}

#[derive(Debug, Clone, Default)]
pub struct LineStyleInfo {
    pub color: String,
    pub width: String,
}

#[derive(Debug, Clone, Default)]
pub struct PointStyleInfo {
    pub icon: String,
    pub color: String,
    pub scale: String,
}

#[derive(Debug, Clone, Default)]
pub struct UtilityStyleInfo {
    pub rgb: String,
    pub alpha: String,
    pub width: f64,
}

#[derive(Debug, Clone, Default)]
pub struct DuplicateItemLabel {
    pub name: String,
    pub path: String,
}

pub fn audit_core(tree: &Tree, pm: NodeId) -> CoreAudit {
    let (core, source) = ac::audit_core(tree, pm);
    CoreAudit { core, source }
}

pub fn core_from_item(tree: &Tree, pm: NodeId) -> CoreAudit {
    let (core, source) = ac::core_from_item(tree, pm);
    CoreAudit { core, source }
}

pub fn utility_audit(tree: &Tree, pm: NodeId) -> UtilityAudit {
    let u = ac::utility_audit(tree, pm);
    UtilityAudit {
        kind: u.kind,
        sub_type: u.utility_type,
    }
}

pub fn source_line_style(tree: &Tree, pm: NodeId, idx: &StyleIndex) -> LineStyleInfo {
    let (color, width) = ac::source_line_style(tree, pm, idx);
    LineStyleInfo { color, width }
}

pub fn source_point_style(tree: &Tree, pm: NodeId, idx: &StyleIndex) -> PointStyleInfo {
    let (icon, color, scale) = ac::source_point_style(tree, pm, idx);
    PointStyleInfo { icon, color, scale }
}

pub fn raw_cable_level(tree: &Tree, pm: NodeId, _refs: &[CableRef]) -> RawCableLevel {
    let (level, _source) = ac::raw_cable_level_ftth(tree, pm);
    RawCableLevel {
        level,
        anchor_conflict: false,
        missing_olt: false,
    }
}

pub fn tube_from_cable_name(name: &str) -> usize {
    static RE1: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)(?:^|[^A-Z0-9])0*(\d{1,2})\s*T(?:UBE)?(?:$|[^A-Z0-9])").unwrap());
    static RE2: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)(?:^|[^A-Z0-9])T\s*0*(\d{1,2})(?:$|[^A-Z0-9])").unwrap());
    if let Some(c) = RE1.captures(name) {
        return c.get(1).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
    }
    if let Some(c) = RE2.captures(name) {
        return c.get(1).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
    }
    0
}

pub fn length_from_cable_name(name: &str) -> f64 {
    static RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)(?:^|[^A-Z0-9])([0-9]+(?:[.,][0-9]+)?)\s*(?:M|METER)(?:$|[^A-Z0-9])").unwrap());
    let mut last = 0.0;
    for c in RE.captures_iter(name) {
        if let Some(m) = c.get(1) {
            if let Ok(v) = m.as_str().replace(',', ".").parse::<f64>() {
                if v > 0.0 {
                    last = v;
                }
            }
        }
    }
    last
}

pub fn drop_wire_section(tree: &Tree, pm: NodeId) -> usize {
    let sec = section_ftth(tree, pm);
    if sec > 0 {
        return sec;
    }
    static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^LINE\s+([A-Z])(?:\s|$)").unwrap());
    for v in dom::folders_path(tree, pm).into_iter().rev() {
        let u = v.trim().to_uppercase();
        if let Some(c) = RE.captures(&u) {
            if let Some(ch) = c.get(1).and_then(|m| m.as_str().bytes().next()) {
                return (ch - b'A' + 1) as usize;
            }
        }
    }
    0
}

pub fn boundary_kind(tree: &Tree, pm: NodeId) -> &'static str {
    if !dom::has_geom(tree, pm, "Polygon") {
        return "";
    }
    let parts: Vec<String> = dom::folders_path(tree, pm)
        .into_iter()
        .map(|s| s.trim().to_uppercase())
        .collect();
    let start = parts.len().saturating_sub(4);
    let local = parts[start..].join(" / ");
    let name = dom::txt(tree, pm, "name").to_uppercase();
    let s = format!("{local} / {name}");
    static RE_FAT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"BOUNDARY\s*FAT|COVERAGE\s*FAT").unwrap());
    static RE_CL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"BOUNDARY\s*CLUSTER").unwrap());
    static RE_PERMIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"PERMIT\s*DONE").unwrap());
    if RE_FAT.is_match(&s) {
        return "BOUNDARY FAT";
    }
    if RE_CL.is_match(&s) || (parts.iter().any(|x| x == "BOUNDARY") && parts.iter().any(|x| RE_PERMIT.is_match(x))) {
        return "BOUNDARY CLUSTER";
    }
    "BOUNDARY"
}

pub fn standard_geometry_v362(asset: &str) -> &'static str {
    match asset {
        "OLT" | "FDT" | "FAT" | "CUSTOMER" | "POLE" | "JOINT CLOSURE" | "HANDHOLE" | "SLACK HANGER" => "Point",
        "CABLE" | "DROP WIRE" | "SLING WIRE" | "SUBDUCT" | "SEWER" | "OPEN TRENCHING" | "BORING MANUAL"
        | "BORING MACHINE" => "LineString",
        "BOUNDARY" => "Polygon",
        _ => "",
    }
}

pub fn same_folder_name_v362(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

pub fn expected_material_leaf_v362(tree: &Tree, pm: NodeId, level: &str) -> String {
    let asset = ftth_asset_type(tree, pm);
    let leaf = dom::folders_path(tree, pm)
        .into_iter()
        .map(|x| x.trim().to_string())
        .filter(|x| !x.is_empty())
        .last()
        .unwrap_or_default();
    match asset.as_str() {
        "OLT" => "OLT".to_string(),
        "FDT" => "FDT".to_string(),
        "FAT" => "FAT".to_string(),
        "CUSTOMER" => {
            let nm = dom::txt(tree, pm, "name").to_uppercase();
            if nm.contains("UNCOVER") || nm.contains("NOT COVER") {
                "HP UNCOVER".to_string()
            } else {
                let fp = dom::folders_path(tree, pm);
                if fp.iter().any(|x| x.trim().eq_ignore_ascii_case("HP UNCOVER")) {
                    "HP UNCOVER".to_string()
                } else {
                    "HP COVER".to_string()
                }
            }
        }
        "CABLE" => {
            if level == "CLUSTER" {
                "DISTRIBUTION CABLE".to_string()
            } else {
                "CABLE".to_string()
            }
        }
        "POLE" => {
            let p = pole_target_folder(tree, pm, "");
            if p.is_empty() { leaf } else { p }
        }
        "JOINT CLOSURE" => "JOINT CLOSURE".to_string(),
        "HANDHOLE" => ac::hh_output_folder_ftth(tree, pm),
        "SLACK HANGER" => "SLACK HANGER".to_string(),
        "DROP WIRE" => "DROP WIRE".to_string(),
        "SLING WIRE" => "SLING WIRE".to_string(),
        "SUBDUCT" => {
            let u = utility_audit(tree, pm);
            if u.sub_type.is_empty() { "SUBDUCT".to_string() } else { format!("SUBDUCT {}", u.sub_type) }
        }
        "SEWER" => "SEWER".to_string(),
        "OPEN TRENCHING" => "OPEN TRENCHING".to_string(),
        "BORING MANUAL" => "BORING MANUAL".to_string(),
        "BORING MACHINE" => "BORING MACHINE".to_string(),
        "BOUNDARY" => {
            let u = leaf.to_uppercase();
            if u == "BOUNDARY FAT" || u == "BOUNDARY CLUSTER" {
                return leaf;
            }
            let has_line = dom::folders_path(tree, pm)
                .into_iter()
                .any(|x| x.trim().to_uppercase().starts_with("LINE "));
            if has_line { "BOUNDARY FAT".to_string() } else { "BOUNDARY CLUSTER".to_string() }
        }
        _ => leaf,
    }
}

pub fn owned_type_for(tree: &Tree, pm: NodeId, folder: &str) -> &'static str {
    let md = ac::ownership_metadata(tree, pm);
    if !md.is_empty() {
        let m = ac::ownership_from_text(&md);
        if !m.is_empty() {
            return m;
        }
    }
    let ctx = format!("{} / {}", dom::folders_path(tree, pm).join(" / "), dom::txt(tree, pm, "name"));
    let from_ctx = ac::ownership_from_text(&ctx);
    if !from_ctx.is_empty() {
        return from_ctx;
    }
    if folder.starts_with("EXISTING POLE") {
        "EXISTING"
    } else if folder.starts_with("NEW POLE") {
        "NEW"
    } else {
        ""
    }
}

pub fn line_ownership_v362(tree: &Tree, pm: NodeId) -> String {
    let folder = classify_lastmile(tree, pm);
    let v = owned_type_for(tree, pm, &folder);
    if !v.is_empty() {
        return v.to_string();
    }
    for (k, val) in harvest_metadata(tree, pm) {
        if k.trim().eq_ignore_ascii_case("OWNERSHIP_TYPE") && !val.trim().is_empty() {
            return val.trim().to_uppercase();
        }
    }
    let ctx = ftth_context(tree, pm);
    if ac::ownership_from_text(&ctx) == "EXISTING" || ctx.contains("EXISTING") || ctx.contains("PARTNER") {
        "EXISTING".to_string()
    } else {
        "NEW".to_string()
    }
}

pub fn utility_actual_style_v362(tree: &Tree, pm: NodeId, idx: &StyleIndex) -> UtilityStyleInfo {
    let src = source_line_style(tree, pm, idx);
    let raw = src.color.trim_start_matches('#').to_uppercase();
    let alpha = if raw.chars().count() >= 8 { raw.chars().take(2).collect() } else { String::new() };
    let width = src.width.parse::<f64>().unwrap_or(f64::NAN);
    UtilityStyleInfo {
        rgb: kml_color_to_hex(&raw),
        alpha,
        width,
    }
}

pub fn expected_point_style(tree: &Tree, pm: NodeId, folder: &str) -> PointStyleInfo {
    let nm = dom::txt(tree, pm, "name");
    let core = core_from_item(tree, pm).core;
    let own = owned_type_for(tree, pm, folder);
    let existing = own == "EXISTING" || own == "THIRD PARTY" || !ac::ownership_from_text(&format!("{nm} {folder}")).is_empty();
    let mut icon = "placemark_circle.png".to_string();
    let mut color = "FFFFFF".to_string();
    if folder == "POP" {
        icon = "ranger_station.png".to_string();
    } else if folder == "FDT" {
        icon = "cross-hairs.png".to_string();
        color = if existing {
            "FFFFFF"
        } else {
            match core { 288 => "FFAA00", 144 => "FFFF00", 96 => "FF0000", 72 => "550000", 48 => "AA00FF", _ => "FFFF00" }
        }.to_string();
    } else if folder == "FAT" {
        icon = "triangle.png".to_string();
        color = if existing {
            "FFFFFF"
        } else {
            match core { 48 => "AA00FF", 32 => "FF00FF", 24 => "FF0000", 16 => "FFFF00", 8 => "00FF00", _ => "FFFF00" }
        }.to_string();
    } else if folder == "CUSTOMER" {
        icon = "homegardenbusiness.png".to_string();
        let u = nm.to_uppercase();
        color = if u.contains("UNCOVER") || u.contains("NOT COVER") { "FF0000" } else { "00FF00" }.to_string();
    } else if folder == "JOINT CLOSURE" {
        icon = "forbidden.png".to_string();
        color = if existing {
            "FFFFFF"
        } else {
            match core { 288 => "FFAA00", 144 => "FFFF00", 96 => "FF0000", 72 => "550000", 48 => "AA00FF", 36 => "FF00FF", 24 => "00FF00", _ => "00FF00" }
        }.to_string();
    } else if folder == "HANDHOLE" {
        icon = "square.png".to_string();
        color = "FFAA00".to_string();
    } else if folder.starts_with("NEW POLE") {
        icon = "placemark_circle.png".to_string();
        color = if folder.ends_with("7-2.5") { "AA00FF" } else if folder.ends_with("7-3") { "00FFFF" } else if folder.ends_with("9-4") { "FF0000" } else { "00FF00" }.to_string();
    } else if folder.starts_with("EXISTING POLE") {
        icon = "placemark_circle.png".to_string();
        color = "FFFFFF".to_string();
    }
    PointStyleInfo { icon, color, scale: ".8".to_string() }
}

pub fn nearest_cable_match(tree: &Tree, pm: NodeId, refs: &[CableRef]) -> Option<NearestCableMatch> {
    let pts = {
        let p = dom::coord_list_ftth(tree, pm, "Point");
        if !p.is_empty() { p } else { dom::coord_list_ftth(tree, pm, "LineString") }
    };
    if pts.is_empty() || refs.is_empty() {
        return None;
    }
    let sec = section_ftth(tree, pm);
    let code = fdt_code(tree, pm);
    let mut best = f64::INFINITY;
    let mut found: Option<&CableRef> = None;
    let mut strong = false;
    for r in refs {
        if r.pm == pm { continue; }
        if sec > 0 && r.sec > 0 && sec != r.sec { continue; }
        if !code.is_empty() && !r.code.is_empty() && code != r.code { continue; }
        let textual = (sec > 0 && r.sec > 0 && sec == r.sec) || (!code.is_empty() && !r.code.is_empty() && code == r.code);
        for &p in &pts {
            for w in r.pts.windows(2) {
                let d2 = dom::seg_dist2_ftth(p, w[0], w[1]);
                if d2 < best {
                    best = d2;
                    found = Some(r);
                    strong = textual;
                }
            }
        }
    }
    let r = found?;
    let probe = pts[0];
    let meters = r.pts.iter().map(|&q| dom::dist_meters(probe, q)).fold(f64::INFINITY, f64::min);
    if !strong && meters > 75.0 {
        return None;
    }
    Some(NearestCableMatch {
        topology: r.topology.clone(),
        sec: r.sec,
        level: r.level.clone(),
        distance_meters: Some(meters.round()),
    })
}

pub fn cable_station(tree: &Tree, pm: NodeId, refs: &[CableRef]) -> Option<CableStation> {
    nearest_cable_match(tree, pm, refs).and_then(|m| m.distance_meters.map(|distance| CableStation { distance }))
}

pub fn cable_ref_distance_meters(point: (f64, f64), r: &CableRef) -> Option<f64> {
    if r.pts.is_empty() {
        return None;
    }
    let mut best_m = f64::INFINITY;
    for &q in &r.pts {
        let m = dom::dist_meters(point, q);
        if m < best_m {
            best_m = m;
        }
    }
    for w in r.pts.windows(2) {
        let d2 = dom::seg_dist2_ftth(point, w[0], w[1]);
        let seg_m = d2.sqrt() * 111_320.0;
        if seg_m < best_m {
            best_m = seg_m;
        }
    }
    Some(best_m)
}

pub fn cable_level_capacity_issue(level: &str, core: usize) -> String {
    if core == 0 {
        return String::new();
    }
    let allowed: &[usize] = match level {
        "CLUSTER" => &[12, 24],
        "SUBFEEDER" => &[24, 36, 48, 96],
        "FEEDER" => &[96, 144, 288],
        _ => return String::new(),
    };
    if !allowed.contains(&core) {
        let list: Vec<String> = allowed.iter().map(|c| format!("{c}C")).collect();
        return format!("Cable {level} harus {} (aktual {core}C)", list.join("/"));
    }
    String::new()
}

pub fn converted_cable_anchor_issue() -> &'static str {
    ""
}

pub fn detect_conversion_state(tree: &Tree) -> &'static str {
    if is_converted_doc(tree) { "CONVERTED" } else { "SOURCE" }
}

pub fn existing_converted_path(tree: &Tree, pm: NodeId) -> Vec<String> {
    let parts = dom::folders_path(tree, pm);
    for (i, seg) in parts.iter().enumerate() {
        let lv = canonical_asset_class_folder(seg);
        if matches!(lv, "CLUSTER" | "SUBFEEDER" | "FEEDER" | "REVIEW") {
            let mut out = Vec::with_capacity(parts.len() - i);
            out.push(lv.to_string());
            out.extend(parts[i + 1..].iter().cloned());
            return out;
        }
    }
    Vec::new()
}

pub fn resolve_non_slack_asset_class(tree: &Tree, pm: NodeId, _refs: &[CableRef]) -> ResolvedAssetClass {
    let lv = existing_converted_level(tree, pm);
    if !lv.is_empty() && lv != "REVIEW" {
        return ResolvedAssetClass {
            level: lv,
            sec: section_ftth(tree, pm),
            code: fdt_code(tree, pm),
            source: "CONVERTED_FOLDER".to_string(),
        };
    }
    let ml = metadata_level(tree, pm);
    if !ml.is_empty() {
        return ResolvedAssetClass {
            level: ml,
            sec: section_ftth(tree, pm),
            code: fdt_code(tree, pm),
            source: "METADATA".to_string(),
        };
    }
    let fl = folder_item_asset_class(tree, pm);
    ResolvedAssetClass {
        level: if fl.is_empty() { "REVIEW".to_string() } else { fl },
        sec: section_ftth(tree, pm),
        code: fdt_code(tree, pm),
        source: "FOLDER".to_string(),
    }
}

pub fn resolve_asset_class(tree: &Tree, pm: NodeId, refs: &[CableRef]) -> ResolvedAssetClass {
    resolve_non_slack_asset_class(tree, pm, refs)
}

pub fn target_resolution(tree: &Tree, pm: NodeId, refs: &[CableRef]) -> TargetResolution {
    let existing = existing_converted_path(tree, pm);
    if !existing.is_empty() {
        let level = existing[0].clone();
        let reason = if level == "REVIEW" { "Item masih berada di folder REVIEW".to_string() } else { String::new() };
        return TargetResolution {
            path: existing,
            level,
            source: "CONVERTED_HIERARCHY".to_string(),
            reason,
        };
    }
    let r = resolve_asset_class(tree, pm, refs);
    let leaf = classify_lastmile(tree, pm);
    if r.level == "REVIEW" {
        return TargetResolution {
            path: vec!["REVIEW".to_string(), "UNCLASSIFIED".to_string(), leaf],
            level: "REVIEW".to_string(),
            source: r.source,
            reason: "Klasifikasi CLUSTER/SUBFEEDER/FEEDER belum dapat ditentukan".to_string(),
        };
    }
    TargetResolution {
        path: vec![r.level.clone(), leaf],
        level: r.level,
        source: r.source,
        reason: String::new(),
    }
}

pub fn settled_slack_anchor_index(tree: &Tree, refs: &[CableRef]) -> SlackAnchorIndex {
    let mut out = SlackAnchorIndex::default();
    for pm in dom::placemarks(tree, tree.root) {
        let asset = ftth_asset_type(tree, pm);
        if !matches!(asset.as_str(), "FDT" | "FAT" | "JOINT CLOSURE" | "POLE") {
            continue;
        }
        let Some(point) = dom::point_lon_lat(tree, pm) else { continue };
        let lv = resolve_non_slack_asset_class(tree, pm, refs);
        if lv.level == "REVIEW" {
            continue;
        }
        if matches!(asset.as_str(), "FDT" | "FAT" | "JOINT CLOSURE") && lv.level == "CLUSTER" {
            out.clusters.push(SlackClusterAnchor {
                pm,
                point,
                sec: if lv.sec > 0 { lv.sec } else { section_ftth(tree, pm) },
                code: if !lv.code.is_empty() { lv.code } else { fdt_code(tree, pm) },
                asset,
                distance_meters: 0.0,
            });
        } else if asset == "POLE" && (lv.level == "FEEDER" || lv.level == "SUBFEEDER") {
            out.poles.push(SlackPoleAnchor {
                point,
                level: lv.level,
                sec: lv.sec,
                code: lv.code,
                distance_meters: 0.0,
            });
        }
    }
    out
}

pub fn duplicate_asset_type(tree: &Tree, pm: NodeId) -> String {
    let t = ftth_asset_type(tree, pm);
    if !t.is_empty() && t != "UNKNOWN" && t != "REVIEW" {
        return t;
    }
    "UNKNOWN".to_string()
}

pub fn duplicate_key(tree: &Tree, pm: NodeId) -> String {
    if !dom::has_geom(tree, pm, "Point") {
        return String::new();
    }
    let idx = dup::build_duplicate_spatial_index(tree, &|id| ftth_asset_type(tree, id));
    dup::duplicate_key(&idx, pm).to_string()
}

pub fn duplicate_group_members(tree: &Tree, key: &str) -> Vec<NodeId> {
    if key.is_empty() {
        return Vec::new();
    }
    let idx = dup::build_duplicate_spatial_index(tree, &|id| ftth_asset_type(tree, id));
    dom::placemarks(tree, tree.root)
        .into_iter()
        .filter(|&pm| dup::duplicate_key(&idx, pm) == key)
        .collect()
}

pub fn duplicate_item_label(tree: &Tree, pm: NodeId) -> DuplicateItemLabel {
    let nm = dom::txt(tree, pm, "name");
    let fp = dom::folders_path(tree, pm).join(" / ");
    DuplicateItemLabel {
        name: if nm.is_empty() { "(tanpa nama)".to_string() } else { nm.to_string() },
        path: if fp.is_empty() { "(root)".to_string() } else { fp },
    }
}

pub fn get_topology_fallback(tree: &Tree) -> String {
    detect_topology_fallback(tree).to_string()
}
