// Port of validate_item_layers.js and item_helpers.js (up to V429, isLteRelocationV400 = false).

use crate::kml::model::{NodeId, Tree};
use crate::validator::bridge::*;
use crate::validator::dom::*;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

const SLACK_ANCHOR_TOLERANCE_M: f64 = 10.0;

#[derive(Debug, Clone, Default)]
pub struct ItemValidation {
    pub blocking: Vec<String>,
    pub auto_fix: Vec<String>,
    pub needs_metadata_update: bool,
    pub core: usize,
    pub asset_class: String,
    pub level: String,
    pub target_path: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct TopologyResult {
    pub value: String,
    pub source: String,
}

#[derive(Debug, Clone, Default)]
pub struct SlackClusterAnchor {
    pub pm: NodeId,
    pub point: (f64, f64),
    pub sec: usize,
    pub code: String,
    pub asset: String,
    pub distance_meters: f64,
}

#[derive(Debug, Clone, Default)]
pub struct SlackPoleAnchor {
    pub point: (f64, f64),
    pub level: String,
    pub sec: usize,
    pub code: String,
    pub distance_meters: f64,
}

#[derive(Debug, Clone, Default)]
pub struct SlackAnchorIndex {
    pub clusters: Vec<SlackClusterAnchor>,
    pub poles: Vec<SlackPoleAnchor>,
}

#[derive(Debug, Clone, Default)]
pub struct SettledSlackAnchors {
    pub cluster: Option<SlackClusterAnchor>,
    pub pole: Option<SlackPoleAnchor>,
    pub ambiguous_cluster: bool,
    pub ambiguous_pole: bool,
}

fn push_unique(list: &mut Vec<String>, item: String) {
    if !item.is_empty() && !list.iter().any(|x| x == &item) {
        list.push(item);
    }
}

fn dedupe_preserve_order(list: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::with_capacity(list.len());
    let mut out = Vec::with_capacity(list.len());
    for item in list {
        if seen.insert(item.clone()) {
            out.push(item);
        }
    }
    out
}

fn is_valid_cable_core(core: usize) -> bool {
    matches!(core, 12 | 24 | 36 | 48 | 72 | 96 | 144 | 288)
}

fn is_valid_fdt_core(core: usize) -> bool {
    matches!(core, 48 | 72 | 96 | 144 | 288)
}

fn is_valid_fat_core(core: usize) -> bool {
    matches!(core, 8 | 16 | 24 | 32 | 48)
}

fn is_valid_jc_core(core: usize) -> bool {
    matches!(core, 24 | 36 | 48 | 72 | 96 | 144 | 288)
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

pub fn expected_tube_from_core(core: usize) -> usize {
    match core {
        12 => 1,
        24 => 2,
        36 => 3,
        48 => 4,
        72 => 6,
        96 => 8,
        144 => 12,
        288 => 24,
        _ => 0,
    }
}

fn topology_code(value: &str) -> &'static str {
    match value.trim().to_uppercase().as_str() {
        "AERIAL" => "AE",
        "UNDERGROUND" => "UG",
        "HYBRID" => "HYBRID",
        _ => "",
    }
}

pub fn topology_explicit(tree: &Tree, pm: NodeId) -> TopologyResult {
    static RE_HYBRID: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)(?:^|\W)(HYBRID|AE\s*[&+/]\s*UG|UG\s*[&+/]\s*AE)(?:\W|$)").unwrap());
    static RE_UG: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:^|\W)(UNDERGROUND|UG|DUCT|SUBDUCT|HDPE|TRENCH|BORING|SEWER)(?:\W|$)")
            .unwrap()
    });
    static RE_AE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)(?:^|\W)(AERIAL|AE|OVERHEAD)(?:\W|$)").unwrap());

    let s = ftth_context(tree, pm);
    if RE_HYBRID.is_match(&s) {
        return TopologyResult {
            value: "HYBRID".to_string(),
            source: "ITEM".to_string(),
        };
    }
    if RE_UG.is_match(&s) {
        return TopologyResult {
            value: "UNDERGROUND".to_string(),
            source: "ITEM".to_string(),
        };
    }
    if RE_AE.is_match(&s) {
        return TopologyResult {
            value: "AERIAL".to_string(),
            source: "ITEM".to_string(),
        };
    }
    TopologyResult::default()
}

pub fn resolve_topology(tree: &Tree, pm: NodeId, refs: &[CableRef]) -> TopologyResult {
    let explicit = topology_explicit(tree, pm);
    if !explicit.value.is_empty() {
        return explicit;
    }
    if is_cable(tree, pm) && !is_drop_wire(tree, pm) {
        if let Some(r) = refs.iter().find(|r| r.pm == pm && !r.topology.is_empty()) {
            return TopologyResult {
                value: r.topology.clone(),
                source: "INFERRED".to_string(),
            };
        }
        return TopologyResult::default();
    }
    if is_drop_wire(tree, pm) {
        let sec = drop_wire_section(tree, pm);
        let code = fdt_code(tree, pm);
        let mut matched: Option<&CableRef> = None;
        if sec > 0 || !code.is_empty() {
            matched = refs.iter().find(|r| {
                (sec == 0 || r.sec == 0 || r.sec == sec)
                    && (code.is_empty() || r.code.is_empty() || r.code == code)
                    && !r.topology.is_empty()
            });
        }
        let owned_near;
        if matched.is_none() {
            owned_near = nearest_cable_match(tree, pm, refs);
            if let Some(ref m) = owned_near {
                if !m.topology.is_empty() {
                    let sec_tag = if m.sec > 0 {
                        format!(" S{:02}", m.sec)
                    } else {
                        String::new()
                    };
                    return TopologyResult {
                        value: m.topology.clone(),
                        source: format!("DROP_WIRE_CABLE_CONTEXT{}", sec_tag),
                    };
                }
            }
        } else if let Some(m) = matched {
            let sec_tag = if m.sec > 0 {
                format!(" S{:02}", m.sec)
            } else {
                String::new()
            };
            return TopologyResult {
                value: m.topology.clone(),
                source: format!("DROP_WIRE_CABLE_CONTEXT{}", sec_tag),
            };
        }
        return TopologyResult {
            value: get_topology_fallback(tree),
            source: "PROJECT_FALLBACK".to_string(),
        };
    }
    if let Some(near) = nearest_cable_match(tree, pm, refs) {
        if !near.topology.is_empty() {
            let sec_tag = if near.sec > 0 {
                format!(" S{:02}", near.sec)
            } else {
                String::new()
            };
            let dist_tag = near
                .distance_meters
                .map(|d| format!(" · {}m", d))
                .unwrap_or_default();
            return TopologyResult {
                value: near.topology,
                source: format!("ASSOCIATED_CABLE{}{}", sec_tag, dist_tag),
            };
        }
    }
    TopologyResult {
        value: get_topology_fallback(tree),
        source: "PROJECT_FALLBACK".to_string(),
    }
}

pub fn cable_length_v320(tree: &Tree, pm: NodeId) -> (f64, String) {
    static RE_LEN_KEY: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)(?:^|\b)(?:LENGTH|CABLE\s*LENGTH|PANJANG)(?:\b|$)").unwrap());

    let len = length_from_cable_name(txt(tree, pm, "name"));
    if len > 0.0 {
        return (len, "NAMA ITEM".to_string());
    }
    let len = length_from_cable_name(txt(tree, pm, "description"));
    if len > 0.0 {
        return (len, "DESCRIPTION".to_string());
    }
    for (k, v) in data_fields(tree, pm) {
        if !RE_LEN_KEY.is_match(&k) {
            continue;
        }
        let parsed = length_from_cable_name(&v);
        if parsed > 0.0 {
            return (parsed, format!("ATRIBUT {}", k));
        }
        if let Ok(n) = v.replace(',', ".").trim().parse::<f64>() {
            if n.is_finite() && n > 0.0 {
                return (n, format!("ATRIBUT {}", k));
            }
        }
    }
    (0.0, String::new())
}

pub fn is_converted_reclassification_issue(issue: &str) -> bool {
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)Level cable CLUSTER/SUBFEEDER/FEEDER|Klasifikasi CLUSTER/SUBFEEDER/FEEDER|Klasifikasi level belum dapat dikonfirmasi|Anchor cable conflict|Folder (?:CLUSTER|SUBFEEDER|FEEDER).*tidak sesuai klasifikasi|OLT/POP feeder belum ditemukan|Cable (?:FEEDER|SUBFEEDER|CLUSTER) harus",
        )
        .unwrap()
    });
    RE.is_match(issue)
}

pub fn conversion_state(tree: &Tree) -> &'static str {
    detect_conversion_state(tree)
}

pub fn is_slack_support_pole(tree: &Tree, pm: NodeId) -> bool {
    static RE_POLE_NAME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)(?:^|[-_\s])POLE(?:-\d+)?$").unwrap());
    static RE_POLE_LEAF: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^(?:(?:NEW|EXISTING)\s+)?POLE(?:\s|$)").unwrap());

    if !has_geom(tree, pm, "Point") || !RE_POLE_NAME.is_match(txt(tree, pm, "name")) {
        return false;
    }
    let path = folders_path(tree, pm);
    let leaf = path.last().map(|s| s.trim()).unwrap_or("");
    RE_POLE_LEAF.is_match(leaf)
}

pub fn is_slack_hanger(tree: &Tree, pm: NodeId) -> bool {
    static RE_SLACK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?:^|[^A-Z0-9])(?:SLACK|SLCK)(?:\s*HANGER)?(?:$|[^A-Z0-9])|SLACKHANGER|SLCKHANGER")
            .unwrap()
    });
    if !has_geom(tree, pm, "Point") || is_slack_support_pole(tree, pm) {
        return false;
    }
    let s = format!("{} / {}", folders_path(tree, pm).join(" / "), txt(tree, pm, "name")).to_uppercase();
    RE_SLACK.is_match(&s)
}

pub fn settled_slack_anchors(tree: &Tree, pm: NodeId, idx: &SlackAnchorIndex) -> SettledSlackAnchors {
    let mut out = SettledSlackAnchors::default();
    if !has_geom(tree, pm, "Point") {
        return out;
    }
    let Some(point) = point_lon_lat(tree, pm) else {
        return out;
    };

    let mut c_best: Option<SlackClusterAnchor> = None;
    let mut c_second: Option<SlackClusterAnchor> = None;
    for c in &idx.clusters {
        let d = dist_meters(point, c.point);
        if !d.is_finite() || d >= SLACK_ANCHOR_TOLERANCE_M {
            continue;
        }
        let mut cand = c.clone();
        cand.distance_meters = d;
        if c_best.as_ref().is_none_or(|b| d < b.distance_meters) {
            c_second = c_best;
            c_best = Some(cand);
        } else if c_second.as_ref().is_none_or(|s| d < s.distance_meters) {
            c_second = Some(cand);
        }
    }
    if let (Some(cb), Some(cs)) = (&c_best, &c_second) {
        let different_context = (cb.sec > 0 && cs.sec > 0 && cb.sec != cs.sec)
            || (!cb.code.is_empty() && !cs.code.is_empty() && cb.code != cs.code);
        if different_context && (cb.distance_meters - cs.distance_meters).abs() < 1.0 {
            out.ambiguous_cluster = true;
        } else {
            out.cluster = c_best;
        }
    } else {
        out.cluster = c_best;
    }

    let mut p_best: Option<SlackPoleAnchor> = None;
    let mut p_second: Option<SlackPoleAnchor> = None;
    for p in &idx.poles {
        let d = dist_meters(point, p.point);
        if !d.is_finite() || d >= SLACK_ANCHOR_TOLERANCE_M {
            continue;
        }
        let mut cand = p.clone();
        cand.distance_meters = d;
        if p_best.as_ref().is_none_or(|b| d < b.distance_meters) {
            p_second = p_best;
            p_best = Some(cand);
        } else if p_second.as_ref().is_none_or(|s| d < s.distance_meters) {
            p_second = Some(cand);
        }
    }
    if let (Some(pb), Some(ps)) = (&p_best, &p_second) {
        if pb.level != ps.level && (pb.distance_meters - ps.distance_meters).abs() < 1.0 {
            out.ambiguous_pole = true;
            out.pole = None;
        } else {
            out.pole = p_best;
        }
    } else {
        out.pole = p_best;
    }

    out
}

pub fn resolve_slack_after_settled(
    tree: &Tree,
    pm: NodeId,
    refs: &[CableRef],
    idx: &SlackAnchorIndex,
) -> ResolvedAssetClass {
    if conversion_state(tree) == "CONVERTED" {
        return resolve_non_slack_asset_class(tree, pm, refs);
    }
    let a = settled_slack_anchors(tree, pm, idx);
    if a.ambiguous_cluster {
        return ResolvedAssetClass {
            level: "REVIEW".to_string(),
            sec: 0,
            code: String::new(),
            source: "SLACK_AFTER_SETTLED_CLUSTER_CONFLICT".to_string(),
        };
    }
    if let Some(c) = a.cluster {
        let tag = c.asset.replace(' ', "_");
        return ResolvedAssetClass {
            level: "CLUSTER".to_string(),
            sec: c.sec,
            code: c.code,
            source: format!(
                "SLACK_AFTER_SETTLED_{} · {}m",
                tag,
                (c.distance_meters * 10.0).round() / 10.0
            ),
        };
    }
    if let Some(p) = a.pole {
        return ResolvedAssetClass {
            level: p.level.clone(),
            sec: p.sec,
            code: p.code,
            source: format!(
                "SLACK_AFTER_SETTLED_POLE_{} · {}m",
                p.level,
                (p.distance_meters * 10.0).round() / 10.0
            ),
        };
    }
    if a.ambiguous_pole {
        return ResolvedAssetClass {
            level: "REVIEW".to_string(),
            sec: 0,
            code: String::new(),
            source: "SLACK_AFTER_SETTLED_POLE_CONFLICT".to_string(),
        };
    }
    ResolvedAssetClass {
        level: "REVIEW".to_string(),
        sec: 0,
        code: String::new(),
        source: "SLACK_AFTER_SETTLED_NO_ANCHOR".to_string(),
    }
}

pub fn late_support_kind(tree: &Tree, pm: NodeId) -> &'static str {
    if is_slack_hanger(tree, pm) {
        return "SLACK HANGER";
    }
    let u = utility_audit(tree, pm);
    if u.kind == "SUBDUCT" {
        return "SUBDUCT";
    }
    if u.kind == "SEWER" {
        return "SEWER";
    }
    if has_geom(tree, pm, "Polygon") {
        return "BOUNDARY";
    }
    ""
}

pub fn slack_cluster_section(
    tree: &Tree,
    pm: NodeId,
    refs: &[CableRef],
    cluster_anchor: Option<&SlackClusterAnchor>,
) -> usize {
    if let Some(ca) = cluster_anchor {
        if ca.sec > 0 {
            return ca.sec;
        }
    }
    let sec = section_ftth(tree, pm);
    if sec > 0 {
        return sec;
    }
    let anchor_pm = cluster_anchor.map(|c| c.pm);
    if let Some(apm) = anchor_pm {
        let asec = section_ftth(tree, apm);
        if asec > 0 {
            return asec;
        }
    }

    let probe_pm = anchor_pm.unwrap_or(pm);
    let Some(point) = point_lon_lat(tree, probe_pm).or_else(|| point_lon_lat(tree, pm)) else {
        return 0;
    };
    let code = cluster_anchor
        .map(|c| c.code.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            let c = fdt_code(tree, probe_pm);
            if !c.is_empty() { c } else { fdt_code(tree, pm) }
        });

    let mut unique_secs = HashSet::new();
    for r in refs {
        if r.level != "CLUSTER" || r.sec == 0 {
            continue;
        }
        if !code.is_empty() && !r.code.is_empty() && !code.eq_ignore_ascii_case(&r.code) {
            continue;
        }
        if let Some(d) = cable_ref_distance_meters(point, r) {
            if d <= 10.0 {
                unique_secs.insert(r.sec);
            }
        }
    }
    if unique_secs.len() == 1 {
        return *unique_secs.iter().next().unwrap();
    }

    if let Some(near) =
        nearest_cable_match(tree, probe_pm, refs).or_else(|| nearest_cable_match(tree, pm, refs))
    {
        if near.level == "CLUSTER" && near.sec > 0 {
            return near.sec;
        }
    }
    0
}

pub fn duplicate_issue_detail(
    tree: &Tree,
    pm: NodeId,
    dup_index: &HashMap<NodeId, String>,
    dup_members: &HashMap<String, Vec<NodeId>>,
    dup_count: &HashMap<String, usize>,
) -> String {
    if !has_geom(tree, pm, "Point") {
        return String::new();
    }
    let key = dup_index.get(&pm).map(|s| s.as_str()).unwrap_or("");
    if key.is_empty() {
        return String::new();
    }
    let empty_vec = Vec::new();
    let members = dup_members.get(key).unwrap_or(&empty_vec);
    let count_val = dup_count.get(key).copied().unwrap_or(0);
    let total = count_val.max(members.len());
    if total <= 1 {
        return String::new();
    }
    let cur = duplicate_item_label(tree, pm);
    let others: Vec<NodeId> = members.iter().copied().filter(|&x| x != pm).collect();
    let shown: Vec<String> = others
        .iter()
        .take(3)
        .map(|&x| {
            let d = duplicate_item_label(tree, x);
            format!("\"{}\" [{}]", d.name, d.path)
        })
        .collect();
    let more = if others.len() > 3 {
        format!(" +{} item lain", others.len() - 3)
    } else {
        String::new()
    };
    let tail = if shown.is_empty() {
        String::new()
    } else {
        format!(" | Duplikat dengan: {}{}", shown.join(" ; "), more)
    };
    format!(
        "Item duplikat — {} koordinat sama/dekat (<1 m) | Item: \"{}\" | Folder: {}{}",
        duplicate_asset_type(tree, pm),
        cur.name,
        cur.path,
        tail
    )
}

pub fn standard_item_issues(tree: &Tree, pm: NodeId) -> Vec<String> {
    let mut out = Vec::new();
    let asset = ftth_asset_type(tree, pm);
    let geom = geometry_name(tree, pm);
    let expected = standard_geometry_v362(&asset);
    if expected.is_empty() {
        let label = if asset.is_empty() { "UNKNOWN" } else { &asset };
        out.push(format!(
            "Standard item: material {} tidak termasuk material FTTH standard",
            label
        ));
        return out;
    }
    if geom != expected {
        out.push(format!(
            "Standard item: {} harus geometry {} (aktual {})",
            asset, expected, geom
        ));
    }
    out
}

pub fn folder_structure_issues(tree: &Tree, pm: NodeId) -> Vec<String> {
    static RE_LINE_GROUP: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^LINE\s+[A-Z](?:\s+FDT\s+\d+)?$").unwrap());
    static RE_CLUSTER_LOC: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)material CLUSTER harus berada di CLUSTER").unwrap());
    static RE_FEEDER_LOC: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)material (?:FEEDER|SUBFEEDER) harus langsung di").unwrap());
    static RE_LEAF_MISMATCH: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"folder material "(.+?)" tidak sesuai standard "(.+?)""#).unwrap());

    let mut out = Vec::new();
    let path: Vec<String> = folders_path(tree, pm)
        .into_iter()
        .map(|x| x.trim().to_string())
        .filter(|x| !x.is_empty())
        .collect();
    let upper: Vec<String> = path.iter().map(|x| x.to_uppercase()).collect();
    let li_opt = upper.iter().position(|x| !canonical_asset_class_folder(x).is_empty());

    let Some(li) = li_opt else {
        let inferred = folder_item_asset_class(tree, pm);
        let leaf = path.last().map(|s| s.as_str()).unwrap_or("");
        let expected = if !inferred.is_empty() {
            expected_material_leaf_v362(tree, pm, &inferred)
        } else {
            String::new()
        };
        if inferred.is_empty() {
            out.push("Struktur folder: asset class tidak dapat diinfer dari folder material".to_string());
        } else if !expected.is_empty() && !same_folder_name_v362(leaf, &expected) {
            out.push(format!(
                "Struktur folder: folder material \"{}\" tidak sesuai standard \"{}\" untuk {}",
                leaf, expected, inferred
            ));
        }
        return out;
    };

    let level = canonical_asset_class_folder(&upper[li]);
    let rel = &path[li + 1..];
    let asset = ftth_asset_type(tree, pm);

    if level == "REVIEW" {
        out.push("Struktur folder: item masih berada di REVIEW".to_string());
        return out;
    }
    if rel.is_empty() {
        out.push(format!(
            "Struktur folder: {} langsung berada di {} tanpa folder material",
            asset, level
        ));
        return out;
    }

    let leaf = rel.last().map(|s| s.as_str()).unwrap_or("");
    let expected = expected_material_leaf_v362(tree, pm, &level);
    if !expected.is_empty() && !same_folder_name_v362(leaf, &expected) {
        out.push(format!(
            "Struktur folder: folder material \"{}\" tidak sesuai standard \"{}\"",
            leaf, expected
        ));
    }

    if level == "CLUSTER" {
        if asset == "FDT"
            || (asset == "BOUNDARY" && expected.to_uppercase() == "BOUNDARY CLUSTER")
        {
            if rel.len() != 1 {
                let label = if asset == "FDT" {
                    "FDT"
                } else {
                    "BOUNDARY CLUSTER"
                };
                out.push(format!(
                    "Struktur folder: {} harus langsung di bawah CLUSTER",
                    label
                ));
            }
        } else if rel.len() != 2 || !RE_LINE_GROUP.is_match(&rel[0]) {
            out.push(
                "Struktur folder: material CLUSTER harus berada di CLUSTER / LINE X [FDT n] / MATERIAL"
                    .to_string(),
            );
        }
    } else if (level == "SUBFEEDER" || level == "FEEDER") && rel.len() != 1 {
        out.push(format!(
            "Struktur folder: material {} harus langsung di {} / MATERIAL tanpa LINE/subfolder tambahan",
            level, level
        ));
    }

    out = dedupe_preserve_order(out);
    if out.is_empty() {
        return out;
    }

    // V443: allow HP COVER subfolder depth for CLUSTER (LINE X / HP COVER / sub) and FEEDER/SUBFEEDER (HP COVER / sub).
    if let Some(hp_idx) = rel.iter().position(|x| x.eq_ignore_ascii_case("HP COVER")) {
        let hp_sub = if level == "CLUSTER" {
            hp_idx == 1 && rel.len() <= 3
        } else if level == "SUBFEEDER" || level == "FEEDER" {
            hp_idx == 0 && rel.len() <= 2
        } else {
            false
        };
        if hp_sub {
            out.retain(|s| {
                if RE_CLUSTER_LOC.is_match(s) || RE_FEEDER_LOC.is_match(s) {
                    return false;
                }
                if let Some(caps) = RE_LEAF_MISMATCH.captures(s) {
                    if let Some(exp) = caps.get(2) {
                        if same_folder_name_v362(&rel[hp_idx], exp.as_str()) {
                            return false;
                        }
                    }
                }
                true
            });
        }
    }
    out
}

pub fn legend_style_auto_fix(tree: &Tree, pm: NodeId, styles: &StyleIndex) -> Vec<String> {
    let mut out = Vec::new();
    let asset = ftth_asset_type(tree, pm);
    let geom = geometry_name(tree, pm);
    let folder = classify_lastmile(tree, pm);

    if asset == "SLACK HANGER" {
        return out;
    }

    if geom == "Point"
        && matches!(
            asset.as_str(),
            "OLT" | "FDT" | "FAT" | "CUSTOMER" | "POLE" | "JOINT CLOSURE" | "HANDHOLE"
        )
    {
        let actual = source_point_style(tree, pm, styles);
        let expected = expected_point_style(tree, pm, &folder);
        if actual.icon.is_empty() {
            out.push(format!(
                "Legend Style: icon {} kosong → {}",
                asset, expected.icon
            ));
        } else if !actual.icon.eq_ignore_ascii_case(&expected.icon) {
            out.push(format!(
                "Legend Style: icon {} {} → {}",
                asset, actual.icon, expected.icon
            ));
        }
        // V394: suppress "warna icon <asset> kosong → #FFFFFF".
        if actual.color.is_empty() {
            if !expected.color.eq_ignore_ascii_case("FFFFFF") {
                out.push(format!(
                    "Legend Style: warna icon {} kosong → #{}",
                    asset, expected.color
                ));
            }
        } else if !actual.color.eq_ignore_ascii_case(&expected.color) {
            out.push(format!(
                "Legend Style: warna icon {} #{} → #{}",
                asset, actual.color, expected.color
            ));
        }
        let scale = actual.scale.parse::<f64>().ok();
        if scale.is_none_or(|s| !s.is_finite() || (s - 0.8).abs() > 0.001) {
            let cur = if actual.scale.is_empty() {
                "kosong"
            } else {
                &actual.scale
            };
            out.push(format!("Legend Style: icon scale {} {} → 0.8", asset, cur));
        }
    }

    if asset == "CABLE" && geom == "LineString" && !is_drop_wire(tree, pm) {
        let src = source_line_style(tree, pm, styles);
        let actual = kml_color_to_hex(&src.color);
        let core = cable_core(tree, pm);
        let own = line_ownership_v362(tree, pm);
        let expected = if own == "EXISTING" || own == "THIRD PARTY" {
            "FFFFFF"
        } else {
            cable_core_color(core).unwrap_or("")
        };
        if !expected.is_empty() && actual != expected {
            let own_lbl = if own.is_empty() { "NEW" } else { &own };
            let core_lbl = if core > 0 {
                format!("{}C ", core)
            } else {
                String::new()
            };
            let act_lbl = if actual.is_empty() {
                "kosong".to_string()
            } else {
                format!("#{}", actual)
            };
            out.push(format!(
                "Warna cable: {} {}{} → #{}",
                own_lbl, core_lbl, act_lbl, expected
            ));
        }
        let width = src.width.parse::<f64>().ok();
        if width.is_none_or(|w| !w.is_finite() || (w - 3.0).abs() > 0.001) {
            let cur = if src.width.is_empty() {
                "kosong"
            } else {
                &src.width
            };
            out.push(format!(
                "Legend Style: LineStyle width cable {} → 3",
                cur
            ));
        }
    }

    let utility = utility_audit(tree, pm);
    if geom == "LineString" && !utility.kind.is_empty() {
        let (rgb, width) = if utility.kind == "SEWER" {
            ("00FFFF", 20.0)
        } else if utility.kind == "SUBDUCT" && utility.sub_type == "40/34" {
            ("FF0000", 10.0)
        } else if utility.kind == "SUBDUCT" && utility.sub_type == "32/28" {
            ("FF00FF", 10.0)
        } else {
            ("", 0.0)
        };
        if !rgb.is_empty() {
            let actual = utility_actual_style_v362(tree, pm, styles);
            let sub = if utility.sub_type.is_empty() {
                String::new()
            } else {
                format!(" {}", utility.sub_type)
            };
            if actual.rgb != rgb {
                let act = if actual.rgb.is_empty() {
                    "kosong".to_string()
                } else {
                    format!("#{}", actual.rgb)
                };
                out.push(format!(
                    "Legend Style: {}{} color {} → #{}",
                    utility.kind, sub, act, rgb
                ));
            }
            if actual.alpha != "4D" {
                out.push(format!(
                    "Legend Style: {}{} transparency → alpha 4D",
                    utility.kind, sub
                ));
            }
            if !actual.width.is_finite() || (actual.width - width).abs() > 0.001 {
                let act_w = if actual.width.is_finite() && actual.width > 0.0 {
                    format!("{}", actual.width)
                } else {
                    "kosong".to_string()
                };
                out.push(format!(
                    "Legend Style: {}{} width {} → {}",
                    utility.kind, sub, act_w, width
                ));
            }
        }
    }

    dedupe_preserve_order(out)
}

pub fn folder_order_issue_map(_tree: &Tree) -> HashMap<NodeId, Vec<String>> {
    // v3.72 removed folder order audit.
    HashMap::new()
}

pub fn is_unnamed_default_name(value: &str) -> bool {
    static PATTERNS: LazyLock<[Regex; 5]> = LazyLock::new(|| {
        [
            Regex::new(r"(?i)^untitled(\s+(placemark|path|polygon|point|line|folder|image\s*overlay))?[\s\-_.]*\d*$").unwrap(),
            Regex::new(r"(?i)^unnamed[\s\-_.]*\d*$").unwrap(),
            Regex::new(r"(?i)^no[\s\-_]*name[\s\-_.]*\d*$").unwrap(),
            Regex::new(r"(?i)^tanpa[\s\-_]*nama[\s\-_.]*\d*$").unwrap(),
            Regex::new(r"(?i)^new[\s\-_]+(placemark|path|polygon|point|line|folder)[\s\-_.]*\d*$").unwrap(),
        ]
    });
    let raw: String = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if raw.is_empty() {
        return false;
    }
    PATTERNS.iter().any(|re| re.is_match(&raw))
}

fn style_issue_signature(issue: &str) -> Option<String> {
    static RE_COLOR_1: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)warna icon\s+.+?\s+#([0-9A-F]{6})\s*[→>\-]+\s*#([0-9A-F]{6})").unwrap()
    });
    static RE_COLOR_2: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^Icon color\s+#([0-9A-F]{6})\s*[→>\-]+\s*#([0-9A-F]{6})").unwrap()
    });
    static RE_ICON_1: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)Legend Style:\s*icon\s+.+?\s+(\S+\.png)\s*[→>\-]+\s*(\S+\.png)").unwrap()
    });
    static RE_ICON_2: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^Icon\s+(\S+\.png)\s*[→>\-]+\s*(\S+\.png)").unwrap());

    let s = issue.trim();
    if let Some(c) = RE_COLOR_1.captures(s).or_else(|| RE_COLOR_2.captures(s)) {
        return Some(format!(
            "COLOR|{}|{}",
            c[1].to_uppercase(),
            c[2].to_uppercase()
        ));
    }
    if let Some(c) = RE_ICON_1.captures(s).or_else(|| RE_ICON_2.captures(s)) {
        return Some(format!(
            "ICON|{}|{}",
            c[1].to_lowercase(),
            c[2].to_lowercase()
        ));
    }
    None
}

pub fn dedupe_style_issues(list: Vec<String>) -> Vec<String> {
    let mut chosen: HashMap<String, usize> = HashMap::new();
    let mut out: Vec<String> = Vec::with_capacity(list.len());
    for issue in list {
        let Some(sig) = style_issue_signature(&issue) else {
            out.push(issue);
            continue;
        };
        if let Some(&prev) = chosen.get(&sig) {
            let is_legend = issue.to_ascii_lowercase().starts_with("legend style:");
            let prev_is_legend = out[prev].to_ascii_lowercase().starts_with("legend style:");
            if is_legend && !prev_is_legend {
                out[prev] = issue;
            }
        } else {
            chosen.insert(sig, out.length_compat());
            out.push(issue);
        }
    }
    out
}

trait VecLenExt {
    fn length_compat(&self) -> usize;
}
impl<T> VecLenExt for Vec<T> {
    #[inline]
    fn length_compat(&self) -> usize {
        self.len()
    }
}

pub fn validate_item_ftth(
    tree: &Tree,
    pm: NodeId,
    styles: &StyleIndex,
    dup_index: &HashMap<NodeId, String>,
    dup_members: &HashMap<String, Vec<NodeId>>,
    dup_count: &HashMap<String, usize>,
    refs: &[CableRef],
    slack_index: &SlackAnchorIndex,
) -> ItemValidation {
    static RE_INPUT_OPTIONAL_V377: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:Type.core cable kosong|Tube cable|Topology cable|Panjang cable dalam meter|(?:FDT|FAT|JOINT CLOSURE): info type.core tidak ditemukan)").unwrap()
    });
    static RE_SLACK_BLOCK_CLEAR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)Slack Hanger CLUSTER belum terkait LINE atau point FDT|Klasifikasi Slack Hanger belum dapat ditentukan|Anchor Slack ambigu|Anchor Slack belum ditemukan|Slack Hanger (?:FEEDER|SUBFEEDER) harus berada|Slack Hanger CLUSTER harus berada|LINE Slack Hanger CLUSTER belum dapat ditentukan|Section Slack Hanger CLUSTER belum jelas").unwrap()
    });
    static RE_LATE_SUPPORT_CLEAR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)Klasifikasi CLUSTER/SUBFEEDER/FEEDER belum dapat ditentukan|Section/LINE CLUSTER tidak dapat ditentukan|LINE Boundary FAT belum dapat ditentukan").unwrap()
    });
    static RE_BOUNDARY_CLEAR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)Klasifikasi CLUSTER/SUBFEEDER/FEEDER belum dapat ditentukan|Section/LINE CLUSTER tidak dapat ditentukan|Target folder material tidak dapat ditentukan").unwrap()
    });

    let mut blocking: Vec<String> = Vec::new();
    let mut auto_fix: Vec<String> = Vec::new();

    let folder = classify_lastmile(tree, pm);
    let asset = ftth_asset_type(tree, pm);
    let cable = is_cable(tree, pm);
    let drop_wire = is_drop_wire(tree, pm);
    let utility = utility_audit(tree, pm);
    let name = txt(tree, pm, "name");
    let core_info = if cable {
        audit_core(tree, pm)
    } else {
        core_from_item(tree, pm)
    };
    let core = core_info.core;
    let mut target = target_resolution(tree, pm, refs);

    // Base L981
    if name.is_empty() {
        blocking.push("Nama item kosong".to_string());
    }
    if cable {
        if core == 0 {
            blocking.push("Type/core cable kosong".to_string());
        } else if !is_valid_cable_core(core) {
            blocking.push(format!(
                "Core cable {}C tidak termasuk kapasitas standar",
                core
            ));
        }
        if tube_from_cable_name(name) == 0 {
            blocking.push("Tube cable (T) tidak ditemukan pada nama".to_string());
        }
        if topology_explicit(tree, pm).value.is_empty() {
            blocking.push("Topology cable (AE/UG/HYBRID) tidak ditemukan pada nama/metadata".to_string());
        }
        if length_from_cable_name(name) <= 0.0 {
            blocking.push("Panjang cable dalam meter (m) tidak ditemukan pada nama".to_string());
        }
        let src = source_line_style(tree, pm, styles);
        let actual = kml_color_to_hex(&src.color);
        if let Some(expected) = cable_core_color(core) {
            if core > 0 && actual != expected {
                let act_lbl = if actual.is_empty() {
                    "kosong".to_string()
                } else {
                    format!("#{}", actual)
                };
                auto_fix.push(format!(
                    "LineStyle color cable {}C: {} → #{}",
                    core, act_lbl, expected
                ));
            }
        }
        let width = src.width.parse::<f64>().ok();
        if width.is_none_or(|w| !w.is_finite() || (w - 3.0).abs() > 0.001) {
            let cur = if src.width.is_empty() {
                "kosong"
            } else {
                &src.width
            };
            auto_fix.push(format!("LineStyle width cable: {} → 3", cur));
        }
    } else if !utility.kind.is_empty() {
        if utility.kind == "SUBDUCT" && utility.sub_type.is_empty() {
            blocking.push(
                "Type subduct kosong/tidak standar (gunakan 40/34 atau 32/28)".to_string(),
            );
        }
        if !has_geom(tree, pm, "LineString") {
            blocking.push(format!("Geometry {} harus LineString", utility.kind));
        }
    }

    if matches!(folder.as_str(), "FDT" | "FAT" | "JOINT CLOSURE") {
        if core == 0 {
            blocking.push(format!(
                "{}: info type/core tidak ditemukan pada nama item / description",
                folder
            ));
        } else {
            let valid = match folder.as_str() {
                "FDT" => is_valid_fdt_core(core),
                "FAT" => is_valid_fat_core(core),
                _ => is_valid_jc_core(core),
            };
            if !valid {
                blocking.push(format!(
                    "{}: kapasitas {} CORE tidak termasuk standar",
                    folder, core
                ));
            }
        }
    }

    if asset == "POLE" && crate::validator::assets_cables::pole_type_strict(&crate::validator::assets_cables::ftth_context(tree, pm)).is_empty() {
        blocking.push("Type Pole tidak ditemukan pada nama/metadata".to_string());
    }

    if has_geom(tree, pm, "Point") {
        let dup_key = dup_index.get(&pm).map(|s| s.as_str()).unwrap_or("");
        if !dup_key.is_empty() {
            let n = dup_count.get(dup_key).copied().unwrap_or(0);
            if n > 1 {
                blocking.push(format!(
                    "Item duplikat — ada {} asset {} pada koordinat sama/dekat (<1 m)",
                    n,
                    duplicate_asset_type(tree, pm)
                ));
            }
        }
        if folder != "REVIEW" {
            let actual = source_point_style(tree, pm, styles);
            let expected = expected_point_style(tree, pm, &folder);
            if !actual.icon.is_empty() && !actual.icon.eq_ignore_ascii_case(&expected.icon) {
                auto_fix.push(format!("Icon {} → {}", actual.icon, expected.icon));
            }
            if !actual.color.is_empty() && actual.color != expected.color {
                auto_fix.push(format!("Icon color #{} → #{}", actual.color, expected.color));
            }
            if !actual.scale.is_empty() {
                if let (Ok(a_s), Ok(e_s)) = (actual.scale.parse::<f64>(), expected.scale.parse::<f64>()) {
                    if (a_s - e_s).abs() > 0.001 {
                        auto_fix.push(format!("Icon scale {} → {}", actual.scale, expected.scale));
                    }
                }
            }
        }
    }

    if target.path.first().map(|s| s.as_str()) == Some("REVIEW") && !target.reason.is_empty() {
        push_unique(&mut blocking, target.reason.clone());
    }

    // V313
    if cable {
        let lv = raw_cable_level(tree, pm, refs);
        let c = if core > 0 { core } else { cable_core(tree, pm) };
        if lv.anchor_conflict {
            push_unique(
                &mut blocking,
                "Anchor cable conflict: OLT/POP dan FAT sama-sama terkait".to_string(),
            );
        }
        let cap_issue = cable_level_capacity_issue(&lv.level, c);
        if !cap_issue.is_empty() {
            push_unique(&mut blocking, cap_issue);
        }
    }

    // V318
    if drop_wire {
        let t = target_resolution(tree, pm, refs);
        if !t.reason.is_empty() {
            push_unique(&mut blocking, t.reason.clone());
        }
        target.path = t.path;
        target.level = "CLUSTER".to_string();
    }

    // V320, V321, V323, V326 (non-drop-wire cables)
    if cable && !drop_wire {
        let (len_val, len_src) = cable_length_v320(tree, pm);
        if len_val > 0.0 {
            blocking.retain(|x| !x.starts_with("Panjang cable dalam meter"));
            if len_src != "NAMA ITEM" && !auto_fix.iter().any(|x| x.starts_with("Panjang cable ")) {
                auto_fix.push(format!(
                    "Panjang cable dari {} → {}m",
                    len_src,
                    (len_val * 100.0).round() / 100.0
                ));
            }
        }

        let c = if core > 0 {
            core
        } else {
            audit_core(tree, pm).core
        };
        let expected_t = expected_tube_from_core(c);
        let explicit_t = tube_from_cable_name(name);
        blocking.retain(|x| !x.starts_with("Tube cable (T) tidak ditemukan"));
        if c > 0 && expected_t > 0 && explicit_t > 0 && explicit_t != expected_t {
            push_unique(
                &mut blocking,
                format!(
                    "Tube cable {}T tidak sesuai core {}C (standar {}T)",
                    explicit_t, c, expected_t
                ),
            );
        }

        let resolved_topo = resolve_topology(tree, pm, refs);
        let explicit_topo = topology_explicit(tree, pm);
        let lv = raw_cable_level(tree, pm, refs);
        if !resolved_topo.value.is_empty() {
            blocking.retain(|x| !x.contains("Topology cable (AE/UG/HYBRID) tidak ditemukan"));
            if explicit_topo.value.is_empty()
                && !auto_fix.iter().any(|x| x.starts_with("Topology cable infer"))
            {
                let tc = topology_code(&resolved_topo.value);
                let lbl = if tc.is_empty() {
                    &resolved_topo.value
                } else {
                    tc
                };
                auto_fix.push(format!("Topology cable infer → {}", lbl));
            }
        }
        if lv.missing_olt {
            push_unique(&mut blocking, "OLT/POP feeder belum ditemukan".to_string());
        }

        target = target_resolution(tree, pm, refs);
        if target.level != "CLUSTER" {
            blocking.retain(|x| !x.contains("Section/LINE CLUSTER"));
        }
        if target.path.first().map(|s| s.as_str()) == Some("REVIEW") && !target.reason.is_empty() {
            push_unique(&mut blocking, target.reason.clone());
        }
    }

    // V328 converted hierarchy guard
    let conv_state = conversion_state(tree);
    if conv_state == "CONVERTED" {
        let actual = existing_converted_level(tree, pm);
        let existing = existing_converted_path(tree, pm);
        blocking.retain(|issue| !is_converted_reclassification_issue(issue));
        if !drop_wire && actual != "CLUSTER" {
            blocking.retain(|issue| !issue.to_ascii_lowercase().contains("section/line cluster"));
        }
        if !existing.is_empty() {
            target.level = if !actual.is_empty() {
                actual
            } else {
                existing[0].clone()
            };
            target.path = existing;
        }
    }

    // V328 ownership cable color
    let own = owned_type_for(tree, pm, &folder);
    if cable && !drop_wire && (own == "EXISTING" || own == "THIRD PARTY") {
        auto_fix.retain(|x| {
            !x.to_ascii_lowercase().starts_with("linestyle color cable ")
        });
        let src = source_line_style(tree, pm, styles);
        let actual = kml_color_to_hex(&src.color);
        if actual != "FFFFFF" {
            let act_lbl = if actual.is_empty() {
                "kosong".to_string()
            } else {
                format!("#{}", actual)
            };
            push_unique(
                &mut auto_fix,
                format!("LineStyle color {} cable: {} → #FFFFFF", own, act_lbl),
            );
        }
    }

    // V329 + V330 + V332 + V346 + V349 Slack Hanger
    if is_slack_hanger(tree, pm) {
        auto_fix.retain(|x| {
            let low = x.to_ascii_lowercase();
            !(low == "icon"
                || low.starts_with("icon ")
                || low.starts_with("icon color")
                || low.starts_with("icon scale"))
        });
        blocking.retain(|x| {
            let low = x.to_ascii_lowercase();
            !low.starts_with("foldering: item tidak dikenali")
                && !low.starts_with("target folder material tidak dapat ditentukan")
        });

        if conv_state != "CONVERTED" {
            let a = settled_slack_anchors(tree, pm, slack_index);
            let r = resolve_slack_after_settled(tree, pm, refs, slack_index);
            target = target_resolution(tree, pm, refs);
            blocking.retain(|x| !RE_SLACK_BLOCK_CLEAR.is_match(x));
            if a.ambiguous_cluster {
                push_unique(
                    &mut blocking,
                    "Anchor Slack ambigu antara FDT/FAT/JC CLUSTER berbeda".to_string(),
                );
            } else if a.ambiguous_pole {
                push_unique(
                    &mut blocking,
                    "Anchor Slack ambigu antara POLE FEEDER dan SUBFEEDER".to_string(),
                );
            } else if r.level == "REVIEW" {
                push_unique(
                    &mut blocking,
                    "Anchor Slack belum ditemukan dalam radius <10m setelah klasifikasi asset lain"
                        .to_string(),
                );
            } else if r.level == "CLUSTER"
                && a.cluster.is_some()
                && slack_cluster_section(tree, pm, refs, a.cluster.as_ref()) == 0
            {
                push_unique(
                    &mut blocking,
                    "LINE Slack Hanger CLUSTER belum dapat ditentukan dari FDT/FAT/JC atau cable terkait"
                        .to_string(),
                );
            }
        } else {
            let r = resolve_asset_class(tree, pm, refs);
            let a = settled_slack_anchors(tree, pm, slack_index);
            blocking.retain(|x| {
                let low = x.to_ascii_lowercase();
                !low.contains("line slack hanger cluster belum dapat ditentukan")
                    && !low.contains("section slack hanger cluster belum jelas")
                    && !low.contains("slack hanger feeder harus berada")
                    && !low.contains("slack hanger subfeeder harus berada")
                    && !low.contains("slack hanger cluster harus berada")
            });
            if (r.level == "FEEDER" || r.level == "SUBFEEDER")
                && a.pole.as_ref().is_none_or(|p| p.level != r.level)
            {
                push_unique(
                    &mut blocking,
                    format!(
                        "Slack Hanger {} harus berada di POLE {} (toleransi ≤10m)",
                        r.level, r.level
                    ),
                );
            }
            if r.level == "CLUSTER" && a.cluster.is_none() {
                if a.ambiguous_cluster {
                    push_unique(
                        &mut blocking,
                        "Slack Hanger CLUSTER harus berada di point FDT/FAT/JC CLUSTER (ambigu: ada 2 FDT/FAT/JC dari section/LINE berbeda dengan jarak hampir sama — pindahkan lebih dekat ke salah satunya)".to_string(),
                    );
                } else {
                    let point = point_lon_lat(tree, pm);
                    let mut best_c: Option<(&SlackClusterAnchor, f64)> = None;
                    if let Some(pt) = point {
                        for c in &slack_index.clusters {
                            let d = dist_meters(pt, c.point);
                            if d.is_finite() && best_c.as_ref().is_none_or(|b| d < b.1) {
                                best_c = Some((c, d));
                            }
                        }
                    }
                    if let Some((nc, d)) = best_c {
                        let dist_round = (d * 10.0).round() / 10.0;
                        let name = txt(tree, nc.pm, "name");
                        let item_name = if name.is_empty() { &nc.asset } else { name };
                        push_unique(
                            &mut blocking,
                            format!(
                                "Slack Hanger CLUSTER harus berada di point FDT/FAT/JC CLUSTER (terdekat: {} \"{}\" · {}m, di luar toleransi 10m)",
                                nc.asset, item_name, dist_round
                            ),
                        );
                    } else {
                        push_unique(
                            &mut blocking,
                            "Slack Hanger CLUSTER harus berada di point FDT/FAT/JC CLUSTER (tidak ditemukan FDT/FAT/JC di sekitar titik ini)".to_string(),
                        );
                    }
                }
            }
        }
    }

    // V336 boundary + V347 lateSupportKind
    if !boundary_kind(tree, pm).is_empty() {
        blocking.retain(|x| !RE_BOUNDARY_CLEAR.is_match(x));
        target = target_resolution(tree, pm, refs);
        if target.level == "REVIEW" && !target.reason.is_empty() {
            push_unique(&mut blocking, target.reason.clone());
        }
    }
    let late_kind = late_support_kind(tree, pm);
    if !late_kind.is_empty() && conv_state != "CONVERTED" {
        let r = resolve_asset_class(tree, pm, refs);
        target = target_resolution(tree, pm, refs);
        blocking.retain(|x| !RE_LATE_SUPPORT_CLEAR.is_match(x));
        if (late_kind == "SUBDUCT" || late_kind == "SEWER") && r.level == "REVIEW" {
            push_unique(
                &mut blocking,
                format!("{} belum terkait network/asset class yang pasti", late_kind),
            );
        }
        if late_kind == "BOUNDARY" && r.level == "REVIEW" {
            push_unique(
                &mut blocking,
                "Boundary belum terkait FAT/FDT CLUSTER yang pasti".to_string(),
            );
        }
        if target.level == "REVIEW" && !target.reason.is_empty() {
            push_unique(&mut blocking, target.reason.clone());
        }
    }

    // V356 duplicate detail
    if has_geom(tree, pm, "Point") {
        let detail = duplicate_issue_detail(tree, pm, dup_index, dup_members, dup_count);
        blocking.retain(|x| {
            let low = x.to_ascii_lowercase();
            if let Some(rest) = low.strip_prefix("item duplikat") {
                rest.chars().next().is_some_and(|c| c.is_alphanumeric() || c == '_')
            } else {
                true
            }
        });
        if !detail.is_empty() {
            push_unique(&mut blocking, detail);
        }
    }

    // V361/V362 standard item, folder structure, legend style
    for issue in standard_item_issues(tree, pm) {
        push_unique(&mut blocking, issue);
    }
    if conv_state == "CONVERTED" {
        for issue in folder_structure_issues(tree, pm) {
            push_unique(&mut blocking, issue);
        }
        let order_map = folder_order_issue_map(tree);
        if let Some(order_issues) = order_map.get(&pm) {
            for issue in order_issues {
                push_unique(&mut blocking, issue.clone());
            }
        }
    }
    for issue in legend_style_auto_fix(tree, pm, styles) {
        push_unique(&mut auto_fix, issue);
    }

    // V377 filter
    blocking.retain(|issue| !RE_INPUT_OPTIONAL_V377.is_match(issue));

    // V410 boundary style
    if has_geom(tree, pm, "Polygon") && !boundary_style_renderable(tree, pm, styles) {
        push_unique(
            &mut blocking,
            "Boundary tidak memiliki LineStyle/PolyStyle yang dapat dirender".to_string(),
        );
    }

    // V429 dedupe style issues
    auto_fix = dedupe_preserve_order(dedupe_style_issues(auto_fix));
    blocking = dedupe_preserve_order(dedupe_style_issues(blocking));

    // V440 existingConvertedPath leaf standardization
    let mut target_path = target.path;
    if target.source == "CONVERTED_HIERARCHY" && target_path.len() >= 2 {
        let lv = canonical_asset_class_folder(&target_path[0].to_uppercase());
        if !lv.is_empty() && lv != "REVIEW" {
            static RE_MAT_V440: LazyLock<Regex> = LazyLock::new(|| {
                Regex::new(r#"folder material "(.+?)" tidak sesuai standard "(.+?)""#).unwrap()
            });
            if let Some(expected) = blocking.iter().find_map(|b| {
                RE_MAT_V440
                    .captures(b)
                    .map(|c| c[2].trim().to_string())
            }) {
                if !expected.is_empty()
                    && !target_path
                        .last()
                        .unwrap()
                        .trim()
                        .eq_ignore_ascii_case(&expected)
                {
                    if let Some(last) = target_path.last_mut() {
                        *last = expected;
                    }
                }
            }
        }
    }

    ItemValidation {
        blocking,
        auto_fix,
        needs_metadata_update: false,
        core,
        asset_class: asset,
        level: target.level,
        target_path,
    }
}

pub fn validate_converted_item_ftth(
    tree: &Tree,
    pm: NodeId,
    _refs: &[CableRef],
) -> ItemValidation {
    let mut blocking: Vec<String> = Vec::new();
    let asset = ftth_asset_type(tree, pm);
    let actual = existing_converted_level(tree, pm);
    let cable = is_cable(tree, pm);
    let core = if cable { cable_core(tree, pm) } else { 0 };

    // V328 (L2496)
    if actual.is_empty() {
        blocking.push("Hierarchy converted CLUSTER/SUBFEEDER/FEEDER tidak ditemukan".to_string());
    } else if actual == "REVIEW" {
        blocking.push("Item masih berada di folder REVIEW".to_string());
    }
    if cable && !is_drop_wire(tree, pm) {
        let cap_issue = cable_level_capacity_issue(&actual, core);
        if !cap_issue.is_empty() {
            blocking.push(cap_issue);
        }
        let anchor_issue = converted_cable_anchor_issue();
        if !anchor_issue.is_empty() {
            blocking.push(anchor_issue.to_string());
        }
    }

    // V377 (L7215): metadata-only autoFix items are stripped and needs_metadata_update = false.

    // V427 (L9280)
    let name = txt(tree, pm, "name");
    let name_issue = if name.is_empty() {
        "Nama item kosong".to_string()
    } else if is_unnamed_default_name(name) {
        format!("Nama item kosong (masih memakai nama default: {})", name)
    } else {
        String::new()
    };
    if !name_issue.is_empty()
        && !blocking
            .iter()
            .any(|x| x.to_ascii_lowercase().contains("nama item kosong"))
    {
        blocking.push(name_issue);
    }

    ItemValidation {
        blocking: dedupe_preserve_order(blocking),
        auto_fix: Vec::new(),
        needs_metadata_update: false,
        core,
        asset_class: asset,
        level: actual,
        target_path: Vec::new(),
    }
}
