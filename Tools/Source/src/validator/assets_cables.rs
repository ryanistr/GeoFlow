use crate::kml::model::{NodeId, Tree};
use crate::validator::dom::{self, StyleIndex};
use regex::Regex;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

#[derive(Default)]
struct DocCache {
    tree_ptr: usize,
    node_count: usize,
    is_converted: Option<bool>,
    topology_fallback: Option<&'static str>,
}

thread_local! {
    static DOC_CACHE: RefCell<DocCache> = RefCell::new(DocCache::default());
}

/// Clears per-tree validator cache on drop to prevent stale pointer reuse across documents.
pub struct DocCacheGuard;

impl Drop for DocCacheGuard {
    fn drop(&mut self) {
        DOC_CACHE.with(|c| {
            *c.borrow_mut() = DocCache::default();
        });
    }
}

pub fn begin_doc_cache(tree: &Tree) -> DocCacheGuard {
    DOC_CACHE.with(|c| {
        let mut b = c.borrow_mut();
        b.tree_ptr = tree as *const Tree as usize;
        b.node_count = tree.nodes.len();
        b.is_converted = None;
        b.topology_fallback = None;
    });
    DocCacheGuard
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UtilityInfo {
    pub kind: String,
    pub utility_type: String,
    pub source: String,
}

#[derive(Debug, Clone)]
pub struct CableRef {
    pub pm: NodeId,
    pub pts: Vec<(f64, f64)>,
    pub sec: usize,
    pub code: String,
    pub core: usize,
    pub topology: String,
    pub level: String,
    pub level_source: String,
}

macro_rules! re {
    ($name:ident, $pat:expr) => {
        fn $name() -> &'static Regex {
            static RE: OnceLock<Regex> = OnceLock::new();
            RE.get_or_init(|| Regex::new($pat).expect("valid static regex"))
        }
    };
}

re!(re_doc_placeholder, r"(?i)^(?:DOC|DOCUMENT|UNTITLED)$");
re!(re_kmz_ext, r"(?i)\.kmz$");
re!(re_dup_suffix, r"\s*\(\d+\)\s*$");
re!(re_lastmile_suffix, r"(?i)\s*-\s*LASTMILE(?:_AUTO_FIXED)?$");
re!(
    re_po_prefix_strip,
    r"(?i)^PO[\s_-]*[A-Z0-9]+(?:_[A-Z0-9]+)*(?:\s*-\s*|\s+)"
);
re!(re_gt_sep, r"\s*>\s*");
re!(re_multi_ws, r"\s{2,}");

re!(
    re_po_key,
    r"(?i)^(?:PROJECT\s*PO\s*NUMBER|PO\s*NUMBER|NO\.?\s*PO|NOMOR\s*PO|PO)$"
);
re!(re_po_key_sep, r"[_-]+");
re!(re_po_value, r"(?:^|\D)(\d{5,6})(?:$|\D)");
re!(
    re_po_prefixed,
    r"(?i)(?:^|[^A-Z0-9])PO[\s_-]*(\d{5,6})(?:$|\D)"
);
re!(re_po_bare6, r"(?:^|\D)(1\d{5})(?:$|\D)");

re!(re_tr, r"(?is)<tr\b[^>]*>(.*?)</tr>");
re!(re_cell, r"(?is)<t[hd]\b[^>]*>(.*?)</t[hd]>");
re!(re_br, r"(?i)<br\s*/?\s*>");
re!(re_html_tag, r"<[^>]+>");
re!(re_kv_line, r"^\s*([^:=]{2,100})\s*[:=]\s*(.+?)\s*$");
re!(re_popup_key, r"(?i)^(?:POPUPINFO|DESCRIPTION|BALLOONTEXT)$");

re!(re_subduct, r"SUB\s*DUCT|SUBDUCK|HDPE|(?:^|\W)DUCT(?:\W|$)");
re!(re_subduct_40_34, r"40\D*34");
re!(re_subduct_32_28, r"32\D*28");
re!(re_sewer, r"(?:^|\W)SEWER(?:\W|$)");

re!(
    re_drop_wire,
    r"(?:^|\W)(?:DROP\s*WIRE|DROPWIRE|MAP\s*STRAIN|MAPSTRAIN)(?:\W|$)"
);
re!(re_cable_exclude, r"MAPSTRAIN|SLING|GALVANI(?:ZE|S)");
re!(
    re_cable_text,
    r"DISTRIBUTION\s*CABLE|(?:^|\W)MAIN\s*FEEDER(?:\W|$)|(?:^|\W)SUB\s*FEEDER(?:\W|$)|(?:^|\W)SUBFEEDER(?:\W|$)"
);
re!(
    re_local_cable_folder,
    r"DISTRIBUTION|(?:^|\W)CABLE(?:\W|$)|MAIN\s*FEEDER|SUB\s*FEEDER|SUBFEEDER"
);
re!(
    re_cable_name_seg,
    r"(?:^|[-_\s])0*(12|24|36|48|72|96|144|288)[-_\s]+S\d{2}(?:$|[^A-Z0-9])"
);
re!(
    re_cable_fo,
    r"(?:^|\W)FO\s*0*(12|24|36|48|72|96|144|288)(?:\W|$)"
);

re!(re_core_token, r"(?i)0*(\d{1,3})\s*(?:C|CORE|F)");
re!(re_count_field, r"FIBER\s*COUNT|FIBRE\s*COUNT|CORE\s*COUNT");
re!(re_type_field, r"CABLE[_\s]*TYPE");
re!(re_digits_1_3, r"0*(\d{1,3})");

re!(
    re_material_folder_v463,
    r"(?i)^(?:SLACK[\s_-]?HANGER|SLCK|DROP[\s_-]?WIRE|BOUNDARY[\s_-]?(?:CLUSTER|FAT)|BOUNDARY|HOMEPASS|HP[\s_-]?(?:COVER|UNCOVER)|HOME[\s_-]?PASS|CUSTOMER|DISTRIBUTION[\s_-]?CABLE|CABLE|JOINT[\s_-]?(?:CLOSURE|BOX)|JC|JB|OLT|POP|OTB|FAT|FDT|ODC|HAND[\s_-]?HOLE|HH|POLE|TIANG|NEW[\s_-]?POLE(?:\s+[\d.]+)?|EXISTING[\s_-]?POLE(?:\s+\S+)*|SUBDUCT(?:\s+[\d/]+)?|SEWER)$"
);

re!(re_section, r"(?i)\bS(\d{1,2})\b");
re!(re_fdt_code, r"(?i)(?:^|\W)(D\d{2})(?:\W|$)");
re!(
    re_topo_hybrid,
    r"(?:^|\W)(?:HYBRID|AE\s*[&+/]\s*UG|UG\s*[&+/]\s*AE)(?:\W|$)"
);
re!(
    re_topo_ug,
    r"(?:^|\W)(?:UNDERGROUND|UG|DUCT|SUBDUCT|HDPE|TRENCH|BORING|SEWER)(?:\W|$)"
);
re!(re_topo_ae, r"(?:^|\W)(?:AERIAL|AE|OVERHEAD)(?:\W|$)");

re!(
    re_own_existing,
    r"(?i)(?:^|[^A-Z0-9])(?:EX|EXT|EXIST|EXISTING)(?:$|[^A-Z0-9])"
);
re!(re_own_new, r"(?i)(?:^|[^A-Z0-9])NEW(?:$|[^A-Z0-9])");
re!(
    re_own_third,
    r"(?i)(?:^|[^A-Z0-9])(?:3RD|THIRD|SHARING)(?:$|[^A-Z0-9])"
);
re!(re_mti_emr, r"(?:^|\W)(?:MTI|EMR)(?:\W|$)");
re!(re_pole_tiang, r"POLE|TIANG");
re!(re_pole_tiang_word, r"(?:^|\W)(?:POLE|TIANG)(?:\W|$)");

re!(re_slack_pole_name, r"(?i)(?:^|[-_\s])POLE(?:-\d+)?$");
re!(
    re_slack_pole_leaf,
    r"(?i)^(?:(?:NEW|EXISTING)\s+)?POLE(?:\s|$)"
);
re!(
    re_slack_token,
    r"(?:SLACK|SLCK)(?:\s*HANGER)?|SLACKHANGER|SLCKHANGER"
);

re!(
    re_pole_height_9,
    r"(?i)(?:^|\D)9\s*(?:M|METER|METRE)(?:$|[^A-Z0-9])|(?:POLE|TIANG)\s*[-_:]?\s*9(?:$|\D)"
);
re!(
    re_pole_height_7,
    r"(?i)(?:^|\D)7\s*(?:M|METER|METRE)(?:$|[^A-Z0-9])|(?:POLE|TIANG)\s*[-_:]?\s*7(?:$|\D)"
);
re!(re_pole_9m, r"(?:^|\W)9\s*(?:M|METER)?(?:\W|$)");

re!(
    re_pole_folder_prefix,
    r"(?i)^(NEW POLE|EXISTING POLE PARTNER|EXISTING POLE EMR|EXISTING POLE MTI)\s+(.+)$"
);
re!(re_t7_inch, r#"(?i)t7\s*"?\s*"?(\d+)"?"#);
re!(re_ln_num, r"(?i)\bln\s*\d*\b");
re!(
    re_pole_brand_folder,
    r"(?i)^EXISTING\s+POLE\s+([A-Za-z][A-Za-z0-9]*)(?:\s+(\d+(?:\.\d+)?-\d+(?:\.\d+)?))?$"
);

re!(re_pole_brand_emr, r"(?i)(^|\W)EMR(\W|$)");
re!(re_pole_brand_mti, r"(?i)(^|\W)MTI(\W|$)");

re!(re_sub_feeder, r"(?:^|\W)SUB\s*FEEDER(?:\W|$)");
re!(re_cluster_word, r"(?:^|\W)CLUSTER(?:\W|$)");
re!(re_feeder_word, r"(?:^|\W)FEEDER(?:\W|$)");
re!(
    re_review_word,
    r"(?:^|\W)REVIEW(?:\s*UNCLASSIFIED)?(?:\W|$)"
);

re!(
    re_pop_olt_word,
    r"(?:^|\W)(?:POP|OLT)(?:\W|$)|JUNCTION\s*STATION"
);
re!(re_pop_olt_or_junc, r"(?:^|\W)(?:POP|OLT)(?:\W|$)|JUNCTION");
re!(
    re_hp_kw,
    r"(?:^|\W)(?:HOMEPASS|HP[\s_-]?(?:COVER|UNCOVER)|HOME[\s_-]?PASS|CUSTOMER|HOUSE\s*COUNT|HOUSECOUNT)(?:\W|$)"
);
re!(
    re_hp_kw_loose,
    r"CUSTOMER|HOUSE\s*COUNT|HOUSECOUNT|HOMEPASS|HP\s*COVER|HP\s*UNCOVER|HOME\s*PASS"
);
re!(re_odc_fdt, r"(?:^|\W)(?:ODC|FDT)(?:\W|$)");
re!(re_otb_fat, r"(?:^|\W)(?:OTB|FAT)(?:\W|$)");
re!(
    re_jb_jc,
    r"(?:^|\W)(?:JB|JC)(?:\W|$)|JOINT[\s_-]*(?:CLOSURE|BOX)"
);
re!(re_hh, r"HAND.?HOLE|(?:^|\W)HH(?:#|\W|$)");
re!(re_hh_strict, r"HAND.?HOLE|(?:^|\W)HH(?:\W|$)");

re!(re_line_alpha, r"^LINE\s+[A-Z]");
re!(
    re_cluster_folder_kw,
    r"\b(?:FDT|FAT|OTB|HP\s*COVER|HP\s*UNCOVER|HOMEPASS|HOME\s*PASS|BOUNDARY\s*(?:FAT|CLUSTER))\b"
);
re!(
    re_cluster_child_kw,
    r"(?:^|\W)(?:FDT|FAT|HP\s*COVER|HP\s*UNCOVER|HOMEPASS)(?:\W|$)"
);
re!(
    re_cable_child_kw,
    r"(?:^|\W)(?:CABLE|DISTRIBUTION\s*CABLE)(?:\W|$)"
);
re!(
    re_support_child_kw,
    r"POLE|SLACK|SUBDUCT|SEWER|TRENCH|BORING|HANDHOLE|\bHH\b"
);

const LEGACY_FIELD_NAMES: &[&str] = &[
    "CMOBJECTID",
    "CMEXKEY",
    "CMCLASSID",
    "CMDISPLAYTEXT",
    "X",
    "Y",
    "COM_EXLYO_MAPMARKER_PINICONCODE",
    "COM_EXLYO_MAPMARKER_CUSTOMFIELDS",
];

fn is_legacy_field(upper: &str) -> bool {
    LEGACY_FIELD_NAMES.contains(&upper)
}

fn collapse_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_valid_cable_core(core: usize) -> bool {
    matches!(core, 12 | 24 | 36 | 48 | 72 | 96 | 144 | 288)
}

fn has_ascii_alnum_boundary(s: &str, start: usize, end: usize) -> bool {
    let left_ok = s[..start]
        .chars()
        .next_back()
        .is_none_or(|c| !c.is_ascii_alphanumeric());
    let right_ok = s[end..]
        .chars()
        .next()
        .is_none_or(|c| !c.is_ascii_alphanumeric());
    left_ok && right_ok
}

fn contains_word_ci(haystack_lower: &str, kw: &str) -> bool {
    if kw.contains(' ') {
        return haystack_lower.contains(kw);
    }
    let bytes = haystack_lower.as_bytes();
    let klen = kw.len();
    let mut from = 0;
    while let Some(pos) = haystack_lower[from..].find(kw) {
        let start = from + pos;
        let end = start + klen;
        let left_ok =
            start == 0 || !(bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_');
        let right_ok =
            end == bytes.len() || !(bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_');
        if left_ok && right_ok {
            return true;
        }
        from = start + 1;
    }
    false
}

fn strip_html_entities(s: &str) -> String {
    s.replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
}

pub fn geometry_name(tree: &Tree, pm: NodeId) -> &'static str {
    if dom::has_geom(tree, pm, "Point") {
        "Point"
    } else if dom::has_geom(tree, pm, "LineString") {
        "LineString"
    } else if dom::has_geom(tree, pm, "Polygon") {
        "Polygon"
    } else {
        "Other"
    }
}

pub fn kml_color_to_hex(kml: &str) -> String {
    let c = kml.trim().trim_start_matches('#').to_uppercase();
    let chars: Vec<char> = c.chars().collect();
    if chars.len() >= 8 {
        let r: String = chars[6..8].iter().collect();
        let g: String = chars[4..6].iter().collect();
        let b: String = chars[2..4].iter().collect();
        format!("{r}{g}{b}")
    } else if chars.len() >= 6 {
        chars[..6].iter().collect()
    } else {
        String::new()
    }
}

pub fn ftth_context(tree: &Tree, pm: NodeId) -> String {
    let fp = dom::folders_path(tree, pm).join(" / ");
    let name = dom::txt(tree, pm, "name");
    let desc = dom::txt(tree, pm, "description");
    let df = dom::data_fields(tree, pm)
        .into_iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join(" / ");
    format!("{fp} / {name} / {desc} / {df}").to_uppercase()
}

pub fn section_ftth(tree: &Tree, pm: NodeId) -> usize {
    let ctx = ftth_context(tree, pm);
    re_section()
        .captures(&ctx)
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse::<usize>().ok())
        .unwrap_or(0)
}

pub fn fdt_code_ftth(tree: &Tree, pm: NodeId) -> String {
    let ctx = ftth_context(tree, pm);
    re_fdt_code()
        .captures(&ctx)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_uppercase())
        .unwrap_or_default()
}

pub fn canonical_asset_class_folder(value: &str) -> &'static str {
    let s = value.trim().to_uppercase().replace(['_', '-'], " ");
    if re_sub_feeder().is_match(&s) {
        "SUBFEEDER"
    } else if re_cluster_word().is_match(&s) {
        "CLUSTER"
    } else if re_feeder_word().is_match(&s) {
        "FEEDER"
    } else if re_review_word().is_match(&s) {
        "REVIEW"
    } else {
        ""
    }
}

pub fn get_project_name(tree: &Tree, file_name: &str) -> String {
    let root = dom::document_root(tree);
    let mut name = dom::txt(tree, root, "name").trim().to_string();
    if name.is_empty() || re_doc_placeholder().is_match(&name) {
        name = file_name.to_string();
    }
    name = re_kmz_ext().replace(&name, "").into_owned();
    name = re_dup_suffix().replace(&name, "").into_owned();
    name = re_lastmile_suffix().replace(&name, "").trim().to_string();
    name = re_po_prefix_strip().replace(&name, "").into_owned();
    name = re_gt_sep().replace_all(&name, " ").into_owned();
    name = re_multi_ws().replace_all(&name, " ").trim().to_string();
    name
}

fn po_from_value(value: &str) -> String {
    re_po_value()
        .captures(value)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
        .unwrap_or_default()
}

fn normalize_po_key(key: &str) -> String {
    let spaced = re_po_key_sep().replace_all(key, " ");
    collapse_ws(&spaced)
}

pub fn extract_po_number(tree: &Tree, file_name: &str, project_name: &str) -> String {
    for el in dom::descendants_by_local(tree, tree.root, "Data") {
        let key = normalize_po_key(tree.get(el, "name").unwrap_or(""));
        if !re_po_key().is_match(&key) {
            continue;
        }
        let val = dom::txt(tree, el, "value");
        let po = po_from_value(val);
        if !po.is_empty() {
            return po;
        }
    }
    for el in dom::descendants_by_local(tree, tree.root, "SimpleData") {
        let key = normalize_po_key(tree.get(el, "name").unwrap_or(""));
        if !re_po_key().is_match(&key) {
            continue;
        }
        let val = dom::el_text(tree, el);
        let po = po_from_value(val);
        if !po.is_empty() {
            return po;
        }
    }
    for pm in dom::placemarks(tree, tree.root) {
        for (k, v) in harvest_metadata(tree, pm) {
            let key = normalize_po_key(&k);
            if re_po_key().is_match(&key) {
                let po = po_from_value(&v);
                if !po.is_empty() {
                    return po;
                }
            }
        }
    }
    let src = format!("{file_name} {project_name}");
    if let Some(m) = re_po_prefixed().captures(&src).and_then(|c| c.get(1)) {
        return m.as_str().to_string();
    }
    if let Some(m) = re_po_bare6().captures(&src).and_then(|c| c.get(1)) {
        return m.as_str().to_string();
    }
    String::new()
}

fn push_meta(
    out: &mut Vec<(String, String)>,
    index: &mut HashMap<String, usize>,
    raw_key: &str,
    raw_val: &str,
    overwrite: bool,
) {
    let key = collapse_ws(raw_key).trim_end_matches(':').to_string();
    let val = collapse_ws(raw_val);
    if key.is_empty() {
        return;
    }
    let upper = key.to_uppercase();
    if is_legacy_field(&upper) {
        return;
    }
    if let Some(&idx) = index.get(&upper) {
        if overwrite && !val.is_empty() {
            out[idx].1 = val;
        }
        return;
    }
    index.insert(upper, out.len());
    out.push((key, val));
}

fn parse_kv_text_ftth(
    raw: &str,
    out: &mut Vec<(String, String)>,
    index: &mut HashMap<String, usize>,
) {
    if raw.trim().is_empty() {
        return;
    }
    for tr_cap in re_tr().captures_iter(raw) {
        let row_html = tr_cap.get(1).map(|m| m.as_str()).unwrap_or("");
        let mut cells = Vec::new();
        for cell_cap in re_cell().captures_iter(row_html) {
            let inner = cell_cap.get(1).map(|m| m.as_str()).unwrap_or("");
            let text = strip_html_entities(&re_html_tag().replace_all(inner, " "));
            cells.push(collapse_ws(&text));
        }
        if cells.len() >= 2 {
            let val = cells[1..].join(" ");
            push_meta(out, index, &cells[0], &val, false);
        }
    }
    let with_nl = re_br().replace_all(raw, "\n");
    let plain = strip_html_entities(&re_html_tag().replace_all(&with_nl, " "));
    for line in plain.lines() {
        if let Some(c) = re_kv_line().captures(line) {
            let k = c.get(1).map(|m| m.as_str()).unwrap_or("");
            let v = c.get(2).map(|m| m.as_str()).unwrap_or("");
            push_meta(out, index, k, v, false);
        }
    }
}

pub fn harvest_metadata(tree: &Tree, pm: NodeId) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut index = HashMap::new();
    if let Some(ext) = dom::child(tree, pm, "ExtendedData") {
        for d in dom::children(tree, ext, "Data") {
            let key = tree.get(d, "name").unwrap_or("");
            let val = dom::txt(tree, d, "value");
            push_meta(&mut out, &mut index, key, val, false);
            if re_popup_key().is_match(key) {
                parse_kv_text_ftth(val, &mut out, &mut index);
            }
        }
        for sd in dom::descendants_by_local(tree, ext, "SimpleData") {
            let key = tree.get(sd, "name").unwrap_or("");
            let val = dom::el_text(tree, sd);
            push_meta(&mut out, &mut index, key, val, false);
            if re_popup_key().is_match(key) {
                parse_kv_text_ftth(val, &mut out, &mut index);
            }
        }
    }
    for tag in ["PopupInfo", "DESCRIPTION", "BalloonText"] {
        if let Some(el) = dom::child(tree, pm, tag) {
            let raw = tree.text(el).unwrap_or("");
            push_meta(&mut out, &mut index, tag, raw.trim(), false);
            parse_kv_text_ftth(raw, &mut out, &mut index);
        }
    }
    if let Some(desc) = dom::child(tree, pm, "description") {
        let raw = tree.text(desc).unwrap_or("");
        parse_kv_text_ftth(raw, &mut out, &mut index);
        let has_desc = out
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("DESCRIPTION"));
        if !has_desc && !raw.trim().is_empty() {
            push_meta(&mut out, &mut index, "DESCRIPTION", raw.trim(), false);
        }
    }
    out
}

fn description_fields(tree: &Tree, pm: NodeId) -> Vec<(String, String)> {
    let Some(desc) = dom::child(tree, pm, "description") else {
        return Vec::new();
    };
    let raw = tree.text(desc).unwrap_or("");
    let mut out = Vec::new();
    let mut index = HashMap::new();
    parse_kv_text_ftth(raw, &mut out, &mut index);
    if out.is_empty() {
        let with_nl = re_br().replace_all(raw, "\n");
        let plain = strip_html_entities(&re_html_tag().replace_all(&with_nl, " "));
        let trimmed = plain.trim();
        if !trimmed.is_empty() {
            out.push(("DESCRIPTION".to_string(), trimmed.to_string()));
        }
    }
    out
}

fn converted_field_value(tree: &Tree, pm: NodeId, names: &[&str]) -> String {
    let want: HashSet<String> = names.iter().map(|s| s.trim().to_uppercase()).collect();
    for (k, v) in dom::data_fields(tree, pm) {
        if want.contains(&k.trim().to_uppercase()) && !v.trim().is_empty() {
            return v.trim().to_string();
        }
    }
    for (k, v) in description_fields(tree, pm) {
        if want.contains(&k.trim().to_uppercase()) && !v.trim().is_empty() {
            return v.trim().to_string();
        }
    }
    String::new()
}

pub fn utility_audit(tree: &Tree, pm: NodeId) -> UtilityInfo {
    let fp = dom::folders_path(tree, pm).join(" / ");
    let name = dom::txt(tree, pm, "name");
    let desc = dom::txt(tree, pm, "description");
    let s = format!("{fp} / {name} / {desc}").to_uppercase();
    if re_subduct().is_match(&s) {
        let utype = if re_subduct_40_34().is_match(&s) {
            "40/34"
        } else if re_subduct_32_28().is_match(&s) {
            "32/28"
        } else {
            ""
        };
        return UtilityInfo {
            kind: "SUBDUCT".to_string(),
            utility_type: utype.to_string(),
            source: if utype.is_empty() {
                "-".to_string()
            } else {
                "NAMA/FOLDER/DESCRIPTION".to_string()
            },
        };
    }
    if re_sewer().is_match(&s) {
        return UtilityInfo {
            kind: "SEWER".to_string(),
            utility_type: "SEWER".to_string(),
            source: "NAMA/FOLDER/DESCRIPTION".to_string(),
        };
    }
    UtilityInfo {
        kind: String::new(),
        utility_type: String::new(),
        source: "-".to_string(),
    }
}

pub fn is_drop_wire(tree: &Tree, pm: NodeId) -> bool {
    if !dom::has_geom(tree, pm, "LineString") {
        return false;
    }
    let fp = dom::folders_path(tree, pm).join(" / ");
    let name = dom::txt(tree, pm, "name");
    let s = format!("{fp} / {name}").to_uppercase();
    re_drop_wire().is_match(&s)
}

fn local_material_folders(tree: &Tree, pm: NodeId) -> Vec<String> {
    let parts: Vec<String> = dom::folders_path(tree, pm)
        .into_iter()
        .map(|x| x.trim().to_string())
        .collect();
    let mut out = Vec::new();
    for p in parts.into_iter().rev() {
        let u = p.to_uppercase();
        if u == "DESIGN" || u == "BOUNDARY" || (u.contains("HOUSECOUNT") && u.contains("MAPSTRAIN"))
        {
            out.push(p);
            break;
        }
        out.push(p);
    }
    out
}

fn source_network_cable_context(tree: &Tree, pm: NodeId) -> bool {
    if !dom::has_geom(tree, pm, "LineString")
        || is_drop_wire(tree, pm)
        || !utility_audit(tree, pm).kind.is_empty()
    {
        return false;
    }
    for p in local_material_folders(tree, pm) {
        let u = p.trim().to_uppercase();
        if re_local_cable_folder().is_match(&u) {
            return true;
        }
    }
    let n = dom::txt(tree, pm, "name").to_uppercase();
    re_cable_name_seg().is_match(&n) || re_cable_fo().is_match(&n)
}

fn is_cable_v345_local_material(tree: &Tree, pm: NodeId) -> bool {
    if !dom::has_geom(tree, pm, "LineString") {
        return false;
    }
    if !utility_audit(tree, pm).kind.is_empty() || is_drop_wire(tree, pm) {
        return false;
    }
    let parts = dom::folders_path(tree, pm);
    let s = format!("{} / {}", parts.join(" / "), dom::txt(tree, pm, "name")).to_uppercase();
    if re_cable_exclude().is_match(&s) {
        return false;
    }
    if re_cable_text().is_match(&s) {
        return true;
    }
    if parts.iter().any(|p| {
        let u = p.trim().to_uppercase();
        matches!(u.as_str(), "CABLE" | "FEEDER" | "SUBFEEDER" | "SUB FEEDER")
    }) {
        return true;
    }
    let (core, _) = core_from_item(tree, pm);
    is_valid_cable_core(core)
}

fn is_cable_inner(tree: &Tree, pm: NodeId, converted: bool) -> bool {
    if converted {
        return is_cable_v345_local_material(tree, pm);
    }
    if !dom::has_geom(tree, pm, "LineString")
        || is_drop_wire(tree, pm)
        || !utility_audit(tree, pm).kind.is_empty()
    {
        return false;
    }
    if source_network_cable_context(tree, pm) {
        return true;
    }
    is_cable_v345_local_material(tree, pm)
}

pub fn is_cable(tree: &Tree, pm: NodeId) -> bool {
    is_cable_inner(tree, pm, is_converted_doc(tree))
}

pub fn core_from_name(name: &str) -> usize {
    let mut last = 0usize;
    for cap in re_core_token().captures_iter(name) {
        let Some(full) = cap.get(0) else { continue };
        if !has_ascii_alnum_boundary(name, full.start(), full.end()) {
            continue;
        }
        if let Some(num_m) = cap.get(1) {
            if let Ok(v) = num_m.as_str().parse::<usize>() {
                if v > 0 {
                    last = v;
                }
            }
        }
    }
    last
}

re!(re_hint_fdt, r"(?i)(?:^|[^A-Z0-9_])(?:ODC|FDT)(?:[^A-Z0-9_]|$)");
re!(re_hint_fat, r"(?i)(?:^|[^A-Z0-9_])(?:OTB|FAT)(?:[^A-Z0-9_]|$)");
re!(re_hint_jc, r"(?i)(?:^|[^A-Z0-9_])(?:JB|JC)(?:[^A-Z0-9_]|$)|JOINT[\s_-]*(?:CLOSURE|BOX)");
re!(re_bare_num, r"(?i)^\s*0*(\d{1,3})(?:\s*(?:C|CORE))?\s*$");
re!(
    re_inferred_fo,
    r"(?i)FO\s*0*(12|24|36|48|72|96|144|288)"
);
re!(
    re_inferred_snn,
    r"(?i)0*(12|24|36|48|72|96|144|288)[-_\s]+S\d{2}"
);
re!(re_snn_folder, r"(?i)^S\d{2}$");
re!(
    re_inferred_val,
    r"0*(12|24|36|48|72|96|144|288)"
);

fn material_hint_ftth(tree: &Tree, pm: NodeId) -> &'static str {
    let s = format!(
        "{} / {}",
        dom::folders_path(tree, pm).join(" / "),
        dom::txt(tree, pm, "name")
    )
    .to_uppercase();
    if re_hint_fdt().is_match(&s) {
        return "FDT";
    }
    if re_hint_fat().is_match(&s) {
        return "FAT";
    }
    if re_hint_jc().is_match(&s) {
        return "JOINT CLOSURE";
    }
    if dom::has_geom(tree, pm, "LineString")
        && !is_drop_wire(tree, pm)
        && utility_audit(tree, pm).kind.is_empty()
    {
        return "CABLE";
    }
    ""
}

fn bare_number_ftth(val: &str) -> usize {
    if let Some(cap) = re_bare_num().captures(val) {
        if let Some(m) = cap.get(1) {
            return m.as_str().parse::<usize>().unwrap_or(0);
        }
    }
    0
}

fn inferred_cable_core_ftth(tree: &Tree, pm: NodeId) -> (usize, &'static str) {
    let name = dom::txt(tree, pm, "name");
    for cap in re_inferred_fo().captures_iter(name) {
        let Some(full) = cap.get(0) else { continue };
        if !has_ascii_alnum_boundary(name, full.start(), full.end()) {
            continue;
        }
        if let Some(m) = cap.get(1) {
            if let Ok(c) = m.as_str().parse::<usize>() {
                return (c, "NAMA ITEM FO");
            }
        }
    }
    for cap in re_inferred_snn().captures_iter(name) {
        let Some(full) = cap.get(0) else { continue };
        if !has_ascii_alnum_boundary(name, full.start(), full.end()) {
            continue;
        }
        if let Some(m) = cap.get(1) {
            if let Ok(c) = m.as_str().parse::<usize>() {
                return (c, "NAMA ITEM + SNN");
            }
        }
    }
    let parts = dom::folders_path(tree, pm);
    let has_context = parts.iter().any(|x| {
        let u = x.trim().to_uppercase();
        u == "ROUTE"
            || re_snn_folder().is_match(&u)
            || u == "CABLE"
            || u == "FEEDER"
            || u == "SUBFEEDER"
            || u == "SUB FEEDER"
    });
    if has_context {
        let mut last = 0;
        for cap in re_inferred_val().captures_iter(name) {
            let Some(full) = cap.get(0) else { continue };
            if !has_ascii_alnum_boundary(name, full.start(), full.end()) {
                continue;
            }
            if let Some(m) = cap.get(1) {
                if let Ok(c) = m.as_str().parse::<usize>() {
                    last = c;
                }
            }
        }
        if last > 0 {
            return (last, "NAMA ITEM + KONTEKS CABLE");
        }
    }
    (0, "")
}

pub fn core_from_item(tree: &Tree, pm: NodeId) -> (usize, String) {
    let named = core_from_name(dom::txt(tree, pm, "name"));
    if named > 0 {
        return (named, "NAMA ITEM".to_string());
    }
    let desc = core_from_name(dom::txt(tree, pm, "description"));
    if desc > 0 {
        return (desc, "DESCRIPTION".to_string());
    }
    let hint = material_hint_ftth(tree, pm);
    let desc_raw = dom::txt(tree, pm, "description");
    let bare_desc = bare_number_ftth(desc_raw);
    match hint {
        "FDT" if matches!(bare_desc, 48 | 72 | 96 | 144 | 288) => {
            return (bare_desc, "DESCRIPTION FDT".to_string());
        }
        "FAT" if matches!(bare_desc, 8 | 16 | 24 | 32 | 48) => {
            return (bare_desc, "DESCRIPTION FAT".to_string());
        }
        "JOINT CLOSURE" if matches!(bare_desc, 24 | 36 | 48 | 72 | 96 | 144 | 288) => {
            return (bare_desc, "DESCRIPTION JC".to_string());
        }
        "CABLE" => {
            let (inferred, src) = inferred_cable_core_ftth(tree, pm);
            if inferred > 0 {
                return (inferred, src.to_string());
            }
        }
        _ => {}
    }
    (0, String::new())
}

pub fn audit_core(tree: &Tree, pm: NodeId) -> (usize, String) {
    let base = core_from_item(tree, pm);
    if base.0 > 0 {
        return base;
    }
    for (k, v) in dom::data_fields(tree, pm) {
        let key = k.to_uppercase();
        let is_count = re_count_field().is_match(&key);
        let is_type = re_type_field().is_match(&key);
        if !is_count && !is_type {
            continue;
        }
        if is_count {
            if let Some(n) = re_digits_1_3()
                .captures(&v)
                .and_then(|c| c.get(1))
                .and_then(|m| m.as_str().parse::<usize>().ok())
            {
                if n > 0 {
                    return (n, format!("ATRIBUT {key}"));
                }
            }
        } else {
            let found = core_from_name(&v);
            if found > 0 {
                return (found, format!("ATRIBUT {key}"));
            }
        }
    }
    (0, "-".to_string())
}

pub fn ftth_asset_scope(tree: &Tree, pm: NodeId) -> String {
    let mut parts = vec![
        dom::txt(tree, pm, "name").to_string(),
        dom::txt(tree, pm, "description").to_string(),
    ];
    for (k, v) in dom::data_fields(tree, pm) {
        if !k.eq_ignore_ascii_case("OriginalFolderPath") {
            parts.push(format!("{k}={v}"));
        }
    }
    for seg in dom::folders_path(tree, pm) {
        let v = seg.trim();
        if !v.is_empty() && re_material_folder_v463().is_match(v) {
            parts.push(v.to_string());
        }
    }
    parts.join(" / ").to_uppercase()
}

fn is_slack_support_pole(tree: &Tree, pm: NodeId) -> bool {
    if !dom::has_geom(tree, pm, "Point") {
        return false;
    }
    let name = dom::txt(tree, pm, "name");
    if !re_slack_pole_name().is_match(name) {
        return false;
    }
    let leaf = dom::folders_path(tree, pm)
        .last()
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    re_slack_pole_leaf().is_match(&leaf)
}

pub fn is_slack_hanger(tree: &Tree, pm: NodeId) -> bool {
    if !dom::has_geom(tree, pm, "Point") || is_slack_support_pole(tree, pm) {
        return false;
    }
    let fp = dom::folders_path(tree, pm).join(" / ");
    let name = dom::txt(tree, pm, "name");
    let s = format!("{fp} / {name}").to_uppercase();
    for m in re_slack_token().find_iter(&s) {
        let txt = m.as_str();
        if txt == "SLACKHANGER" || txt == "SLCKHANGER" {
            return true;
        }
        if has_ascii_alnum_boundary(&s, m.start(), m.end()) {
            return true;
        }
    }
    false
}

pub fn ownership_from_text(text: &str) -> &'static str {
    let s = text.to_uppercase();
    if re_own_third().is_match(&s) {
        "THIRD PARTY"
    } else if re_own_existing().is_match(&s) {
        "EXISTING"
    } else if re_own_new().is_match(&s) {
        "NEW"
    } else {
        ""
    }
}

pub fn ownership_metadata(tree: &Tree, pm: NodeId) -> String {
    let Some(ext) = dom::child(tree, pm, "ExtendedData") else {
        return String::new();
    };
    let is_wanted = |k: &str| {
        matches!(
            k.trim().to_uppercase().as_str(),
            "OWNERSHIP_TYPE" | "OWNED TYPE" | "OWNERSHIP" | "STATUS ASSET" | "ASSET STATUS"
        )
    };
    for d in dom::children(tree, ext, "Data") {
        let k = tree.get(d, "name").unwrap_or("");
        if !is_wanted(k) {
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
        let k = tree.get(sd, "name").unwrap_or("");
        if !is_wanted(k) {
            continue;
        }
        let raw = dom::el_text(tree, sd);
        let v = ownership_from_text(raw);
        if !v.is_empty() {
            return v.to_string();
        }
        let upper = raw.to_uppercase();
        if matches!(upper.as_str(), "EXISTING" | "NEW" | "THIRD PARTY") {
            return upper;
        }
    }
    String::new()
}

fn ownership_context(tree: &Tree, pm: NodeId) -> String {
    let parts = dom::folders_path(tree, pm);
    for f in parts.iter().rev() {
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
    let ctx = format!("{} / {}", parts.join(" / "), name).to_uppercase();
    if dom::has_geom(tree, pm, "Point") && re_pole_tiang().is_match(&ctx) {
        if re_mti_emr().is_match(&ctx) {
            return "NEW".to_string();
        }
        return "EXISTING".to_string();
    }
    String::new()
}

re!(re_hh_80_130, r"(?i)80(?:X|\*)80(?:X|\*)130");
re!(re_hh_40_60, r"(?i)40(?:X|\*)40(?:X|\*)60");
re!(re_hh_20_20, r"(?i)20(?:X|\*)20(?:X|\*)20");

pub fn hh_size_ftth(tree: &Tree, pm: NodeId) -> &'static str {
    let name = dom::txt(tree, pm, "name");
    let desc = dom::txt(tree, pm, "description");
    let parts = dom::folders_path(tree, pm);
    let slice_len = parts.len().min(4);
    let path_tail = &parts[parts.len() - slice_len..];
    let s = format!("{} / {} / {}", name, desc, path_tail.join(" / "))
        .to_uppercase()
        .replace(' ', "");
    if re_hh_80_130().is_match(&s) {
        return "80X80X130";
    }
    if re_hh_40_60().is_match(&s) {
        return "40X40X60";
    }
    if re_hh_20_20().is_match(&s) {
        return "20X20X20";
    }
    ""
}

pub fn hh_output_folder_ftth(tree: &Tree, pm: NodeId) -> String {
    let size = hh_size_ftth(tree, pm);
    let o = ownership_context(tree, pm);
    if !size.is_empty() && o == "NEW" {
        return format!("NEW HH {size}");
    }
    if !size.is_empty() && (o == "EXISTING" || o == "THIRD PARTY") {
        return format!("EXISTING HH {size}");
    }
    if !size.is_empty() {
        return format!("HANDHOLE {size}");
    }
    "HANDHOLE".to_string()
}

fn pole_type_text(s: &str) -> &'static str {
    let u = s.to_uppercase();
    for t in ["9-4", "7-2.5", "7-3", "7-4"] {
        if u.contains(t) {
            return t;
        }
    }
    if re_pole_9m().is_match(&u) {
        "9-4"
    } else {
        "7-4"
    }
}

fn pole_folder_family(tree: &Tree, pm: NodeId) -> &'static str {
    let own = ownership_context(tree, pm);
    let ctx = ftth_context(tree, pm);
    let own_brand = re_mti_emr().is_match(&ctx);
    let base = match own.as_str() {
        "NEW" => "NEW POLE ",
        "THIRD PARTY" => "EXISTING POLE PARTNER ",
        "EXISTING" => {
            if own_brand {
                "EXISTING POLE EMR "
            } else {
                "EXISTING POLE PARTNER "
            }
        }
        _ => {
            if own_brand {
                "NEW POLE "
            } else {
                "EXISTING POLE PARTNER "
            }
        }
    };
    if base == "EXISTING POLE EMR " {
        if re_pole_brand_emr().is_match(&ctx) {
            return "EXISTING POLE EMR ";
        }
        if re_pole_brand_mti().is_match(&ctx) {
            return "EXISTING POLE MTI ";
        }
    }
    base
}

fn rewrite_pole_folder(value: String, tree: &Tree, pm: NodeId) -> String {
    let Some(caps) = re_pole_folder_prefix().captures(&value) else {
        return value;
    };
    let family = pole_folder_family(tree, pm);
    let mut ptype = caps.get(2).map(|m| m.as_str().trim()).unwrap_or("");
    if family != "NEW POLE " && ptype.starts_with('9') {
        ptype = "9-4";
    }
    format!("{family}{ptype}")
}

pub fn converted_material(tree: &Tree, pm: NodeId) -> (&'static str, String) {
    let leaf = dom::folders_path(tree, pm)
        .into_iter()
        .map(|x| x.trim().to_string())
        .filter(|x| !x.is_empty())
        .last()
        .unwrap_or_default();
    let u = leaf.to_uppercase();
    let geom = geometry_name(tree, pm);

    let (mut asset, mut folder): (&'static str, String) = if u.starts_with("HP COVER")
        || u.starts_with("HP  COVER")
        || u.starts_with("HP UNCOVER")
        || matches!(u.as_str(), "CUSTOMER" | "HOMEPASS" | "HP")
        || re_hp_kw_loose().is_match(&u)
            && (u.starts_with("HP COVER") || u.starts_with("HP UNCOVER"))
    {
        ("CUSTOMER", "CUSTOMER".to_string())
    } else if u == "FDT" || u == "ODC" {
        ("FDT", "FDT".to_string())
    } else if u == "FAT" || u == "OTB" {
        ("FAT", "FAT".to_string())
    } else if u == "OLT" || u == "POP" {
        ("OLT", "POP".to_string())
    } else if u == "POLE"
        || u.starts_with("NEW POLE ")
        || u.starts_with("EXISTING POLE ")
        || u == "NEW POLE"
        || u == "EXISTING POLE"
    {
        (
            "POLE",
            if leaf.is_empty() {
                "POLE".to_string()
            } else {
                leaf.clone()
            },
        )
    } else if u.contains("JOINT CLOSURE")
        || u == "JB"
        || u.starts_with("JB ")
        || u == "JC"
        || u.starts_with("JC ")
    {
        ("JOINT CLOSURE", "JOINT CLOSURE".to_string())
    } else if u.starts_with("SLACK HANGER") {
        ("SLACK HANGER", "SLACK HANGER".to_string())
    } else if u.starts_with("DROP WIRE") || u.contains("MAPSTRAIN") {
        ("DROP WIRE", "DROP WIRE".to_string())
    } else if u == "DISTRIBUTION CABLE" || u == "CABLE" {
        ("CABLE", "DISTRIBUTION CABLE".to_string())
    } else if u == "SUBDUCT" || u.starts_with("SUBDUCT ") {
        (
            "SUBDUCT",
            if leaf.is_empty() {
                "SUBDUCT".to_string()
            } else {
                leaf.clone()
            },
        )
    } else if u == "SEWER" {
        ("SEWER", "SEWER".to_string())
    } else if u == "OPEN TRENCHING" {
        ("OPEN TRENCHING", "OPEN TRENCHING".to_string())
    } else if u == "BORING MANUAL" {
        ("BORING MANUAL", "BORING MANUAL".to_string())
    } else if u == "BORING MACHINE" {
        ("BORING MACHINE", "BORING MACHINE".to_string())
    } else if u == "SLING WIRE" {
        ("SLING WIRE", "SLING WIRE".to_string())
    } else if u == "HANDHOLE"
        || u.starts_with("HANDHOLE ")
        || u == "HH"
        || u.starts_with("NEW HH")
        || u.starts_with("EXISTING HH")
    {
        ("HANDHOLE", "HANDHOLE".to_string())
    } else if u.starts_with("BOUNDARY FAT") {
        ("BOUNDARY", "BOUNDARY FAT".to_string())
    } else if u.starts_with("BOUNDARY CLUSTER") {
        ("BOUNDARY", "BOUNDARY CLUSTER".to_string())
    } else {
        ("", String::new())
    };

    if asset.is_empty() {
        let meta = converted_field_value(tree, pm, &["DEVICETYPE", "TYPE"]).to_uppercase();
        if matches!(
            meta.as_str(),
            "CUSTOMER" | "HP COVER" | "HP UNCOVER" | "HOMEPASS"
        ) {
            asset = "CUSTOMER";
            folder = "CUSTOMER".to_string();
        } else if meta == "FDT" || meta == "ODC" {
            asset = "FDT";
            folder = "FDT".to_string();
        } else if meta == "FAT" || meta == "OTB" {
            asset = "FAT";
            folder = "FAT".to_string();
        } else if meta == "OLT" || meta == "POP" {
            asset = "OLT";
            folder = "POP".to_string();
        } else if meta == "POLE" {
            asset = "POLE";
            folder = "POLE".to_string();
        } else if meta.contains("JOINT CLOSURE") || meta == "JC" || meta == "JB" {
            asset = "JOINT CLOSURE";
            folder = "JOINT CLOSURE".to_string();
        } else if meta == "SLACK HANGER" {
            asset = "SLACK HANGER";
            folder = "SLACK HANGER".to_string();
        } else if meta == "DROP WIRE" {
            asset = "DROP WIRE";
            folder = "DROP WIRE".to_string();
        } else if meta == "CABLE" || meta == "DISTRIBUTION CABLE" {
            asset = "CABLE";
            folder = "DISTRIBUTION CABLE".to_string();
        } else if meta == "HANDHOLE" || meta == "HH" {
            asset = "HANDHOLE";
            folder = "HANDHOLE".to_string();
        } else if meta == "SUBDUCT" {
            asset = "SUBDUCT";
            folder = "SUBDUCT".to_string();
        } else if meta == "SEWER" {
            asset = "SEWER";
            folder = "SEWER".to_string();
        } else if meta == "OPEN TRENCHING" {
            asset = "OPEN TRENCHING";
            folder = "OPEN TRENCHING".to_string();
        } else if meta == "BORING MANUAL" {
            asset = "BORING MANUAL";
            folder = "BORING MANUAL".to_string();
        } else if meta == "BORING MACHINE" {
            asset = "BORING MACHINE";
            folder = "BORING MACHINE".to_string();
        } else if meta == "SLING WIRE" {
            asset = "SLING WIRE";
            folder = "SLING WIRE".to_string();
        } else if meta == "BOUNDARY" {
            asset = "BOUNDARY";
            folder = "REVIEW".to_string();
        } else if meta == "BOUNDARY FAT" {
            asset = "BOUNDARY";
            folder = "BOUNDARY FAT".to_string();
        } else if meta == "BOUNDARY CLUSTER" {
            asset = "BOUNDARY";
            folder = "BOUNDARY CLUSTER".to_string();
        }
    }

    if asset.is_empty() && geom == "Polygon" {
        asset = "BOUNDARY";
        folder = "REVIEW".to_string();
    } else if asset.is_empty() && geom == "LineString" && is_drop_wire(tree, pm) {
        asset = "DROP WIRE";
        folder = "DROP WIRE".to_string();
    }

    if asset.is_empty() {
        ("UNKNOWN", "REVIEW".to_string())
    } else {
        (asset, folder)
    }
}

fn has_converted_level_children(tree: &Tree, root: NodeId) -> bool {
    let direct: Vec<NodeId> = dom::children(tree, root, "Folder")
        .into_iter()
        .filter(|&f| !dom::placemarks(tree, f).is_empty())
        .collect();
    if direct.is_empty() {
        return false;
    }
    let mut level_count = 0usize;
    let mut non_level_count = 0usize;
    for f in direct {
        let name = dom::txt(tree, f, "name").trim();
        if name.is_empty() {
            continue;
        }
        if canonical_asset_class_folder(name).is_empty() {
            non_level_count += 1;
        } else {
            level_count += 1;
        }
    }
    level_count > 0 && non_level_count == 0
}

pub fn is_converted_doc(tree: &Tree) -> bool {
    let key_ptr = tree as *const Tree as usize;
    let key_len = tree.nodes.len();
    if let Some(cached) = DOC_CACHE.with(|c| {
        let b = c.borrow();
        if b.tree_ptr == key_ptr && b.node_count == key_len {
            b.is_converted
        } else {
            None
        }
    }) {
        return cached;
    }
    let val = is_converted_doc_uncached(tree);
    DOC_CACHE.with(|c| {
        let mut b = c.borrow_mut();
        if b.tree_ptr == key_ptr && b.node_count == key_len {
            b.is_converted = Some(val);
        }
    });
    val
}

fn is_converted_doc_uncached(tree: &Tree) -> bool {
    let pms = dom::placemarks(tree, tree.root);
    let mut metadata_hits = 0usize;
    for &pm in pms.iter().take(50) {
        let Some(ext) = dom::child(tree, pm, "ExtendedData") else {
            continue;
        };
        let mut has_ac = false;
        let mut has_topo = false;
        let mut has_pd = false;
        for d in dom::children(tree, ext, "Data") {
            let k = tree.get(d, "name").unwrap_or("").to_ascii_lowercase();
            match k.as_str() {
                "asset_class" => has_ac = true,
                "topology" => has_topo = true,
                "processed_date" => has_pd = true,
                _ => {}
            }
        }
        if has_ac && has_topo && has_pd {
            metadata_hits += 1;
        }
    }
    if metadata_hits > 0 {
        return true;
    }
    let doc_el = dom::document_root(tree);
    if has_converted_level_children(tree, doc_el) {
        return true;
    }
    for wrapper in dom::children(tree, doc_el, "Folder") {
        if has_converted_level_children(tree, wrapper) {
            return true;
        }
    }
    if !pms.is_empty()
        && pms
            .iter()
            .all(|&pm| !folder_item_asset_class_inner(tree, pm, false).is_empty())
    {
        return true;
    }
    false
}

fn classify_lastmile_inner(tree: &Tree, pm: NodeId, converted: bool) -> String {
    if converted {
        let (asset, folder) = converted_material(tree, pm);
        if asset != "UNKNOWN" {
            return rewrite_pole_folder(folder, tree, pm);
        }
    }
    if is_slack_hanger(tree, pm) {
        return "SLACK HANGER".to_string();
    }
    let fp = dom::folders_path(tree, pm).join(" / ");
    let name = dom::txt(tree, pm, "name");
    let raw_s = format!("{fp} / {name}").to_uppercase();
    if dom::has_geom(tree, pm, "Point") && re_pole_tiang().is_match(&raw_s) {
        let ptype = pole_type_text(&raw_s);
        let own = ownership_context(tree, pm);
        let base = if own == "EXISTING" || own == "THIRD PARTY" {
            format!(
                "EXISTING POLE PARTNER {}",
                if ptype.starts_with('9') { "9-4" } else { ptype }
            )
        } else if own == "NEW" || re_mti_emr().is_match(&raw_s) {
            format!("NEW POLE {ptype}")
        } else {
            format!(
                "EXISTING POLE PARTNER {}",
                if ptype.starts_with('9') { "9-4" } else { "7-4" }
            )
        };
        return rewrite_pole_folder(base, tree, pm);
    }

    let s = ftth_asset_scope(tree, pm);
    let util = utility_audit(tree, pm);
    if util.kind == "SUBDUCT" {
        return if dom::has_geom(tree, pm, "LineString") && !util.utility_type.is_empty() {
            format!("SUBDUCT {}", util.utility_type)
        } else {
            "REVIEW".to_string()
        };
    }
    if util.kind == "SEWER" {
        return if dom::has_geom(tree, pm, "LineString") {
            "SEWER".to_string()
        } else {
            "REVIEW".to_string()
        };
    }
    if dom::has_geom(tree, pm, "LineString") {
        return if is_cable_inner(tree, pm, converted) {
            "DISTRIBUTION CABLE".to_string()
        } else {
            "REVIEW".to_string()
        };
    }
    if !dom::has_geom(tree, pm, "Point") {
        return "REVIEW".to_string();
    }
    if re_pop_olt_or_junc().is_match(&s) && !re_hp_kw().is_match(&s) {
        return "POP".to_string();
    }
    if re_odc_fdt().is_match(&s) {
        return "FDT".to_string();
    }
    if re_jb_jc().is_match(&s) {
        return "JOINT CLOSURE".to_string();
    }
    if re_hh_strict().is_match(&s) {
        return "HANDHOLE".to_string();
    }
    if re_otb_fat().is_match(&s) {
        return "FAT".to_string();
    }
    if re_pole_tiang().is_match(&s) {
        let ptype = pole_type_text(&s);
        let base = if re_mti_emr().is_match(&s) {
            format!("NEW POLE {ptype}")
        } else {
            format!(
                "EXISTING POLE PARTNER {}",
                if ptype.starts_with('9') { "9-4" } else { "7-4" }
            )
        };
        return rewrite_pole_folder(base, tree, pm);
    }
    if re_hp_kw_loose().is_match(&s) {
        return "CUSTOMER".to_string();
    }
    "REVIEW".to_string()
}

pub fn classify_lastmile(tree: &Tree, pm: NodeId) -> String {
    classify_lastmile_inner(tree, pm, is_converted_doc(tree))
}

fn style_ref_id(ref_str: &str) -> String {
    let s = ref_str.trim();
    if s.is_empty() {
        return String::new();
    }
    match s.rfind('#') {
        Some(pos) => s[pos + 1..].trim().to_string(),
        None => s.trim_start_matches('#').trim().to_string(),
    }
}

fn resolved_style_element(
    tree: &Tree,
    pm: NodeId,
    idx: &StyleIndex,
    max_hops: usize,
) -> Option<NodeId> {
    if let Some(inline) = dom::child(tree, pm, "Style") {
        return Some(inline);
    }
    let mut ref_str = dom::txt(tree, pm, "styleUrl").to_string();
    for _ in 0..max_hops {
        if ref_str.is_empty() {
            break;
        }
        let id = style_ref_id(&ref_str);
        if id.is_empty() {
            break;
        }
        if let Some(&style_id) = idx.styles.get(&id) {
            return Some(style_id);
        }
        let Some(&map_id) = idx.maps.get(&id) else {
            break;
        };
        let pairs = dom::children(tree, map_id, "Pair");
        let pair = pairs
            .iter()
            .copied()
            .find(|&p| dom::txt(tree, p, "key").eq_ignore_ascii_case("normal"))
            .or_else(|| pairs.first().copied());
        let Some(p) = pair else {
            break;
        };
        if let Some(inline) = dom::child(tree, p, "Style") {
            return Some(inline);
        }
        ref_str = dom::txt(tree, p, "styleUrl").to_string();
    }
    None
}

pub fn source_point_style(tree: &Tree, pm: NodeId, idx: &StyleIndex) -> (String, String, String) {
    let Some(style) = resolved_style_element(tree, pm, idx, 8) else {
        return (String::new(), String::new(), String::new());
    };
    let Some(is_el) = dom::first_descendant_by_local(tree, style, "IconStyle") else {
        return (String::new(), String::new(), String::new());
    };
    let icon = dom::first_descendant_by_local(tree, is_el, "href")
        .map(|h| {
            let raw = dom::el_text(tree, h);
            let last = raw.rsplit('/').next().unwrap_or("");
            last.split(['?', '#']).next().unwrap_or("").to_string()
        })
        .unwrap_or_default();
    let color = kml_color_to_hex(dom::txt(tree, is_el, "color"));
    let scale = dom::txt(tree, is_el, "scale").to_string();
    (icon, color, scale)
}

fn material_from_source_icon(tree: &Tree, pm: NodeId) -> &'static str {
    if !dom::has_geom(tree, pm, "Point") {
        return "";
    }
    let idx = StyleIndex::build(tree);
    let (icon, _, _) = source_point_style(tree, pm, &idx);
    let icon_l = icon.to_lowercase();
    if icon_l.is_empty() {
        return "";
    }
    if icon_l.contains("ranger_station")
        || icon_l.contains("ranger-station")
        || icon_l.contains("rangerstation")
    {
        "POP"
    } else if icon_l.contains("cross_hairs")
        || icon_l.contains("cross-hairs")
        || icon_l.contains("crosshairs")
        || icon_l.contains("cross_hair")
        || icon_l.contains("cross-hair")
    {
        "FDT"
    } else if icon_l.contains("triangle") {
        "FAT"
    } else if icon_l.contains("forbidden") {
        "JOINT CLOSURE"
    } else if icon_l.contains("homegardenbusiness")
        || icon_l.contains("home_garden_business")
        || icon_l.contains("home-garden-business")
    {
        "CUSTOMER"
    } else if icon_l.contains("square") {
        "HANDHOLE"
    } else if icon_l.contains("placemark_circle")
        || icon_l.contains("placemark-circle")
        || icon_l.contains("placemarkcircle")
    {
        "POLE"
    } else {
        ""
    }
}

fn local_material_hint(tree: &Tree, pm: NodeId) -> &'static str {
    let geom = geometry_name(tree, pm);
    let name = dom::txt(tree, pm, "name");
    let desc = dom::txt(tree, pm, "description");
    let fields = dom::data_fields(tree, pm)
        .into_iter()
        .filter(|(k, _)| !k.eq_ignore_ascii_case("OriginalFolderPath"))
        .map(|(k, v)| format!("{k} {v}"))
        .collect::<Vec<_>>()
        .join(" ");
    let item_text = format!("{name} {desc} {fields}").to_uppercase();

    if geom == "Point" {
        if is_slack_support_pole(tree, pm) {
            return "POLE";
        }
        if re_pop_olt_word().is_match(&item_text) {
            return "OLT";
        }
        if re_odc_fdt().is_match(&item_text) {
            return "FDT";
        }
        if re_otb_fat().is_match(&item_text) {
            return "FAT";
        }
        if re_jb_jc().is_match(&item_text) {
            return "JOINT CLOSURE";
        }
        if re_hh().is_match(&item_text) {
            return "HANDHOLE";
        }
        if item_text.contains("SLACK") || item_text.contains("SLCK") {
            return "SLACK HANGER";
        }
        if re_hp_kw_loose().is_match(&item_text) {
            return "CUSTOMER";
        }
        if re_pole_tiang_word().is_match(&item_text) {
            return "POLE";
        }
    }

    for raw in local_material_folders(tree, pm) {
        let u = raw.trim().to_uppercase();
        if geom == "Point" {
            if u == "OLT"
                || u == "POP"
                || u.starts_with("OLT ")
                || u.starts_with("OLT_")
                || u.starts_with("OLT-")
                || u.starts_with("OLT.")
                || u.starts_with("POP ")
                || u.starts_with("POP_")
                || u.starts_with("POP-")
                || u.starts_with("POP.")
            {
                return "OLT";
            }
            if u == "FDT"
                || u == "ODC"
                || u.starts_with("FDT ")
                || u.starts_with("FDT_")
                || u.starts_with("FDT-")
                || u.starts_with("FDT.")
                || u.starts_with("ODC ")
                || u.starts_with("ODC_")
                || u.starts_with("ODC-")
                || u.starts_with("ODC.")
            {
                return "FDT";
            }
            if u == "FAT"
                || u == "OTB"
                || u.starts_with("FAT ")
                || u.starts_with("FAT_")
                || u.starts_with("FAT-")
                || u.starts_with("FAT.")
                || u.starts_with("OTB ")
                || u.starts_with("OTB_")
                || u.starts_with("OTB-")
                || u.starts_with("OTB.")
            {
                return "FAT";
            }
            if u.contains("JB BRANCH")
                || u.contains("JB BRANC")
                || u.contains("JOINT CLOSURE")
                || u == "JB"
                || u.starts_with("JB ")
                || u == "JC"
                || u.starts_with("JC ")
            {
                return "JOINT CLOSURE";
            }
            if u == "HH" || u.starts_with("HH ") || re_hh_strict().is_match(&u) {
                return "HANDHOLE";
            }
            if u.contains("SLACK") || u.contains("SLCK") {
                return "SLACK HANGER";
            }
            if u == "HP" || re_hp_kw_loose().is_match(&u) {
                return "CUSTOMER";
            }
            if re_pole_tiang().is_match(&u) {
                return "POLE";
            }
        }
        if geom == "LineString" && re_local_cable_folder().is_match(&u) {
            return "CABLE";
        }
    }

    let visual = material_from_source_icon(tree, pm);
    if visual == "POP" {
        "OLT"
    } else {
        visual
    }
}

fn ftth_asset_type_inner(tree: &Tree, pm: NodeId, converted: bool) -> String {
    if dom::has_geom(tree, pm, "Point") {
        if is_slack_hanger(tree, pm) {
            return "SLACK HANGER".to_string();
        }
        let leaf = dom::folders_path(tree, pm)
            .last()
            .map(|s| s.trim().to_uppercase())
            .unwrap_or_default();
        if leaf == "SLACK" || leaf == "SLACK HANGER" || leaf == "SLACKHANGER" || leaf == "SLCK" {
            return "SLACK HANGER".to_string();
        }
        let meta = converted_field_value(tree, pm, &["DEVICETYPE", "TYPE"]).to_uppercase();
        if matches!(
            meta.as_str(),
            "SLACK" | "SLACK HANGER" | "SLACKHANGER" | "SLCK"
        ) {
            return "SLACK HANGER".to_string();
        }
    }
    if converted {
        let (asset, _) = converted_material(tree, pm);
        if asset != "UNKNOWN" {
            return asset.to_string();
        }
        if is_slack_hanger(tree, pm) {
            return "SLACK HANGER".to_string();
        }
        if is_drop_wire(tree, pm) {
            return "DROP WIRE".to_string();
        }
        let folder = classify_lastmile_inner(tree, pm, true);
        let s = ftth_context(tree, pm);
        if folder == "POP" {
            return "OLT".to_string();
        }
        if folder == "DISTRIBUTION CABLE" {
            return "CABLE".to_string();
        }
        if folder.starts_with("NEW POLE")
            || folder.starts_with("EXISTING POLE")
            || re_pole_tiang().is_match(&s)
        {
            return "POLE".to_string();
        }
        if folder == "REVIEW" {
            return if geometry_name(tree, pm) == "Polygon" {
                "BOUNDARY".to_string()
            } else {
                "UNKNOWN".to_string()
            };
        }
        return folder;
    }

    if is_drop_wire(tree, pm) {
        "DROP WIRE".to_string()
    } else if is_slack_hanger(tree, pm) {
        "SLACK HANGER".to_string()
    } else if dom::has_geom(tree, pm, "Polygon") {
        "BOUNDARY".to_string()
    } else if dom::has_geom(tree, pm, "LineString") {
        let u = utility_audit(tree, pm);
        if !u.kind.is_empty() {
            u.kind
        } else if is_cable_inner(tree, pm, converted) {
            "CABLE".to_string()
        } else {
            "UNKNOWN".to_string()
        }
    } else if dom::has_geom(tree, pm, "Point") {
        let h = local_material_hint(tree, pm);
        if h == "POP" {
            "OLT".to_string()
        } else if !h.is_empty() {
            h.to_string()
        } else {
            "UNKNOWN".to_string()
        }
    } else {
        "UNKNOWN".to_string()
    }
}

pub fn ftth_asset_type(tree: &Tree, pm: NodeId) -> String {
    ftth_asset_type_inner(tree, pm, is_converted_doc(tree))
}

pub fn pole_type_strict(s: &str) -> &'static str {
    let types = ["9-4", "7-2.5", "7-3", "7-4"];
    for t in types {
        let mut from = 0;
        while let Some(pos) = s[from..].find(t) {
            let start = from + pos;
            let end = start + t.len();
            let left_ok = s[..start]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_ascii_digit());
            let right_ok = s[end..].chars().next().is_none_or(|c| !c.is_ascii_digit());
            if left_ok && right_ok {
                return t;
            }
            from = start + 1;
        }
    }
    ""
}

fn pole_height_hint(tree: &Tree, pm: NodeId) -> usize {
    let s = ftth_context(tree, pm);
    let folders: Vec<String> = dom::folders_path(tree, pm)
        .into_iter()
        .map(|x| x.trim().to_uppercase())
        .collect();
    let mut candidates = folders.clone();
    candidates.push(dom::txt(tree, pm, "name").to_uppercase());
    candidates.push(dom::txt(tree, pm, "description").to_uppercase());
    for (k, v) in dom::data_fields(tree, pm) {
        candidates.push(format!("{k} {v}").to_uppercase());
    }
    let all = candidates.join(" / ");
    if re_pole_height_9().is_match(&all) {
        return 9;
    }
    if re_pole_height_7().is_match(&all) {
        return 7;
    }
    if re_pole_tiang_word().is_match(&s) {
        for part in folders.iter().rev() {
            if part == "9" {
                return 9;
            }
            if part == "7" {
                return 7;
            }
        }
    }
    0
}

pub fn pole_type_strict_pm(tree: &Tree, pm: NodeId, folder: &str) -> &'static str {
    let ctx = ftth_context(tree, pm);
    let explicit = pole_type_strict(&ctx);
    if !explicit.is_empty() {
        return explicit;
    }
    if !folder.is_empty() {
        let from_folder = pole_type_strict(folder);
        if !from_folder.is_empty() {
            return from_folder;
        }
    }
    let is_source = !is_converted_doc(tree);
    if is_source {
        match pole_height_hint(tree, pm) {
            9 => return "9-4",
            7 => return "7-4",
            _ => {}
        }
    }
    if dom::has_geom(tree, pm, "Point") {
        let idx = StyleIndex::build(tree);
        let (_, color, _) = source_point_style(tree, pm, &idx);
        let color_u = color.to_uppercase();
        if !color_u.is_empty() && color_u != "FFFFFF" {
            match color_u.as_str() {
                "AA00FF" => return "7-2.5",
                "00FFFF" => return "7-3",
                "00FF00" => return "7-4",
                "FF0000" => return "9-4",
                _ => {}
            }
        }
    }
    if is_source {
        let own = ownership_context(tree, pm);
        if own == "EXISTING" || own == "THIRD PARTY" {
            return "7-4";
        }
    }
    ""
}

fn ftth_company_brand(name: &str, leaf: &str) -> String {
    let t = name.to_lowercase();
    if re_t7_inch().is_match(name) || t.contains("penanda") {
        return String::new();
    }
    if contains_word_ci(&t, "new pole") || contains_word_ci(&t, "np") {
        return String::new();
    }
    if re_mti_emr().is_match(&name.to_uppercase()) {
        return String::new();
    }
    const BRANDS: &[(&str, &[&str])] = &[
        ("TELKOM", &["telkom", "tlkm", "tel"]),
        ("PLN", &["pln", "pju"]),
        ("INDIHOME", &["indihome"]),
        (
            "LINKNET",
            &["linknet", "link net", "lingnet", "linket", "linmet", "ln"],
        ),
        ("BIZNET", &["biznet", "biz net"]),
        ("FMI", &["fmi"]),
    ];
    for &(brand, kws) in BRANDS {
        if kws.iter().any(|kw| contains_word_ci(&t, kw)) {
            return brand.to_string();
        }
    }
    if re_ln_num().is_match(name) {
        return "LINKNET".to_string();
    }
    if let Some(caps) = re_pole_brand_folder().captures(leaf.trim()) {
        let b = caps
            .get(1)
            .map(|m| m.as_str().to_uppercase())
            .unwrap_or_default();
        if !matches!(b.as_str(), "PARTNER" | "BOUNDARY" | "MTI" | "EMR") {
            return b;
        }
    }
    String::new()
}

pub fn pole_target_folder(tree: &Tree, pm: NodeId, folder: &str) -> String {
    let ptype = pole_type_strict_pm(tree, pm, folder);
    if ptype.is_empty() {
        return String::new();
    }
    let own = ownership_context(tree, pm);
    let s = ftth_context(tree, pm);
    let base = if own == "EXISTING" || own == "THIRD PARTY" {
        format!(
            "EXISTING POLE PARTNER {}",
            if ptype.starts_with('9') { "9-4" } else { ptype }
        )
    } else if own == "NEW" || re_mti_emr().is_match(&s) {
        format!("NEW POLE {ptype}")
    } else {
        format!(
            "EXISTING POLE PARTNER {}",
            if ptype.starts_with('9') { "9-4" } else { ptype }
        )
    };
    let old = rewrite_pole_folder(base, tree, pm);
    if old.is_empty() {
        return old;
    }
    let path = dom::folders_path(tree, pm);
    let leaf = path.last().map(|s| s.as_str()).unwrap_or(folder);
    let brand = ftth_company_brand(dom::txt(tree, pm, "name"), leaf);
    if brand == "PLN" && !old.starts_with("EXISTING POLE PARTNER 9-4") && !old.contains("9-4") {
        return "EXISTING POLE PARTNER 9-4".to_string();
    }
    old
}

pub fn cable_core_ftth(tree: &Tree, pm: NodeId) -> usize {
    let (c1, _) = audit_core(tree, pm);
    if c1 > 0 {
        return c1;
    }
    core_from_item(tree, pm).0
}

fn cable_folder_level(tree: &Tree, pm: NodeId) -> &'static str {
    let mut levels = Vec::new();
    for part in dom::folders_path(tree, pm) {
        let lvl = canonical_asset_class_folder(&part);
        if !lvl.is_empty() && !levels.contains(&lvl) {
            levels.push(lvl);
        }
    }
    if levels.contains(&"REVIEW") {
        return "REVIEW";
    }
    levels
        .into_iter()
        .find(|&l| matches!(l, "CLUSTER" | "SUBFEEDER" | "FEEDER"))
        .unwrap_or("")
}

pub fn raw_cable_level_ftth(tree: &Tree, pm: NodeId) -> (String, String) {
    let level = cable_folder_level(tree, pm);
    if !level.is_empty() && level != "REVIEW" {
        return (level.to_string(), format!("CABLE_SOURCE_FOLDER_{level}"));
    }
    (
        "REVIEW".to_string(),
        if level == "REVIEW" {
            "SOURCE_REVIEW".to_string()
        } else {
            "CABLE_LEVEL_FOLDER_NOT_FOUND".to_string()
        },
    )
}

fn topology_explicit_ftth(tree: &Tree, pm: NodeId) -> (&'static str, &'static str) {
    let s = ftth_context(tree, pm);
    if re_topo_hybrid().is_match(&s) {
        ("HYBRID", "ITEM")
    } else if re_topo_ug().is_match(&s) {
        ("UNDERGROUND", "ITEM")
    } else if re_topo_ae().is_match(&s) {
        ("AERIAL", "ITEM")
    } else {
        ("", "")
    }
}

struct InfraTopologyIndex {
    poles: Vec<(f64, f64)>,
    handholes: Vec<(f64, f64)>,
    ug_lines: Vec<Vec<(f64, f64)>>,
}

impl InfraTopologyIndex {
    fn build(tree: &Tree) -> Self {
        let converted = is_converted_doc(tree);
        let mut poles = Vec::new();
        let mut handholes = Vec::new();
        let mut ug_lines = Vec::new();
        for pm in dom::placemarks(tree, tree.root) {
            if dom::has_geom(tree, pm, "Point") {
                let asset = ftth_asset_type_inner(tree, pm, converted);
                if asset == "POLE" {
                    if let Some(pt) = dom::coord_list_ftth(tree, pm, "Point").into_iter().next() {
                        poles.push(pt);
                    }
                } else if asset == "HANDHOLE" {
                    if let Some(pt) = dom::coord_list_ftth(tree, pm, "Point").into_iter().next() {
                        handholes.push(pt);
                    }
                }
            } else if dom::has_geom(tree, pm, "LineString") {
                let util = utility_audit(tree, pm);
                if util.kind == "SUBDUCT" || util.kind == "SEWER" {
                    let pts = dom::coord_list_ftth(tree, pm, "LineString");
                    if pts.len() > 1 {
                        ug_lines.push(pts);
                    }
                }
            }
        }
        Self {
            poles,
            handholes,
            ug_lines,
        }
    }
}

fn point_to_line_min_meters(point: (f64, f64), line: &[(f64, f64)]) -> f64 {
    if line.len() < 2 {
        return f64::INFINITY;
    }
    let lat = point.1 * std::f64::consts::PI / 180.0;
    let cos = {
        let c = lat.cos();
        if c == 0.0 {
            1.0
        } else {
            c
        }
    };
    let local = |p: (f64, f64)| -> (f64, f64) {
        ((p.0 - point.0) * 111320.0 * cos, (p.1 - point.1) * 110540.0)
    };
    let mut best = f64::INFINITY;
    for i in 1..line.len() {
        let d = dom::seg_dist2_ftth((0.0, 0.0), local(line[i - 1]), local(line[i])).sqrt();
        if d < best {
            best = d;
        }
    }
    best
}

fn line_to_line_min_meters(a: &[(f64, f64)], b: &[(f64, f64)]) -> f64 {
    if a.len() < 2 || b.len() < 2 {
        return f64::INFINITY;
    }
    let mut best = f64::INFINITY;
    for &p in a {
        best = best.min(point_to_line_min_meters(p, b));
        if best <= 2.0 {
            return best;
        }
    }
    for &p in b {
        best = best.min(point_to_line_min_meters(p, a));
        if best <= 2.0 {
            return best;
        }
    }
    best
}

pub fn detect_topology_fallback(tree: &Tree) -> &'static str {
    let key_ptr = tree as *const Tree as usize;
    let key_len = tree.nodes.len();
    if let Some(cached) = DOC_CACHE.with(|c| {
        let b = c.borrow();
        if b.tree_ptr == key_ptr && b.node_count == key_len {
            b.topology_fallback
        } else {
            None
        }
    }) {
        return cached;
    }
    let val = detect_topology_fallback_uncached(tree);
    DOC_CACHE.with(|c| {
        let mut b = c.borrow_mut();
        if b.tree_ptr == key_ptr && b.node_count == key_len {
            b.topology_fallback = Some(val);
        }
    });
    val
}

fn detect_topology_fallback_uncached(tree: &Tree) -> &'static str {
    let converted = is_converted_doc(tree);
    let mut has_ae = false;
    let mut has_ug = false;
    for pm in dom::placemarks(tree, tree.root) {
        if !dom::has_geom(tree, pm, "Point") {
            continue;
        }
        let folder = classify_lastmile_inner(tree, pm, converted);
        if folder.starts_with("NEW POLE") || folder.starts_with("EXISTING POLE") {
            has_ae = true;
        }
        if folder == "HANDHOLE" {
            has_ug = true;
        }
    }
    match (has_ae, has_ug) {
        (true, true) => "HYBRID",
        (false, true) => "UNDERGROUND",
        (true, false) => "AERIAL",
        (false, false) => "HYBRID",
    }
}

fn infer_cable_topology(
    tree: &Tree,
    pm: NodeId,
    line: &[(f64, f64)],
    idx: &InfraTopologyIndex,
) -> &'static str {
    let (exp, _) = topology_explicit_ftth(tree, pm);
    if !exp.is_empty() {
        return exp;
    }
    if line.len() > 1 {
        let ae = idx
            .poles
            .iter()
            .any(|&p| point_to_line_min_meters(p, line) <= 35.0);
        let mut ug = idx
            .handholes
            .iter()
            .any(|&p| point_to_line_min_meters(p, line) <= 35.0);
        if !ug {
            ug = idx
                .ug_lines
                .iter()
                .any(|l| line_to_line_min_meters(line, l) <= 20.0);
        }
        if ae && ug {
            return "HYBRID";
        }
        if ug {
            return "UNDERGROUND";
        }
        if ae {
            return "AERIAL";
        }
    }
    detect_topology_fallback(tree)
}

pub fn cable_refs_ftth(tree: &Tree) -> Vec<CableRef> {
    let mut refs = Vec::new();
    for pm in dom::placemarks(tree, tree.root) {
        if !is_cable(tree, pm) || is_drop_wire(tree, pm) || !dom::has_geom(tree, pm, "LineString") {
            continue;
        }
        let pts = dom::coord_list_ftth(tree, pm, "LineString");
        if pts.len() <= 1 {
            continue;
        }
        let (level, level_source) = raw_cable_level_ftth(tree, pm);
        refs.push(CableRef {
            pm,
            pts,
            sec: section_ftth(tree, pm),
            code: fdt_code_ftth(tree, pm),
            core: cable_core_ftth(tree, pm),
            topology: String::new(),
            level,
            level_source,
        });
    }
    if !refs.is_empty() {
        let idx = InfraTopologyIndex::build(tree);
        for r in &mut refs {
            r.topology = infer_cable_topology(tree, r.pm, &r.pts, &idx).to_string();
        }
    }
    refs
}

pub fn existing_converted_level(tree: &Tree, pm: NodeId) -> String {
    if !is_converted_doc(tree) {
        return String::new();
    }
    dom::folders_path(tree, pm)
        .into_iter()
        .map(|s| canonical_asset_class_folder(&s))
        .find(|s| !s.is_empty())
        .unwrap_or("")
        .to_string()
}

pub fn metadata_level(tree: &Tree, pm: NodeId) -> String {
    for (k, v) in harvest_metadata(tree, pm) {
        let ku = k.trim().to_uppercase();
        if !matches!(
            ku.as_str(),
            "ASSET_CLASS"
                | "ASSET CLASS"
                | "ASSETCLASS"
                | "NETWORK_LEVEL"
                | "NETWORK LEVEL"
                | "LEVEL"
        ) {
            continue;
        }
        let raw = collapse_ws(&v.trim().to_uppercase().replace(['_', '-'], " "));
        if raw == "CLUSTER" {
            return "CLUSTER".to_string();
        }
        if raw == "SUBFEEDER" || raw == "SUB FEEDER" {
            return "SUBFEEDER".to_string();
        }
        if raw == "FEEDER" {
            return "FEEDER".to_string();
        }
    }
    String::new()
}

fn folder_item_asset_class_inner(tree: &Tree, pm: NodeId, converted: bool) -> String {
    let fp = dom::folders_path(tree, pm);
    if let Some(explicit) = fp
        .iter()
        .map(|s| canonical_asset_class_folder(s))
        .find(|s| !s.is_empty())
    {
        if explicit != "REVIEW" {
            return explicit.to_string();
        }
    }
    let path: Vec<String> = fp.iter().map(|x| x.trim().to_uppercase()).collect();
    let asset = ftth_asset_type_inner(tree, pm, converted);
    if path
        .iter()
        .any(|x| re_line_alpha().is_match(x) || re_cluster_folder_kw().is_match(x))
    {
        return "CLUSTER".to_string();
    }
    if matches!(asset.as_str(), "FDT" | "FAT" | "CUSTOMER") {
        return "CLUSTER".to_string();
    }
    if asset == "OLT" || path.iter().any(|x| re_pop_olt_or_junc().is_match(x)) {
        return "FEEDER".to_string();
    }
    let mut cur = tree
        .nodes
        .get(pm)
        .and_then(|n| n.as_ref())
        .and_then(|e| e.parent);
    while let Some(nid) = cur {
        let Some(el) = tree.nodes.get(nid).and_then(|n| n.as_ref()) else {
            break;
        };
        let loc = dom::local_name(&el.tag);
        if loc == "Document" {
            break;
        }
        if loc == "Folder" {
            let names: Vec<String> = dom::children(tree, nid, "Folder")
                .into_iter()
                .map(|f| dom::txt(tree, f, "name").trim().to_uppercase())
                .collect();
            if names
                .iter()
                .any(|x| re_line_alpha().is_match(x) || re_cluster_child_kw().is_match(x))
            {
                return "CLUSTER".to_string();
            }
            if names.iter().any(|x| re_pop_olt_or_junc().is_match(x)) {
                return "FEEDER".to_string();
            }
            let has_cable = names.iter().any(|x| re_cable_child_kw().is_match(x));
            let has_support = names.iter().any(|x| re_support_child_kw().is_match(x));
            if has_cable && has_support {
                return "SUBFEEDER".to_string();
            }
        }
        cur = el.parent;
    }
    String::new()
}

pub fn folder_item_asset_class(tree: &Tree, pm: NodeId) -> String {
    folder_item_asset_class_inner(tree, pm, is_converted_doc(tree))
}

pub fn boundary_style_renderable(tree: &Tree, pm: NodeId, idx: &StyleIndex) -> bool {
    let Some(style) = resolved_style_element(tree, pm, idx, 6) else {
        return false;
    };
    dom::first_descendant_by_local(tree, style, "LineStyle").is_some()
        || dom::first_descendant_by_local(tree, style, "PolyStyle").is_some()
}

pub fn source_line_style(tree: &Tree, pm: NodeId, idx: &StyleIndex) -> (String, String) {
    let Some(style) = resolved_style_element(tree, pm, idx, 8) else {
        return (String::new(), String::new());
    };
    let Some(line) = dom::first_descendant_by_local(tree, style, "LineStyle") else {
        return (String::new(), String::new());
    };
    (
        dom::txt(tree, line, "color").to_string(),
        dom::txt(tree, line, "width").to_string(),
    )
}
