use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::config::ATOM_NS;
use crate::pipeline::geometry::{
    LineIndex, LineKey, bbox_area, get_line, get_point, polygon_outer_coords, polygon_perimeter,
};
use crate::pipeline::s2::{L_CLUSTER, L_FEEDER, L_REVIEW, L_SUBFEEDER, prune_empty_folders};
use crate::xml_dom::XmlNode;

static RE_SXX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"-S(\d\d)").unwrap());
static RE_CORE_SXX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"-(\d{2})-S(\d\d)(?:-[A-Za-z0-9]+)*$").unwrap());
static RE_MAIN_CABLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"-(\d{2})-S(\d\d)$").unwrap());
static RE_DCODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"-D(\d{2,3})").unwrap());
static RE_START_SXX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[Ss](\d\d)(?:\s|\(|$)").unwrap());
static RE_PAREN_TRAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\(.*").unwrap());
static RE_PATH_SXX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[Ss](\d\d)").unwrap());
static RE_SXX_XX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)-S\d\d-XX").unwrap());
static RE_EXT_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bext\b").unwrap());
static RE_FDT_START: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^fdt").unwrap());
static RE_FAT_CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"-S\d\d-.*?[A-H]\d\d").unwrap());
static RE_JB_CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)-S\d\d-jb").unwrap());
static RE_WORD_JB: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bjb\b").unwrap());
static RE_EXACT_JB: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s*jb\s*$").unwrap());
static RE_HP_A: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([A-H])(\d{2})").unwrap());
static RE_JAB: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"-ja?b").unwrap());
static RE_TOK_SXX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^S(\d\d)$").unwrap());
static RE_TOK_HPA: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([A-H])(\d{2})(?: \(\d+\))?$").unwrap());
static RE_HH_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bhh\b").unwrap());
static RE_CODE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b([A-Z]{2,4})-[A-Z]{3}-[A-Z]\d{2}\b").unwrap());
static RE_SURVEY_SHORT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^D(\d{2})-S\d{2}").unwrap());
static RE_SURVEY_FEEDER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)feeder").unwrap());
static RE_SURVEY_CABLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)cable|distribusi|main|route").unwrap());
static RE_NP_RAW: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*np(?:\d|\s|-|$)").unwrap());
static RE_SURVEY_OWNERS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"telkom|pln|mti|moratel|linknet|\bln\b").unwrap());
static RE_MTI_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bMTI\b").unwrap());
static RE_POLE_COUNT_PATH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^pole(?:\s+\w+)?\s*\(\s*\d+\s*\)$").unwrap());
static RE_POLE_DCODE_PATH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^pole\b.*D\d{2,3}\b").unwrap());
static RE_POLE_FEEDER_PARENS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^pole\s+feeder\s*\(.*\)$").unwrap());
static RE_JB_BRANCH_PARENS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)jb\s+branching\s*\(\s*\d+\s*\)").unwrap());
static RE_HP_SA: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^S\d\d[- ]([A-Ha-h])(\d{2})$").unwrap());
static RE_HP_S_PREFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^S\d\d-").unwrap());
static RE_HP_COLON: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[Hh][Pp]\s*[: ]([A-Ha-h])(\d{2})$").unwrap());
static RE_HP_PLAIN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([A-Ha-h])(\d{2})$").unwrap());
static RE_ONLY_D: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[Dd]\d{2,3}$").unwrap());
static RE_LN_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bln\b").unwrap());
static RE_LINKNET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"linknet").unwrap());
static RE_NP_NEW: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*np[\s\-]|^\s*np$").unwrap());
static RE_POLE_HM: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"['\s](\d{1,2})\s*M?\z").unwrap());
static RE_9_4: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b9[- ]4\b").unwrap());
static RE_12_12: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b12[- ]12\b").unwrap());
static RE_T_HEIGHT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)T\d{1,2}-(\d{1,2})$").unwrap());
static RE_PLN_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bpln\b|pln-").unwrap());
static RE_EXT_9M: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|[^0-9])9(?:[Mm\s]|$)").unwrap());
static RE_D_TOKEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"D\d{2,3}").unwrap());

const BCD: &[u8] = b"ABCDEFGHIJKLM";

const LINE_ORDER_LEAD: &[&str] = &["BOUNDARY FAT", "FAT", "HP COVER"];
const LINE_ORDER_TAIL: &[&str] = &["JOINT CLOSURE", "DISTRIBUTION CABLE", "SLACK HANGER"];
const CLUSTER_ORDER_LEAD: &[&str] = &["BOUNDARY CLUSTER", "FDT"];
const FEEDER_ORDER_LEAD: &[&str] = &["OLT", "CABLE"];
const FEEDER_ORDER_TAIL: &[&str] = &["JOINT CLOSURE", "SLACK HANGER"];

pub fn cable_section(nm: &str) -> Option<String> {
    if let Some(cap) = RE_MAIN_CABLE.captures(nm) {
        return Some(cap[2].to_string());
    }
    if let Some(cap) = RE_CORE_SXX.captures(nm) {
        return Some(cap[2].to_string());
    }
    if let Some(cap) = RE_SXX.captures(nm) {
        return Some(cap[1].to_string());
    }
    if let Some(cap) = RE_START_SXX.captures(nm) {
        return Some(cap[1].to_string());
    }
    None
}

pub fn section_letter(sec: &str) -> &'static str {
    if let Ok(idx) = sec.parse::<usize>()
        && idx >= 1
        && idx - 1 < BCD.len()
    {
        return std::str::from_utf8(&BCD[idx - 1..idx]).unwrap_or("A");
    }
    "A"
}

pub fn fdt_rank(dset: &BTreeSet<u32>, dcode: Option<u32>) -> Option<usize> {
    let dc = dcode?;
    if dset.len() <= 1 {
        return None;
    }
    dset.iter().position(|x| *x == dc).map(|idx| idx + 1)
}

pub fn doc_dset(root: &XmlNode) -> BTreeSet<u32> {
    let mut set = BTreeSet::new();
    let mut stack = vec![root];
    while let Some(el) = stack.pop() {
        if el.local == "Folder" || el.local == "Placemark" {
            let nm = el.child_text("name").unwrap_or("");
            for cap in RE_DCODE.captures_iter(nm) {
                if let Ok(v) = cap[1].parse::<u32>() {
                    set.insert(v);
                }
            }
        }
        for c in &el.children {
            stack.push(c);
        }
    }
    set
}

fn dcode_all(tok: &str) -> Vec<u32> {
    let b = tok.as_bytes();
    let n = b.len();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < n {
        if b[i] == b'D' && (i == 0 || !b[i - 1].is_ascii_alphanumeric()) {
            let start = i + 1;
            let mut end = start;
            while end < n && end - start < 3 && b[end].is_ascii_digit() {
                end += 1;
            }
            if end - start >= 2 && (end == n || !b[end].is_ascii_alphanumeric())
                && let Ok(v) = tok[start..end].parse::<u32>()
            {
                out.push(v);
                i = end;
                continue;
            }
        }
        i += 1;
    }
    out
}

#[inline]
fn dcode_search(tok: &str) -> Option<u32> {
    dcode_all(tok).into_iter().next()
}

pub fn project_dcode(name: &str) -> Option<u32> {
    dcode_search(name)
}

pub fn path_dcode(path: &[String], own: Option<u32>) -> Option<u32> {
    let codes: Vec<Vec<u32>> = path.iter().map(|t| dcode_all(t)).collect();
    for (i, cs) in codes.iter().enumerate() {
        if cs.len() == 1 {
            return Some(cs[0]);
        }
        if cs.len() > 1 {
            let has_deeper = codes[i + 1..].iter().any(|c| !c.is_empty());
            if has_deeper {
                continue;
            }
            return Some(cs[0]);
        }
    }
    own
}

fn project_codes(project: &str) -> Vec<&str> {
    project
        .split('&')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect()
}

fn project_region(project: &str) -> &str {
    project_codes(project)
        .first()
        .and_then(|c| c.split('-').next())
        .unwrap_or("")
}

fn is_own_coded_str(nm: &str, project: &str) -> bool {
    project_codes(project).iter().any(|code| nm.contains(code))
}

fn project_design_number(project: &str) -> &str {
    let Some(first) = project_codes(project).first().copied() else {
        return "";
    };
    let mut parts = first.split('-');
    let _ = parts.next();
    let _ = parts.next();
    if let Some(p2) = parts.next()
        && let Some(rest) = p2.strip_prefix('D')
    {
        return rest;
    }
    ""
}

fn foreign_region(nm: &str, project: &str) -> bool {
    let Some(m) = RE_CODE_RE.captures(nm) else {
        return false;
    };
    if is_own_coded_str(nm, project) {
        return false;
    }
    let f_region = &m[1];
    let own_region = project_region(project);
    if f_region != own_region {
        let full = m.get(0).unwrap().as_str();
        let mut parts = full.split('-');
        let _ = parts.next();
        let _ = parts.next();
        if let Some(p2) = parts.next()
            && let Some(f_design) = p2.strip_prefix('D')
        {
            return f_design != project_design_number(project);
        }
    }
    false
}

pub fn survey_cable_mismatch(s2_doc: &XmlNode, project: &str) -> bool {
    let own = project_dcode(project);
    let mut found = false;

    fn walk(el: &XmlNode, path: &[String], own: Option<u32>, found: &mut bool) {
        if *found {
            return;
        }
        for ch in &el.children {
            if ch.local == "Folder" {
                let mut np = path.to_vec();
                np.push(ch.child_text("name").unwrap_or("").to_string());
                walk(ch, &np, own, found);
            } else if ch.local == "Placemark" {
                let nm = ch.child_text("name").unwrap_or("").replace('\u{200b}', "");
                let Some(cap) = RE_SURVEY_SHORT.captures(&nm) else {
                    continue;
                };
                if let Ok(n) = cap[1].parse::<u32>() {
                    if own == Some(n) {
                        continue;
                    }
                    if path.iter().any(|t| RE_SURVEY_FEEDER.is_match(t)) {
                        continue;
                    }
                    if path.iter().any(|t| RE_SURVEY_CABLE.is_match(t)) {
                        *found = true;
                        return;
                    }
                }
            }
        }
    }

    let doc = s2_doc.document().unwrap_or(s2_doc);
    for top in &doc.children {
        if top.local == "Folder" {
            let path = vec![top.child_text("name").unwrap_or("").to_string()];
            walk(top, &path, own, &mut found);
        }
    }
    found
}

fn branching_jb_k(proj: Option<&XmlNode>) -> FxHashMap<String, usize> {
    let mut result = FxHashMap::default();
    let Some(p) = proj else {
        return result;
    };
    let root = p.document().unwrap_or(p);

    fn walk(folder: &XmlNode, result: &mut FxHashMap<String, usize>) {
        let nm = folder.folder_name().to_ascii_lowercase();
        for ch in &folder.children {
            if ch.local != "Folder" {
                continue;
            }
            let cnm = ch.folder_name();
            let clow = cnm.to_ascii_lowercase();
            if clow.contains("branch") && (nm.contains("distribusi") || nm.contains("main")) {
                for cc in &ch.children {
                    if cc.local == "Folder"
                        && let Some(cap) = RE_PATH_SXX.captures(cc.folder_name())
                    {
                        let cnt = cc.children.iter().filter(|c| c.local == "Placemark").count();
                        result.insert(cap[1].to_string(), cnt);
                    }
                }
                continue;
            }
            walk(ch, result);
        }
    }

    walk(root, &mut result);
    result
}

fn survey_pole_folds(nm: &str) -> bool {
    let s = nm.replace('\u{200b}', "");
    if RE_CODE_RE.is_match(&s) {
        return false;
    }
    let low = s.trim().to_ascii_lowercase();
    RE_NP_RAW.is_match(&low) || RE_SURVEY_OWNERS.is_match(&low)
}

#[allow(dead_code)]
fn mti_named(nm: &str) -> bool {
    let s = nm.replace('\u{200b}', "");
    RE_MTI_WORD.is_match(&s)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cat {
    Cable,
    Unknown,
    Boundary,
    BoundaryFat,
    Fdt,
    FdtExisting,
    Olt,
    Fat,
    Jb,
    Hp,
    Slack,
    Hh,
    Pole,
}

#[derive(Default)]
struct Extra {
    hh_ext: bool,
}

fn classify_placemark(pm: &XmlNode, project: &str, path: &[String]) -> (Cat, Option<String>, Extra) {
    let nm = pm.folder_name();
    let low = nm.to_ascii_lowercase();
    let toks: Vec<String> = path.iter().map(|p| p.trim().to_ascii_lowercase()).collect();
    let mut extra = Extra::default();

    if get_line(pm).is_some() {
        let mut sec = cable_section(nm);
        if sec.is_none() {
            for t in path {
                let s = RE_PAREN_TRAIL.replace(t.trim(), "");
                if let Some(cap) = RE_PATH_SXX.captures(&s) {
                    sec = Some(cap[1].to_string());
                    break;
                }
            }
        }
        return (Cat::Cable, sec, extra);
    }

    if RE_SXX_XX.is_match(nm) {
        return (Cat::Unknown, None, extra);
    }

    if low.contains("boundary")
        || low.contains("boundry")
        || low.contains("batas")
        || toks
            .iter()
            .any(|t| t == "boundary" || t == "boundry" || t.contains("batas"))
    {
        return (Cat::Boundary, None, extra);
    }

    if get_point(pm).is_some() {
        let own_coded = is_own_coded_str(nm, project);
        let ex = toks.iter().any(|t| {
            t.contains("existing") || RE_EXT_WORD.is_match(t) || t.starts_with("ext-")
        });
        if ex
            && own_coded
            && !["petikan", "reject", "ditolak", "asli"]
                .iter()
                .any(|k| low.contains(k))
        {
            return (Cat::Fdt, None, extra);
        }
    }

    if low.contains("olt") || toks.iter().any(|t| t == "olt") {
        return (Cat::Olt, None, extra);
    }

    if get_point(pm).is_some() {
        let ext_proj = {
            let re = Regex::new(&format!(r"(?i)^ext[\s-]*{}", regex::escape(project)))
                .unwrap_or_else(|_| Regex::new("$^").unwrap());
            re.is_match(nm)
        };
        let has_fdt_tok = toks.iter().any(|t| RE_FDT_START.is_match(t));
        if nm == project
            || ext_proj
            || (has_fdt_tok
                && !toks.iter().any(|t| t.contains("existing") || t.contains("ext "))
                && !(low.contains("existing") || low.contains("ext ")))
        {
            return (Cat::Fdt, None, extra);
        }
        if low.contains("fdt") || has_fdt_tok {
            if low.contains("existing")
                || low.contains("ext ")
                || toks.iter().any(|t| t.contains("existing"))
            {
                return (Cat::FdtExisting, None, extra);
            }
            return (Cat::Fdt, None, extra);
        }

        if RE_FAT_CODE.is_match(nm) {
            let sec = RE_SXX.captures(nm).map(|c| c[1].to_string());
            return (Cat::Fat, sec, extra);
        }

        if RE_JB_CODE.is_match(nm)
            || (RE_WORD_JB.is_match(nm) && path.iter().any(|t| RE_EXACT_JB.is_match(t)))
        {
            let sec = RE_SXX.captures(nm).map(|c| c[1].to_string());
            return (Cat::Jb, sec, extra);
        }

        let mut hp_num: Option<String> = None;
        let mut hp_sec: Option<String> = None;
        if let Some(cap) = RE_HP_A.captures(nm)
            && !RE_JAB.is_match(&low)
        {
            hp_num = Some(cap[1].to_string());
        }
        for t in path {
            let trimmed = t.trim();
            if hp_sec.is_none()
                && let Some(cap) = RE_TOK_SXX.captures(trimmed)
            {
                hp_sec = Some(cap[1].to_string());
            }
            if hp_num.is_none()
                && let Some(cap) = RE_TOK_HPA.captures(trimmed)
            {
                hp_num = Some(format!("{}{}", &cap[1], &cap[2]));
            }
        }
        if toks
            .iter()
            .any(|t| t.contains("housecount") || t.contains("house count") || t.contains("hp ") || t == "hp")
            || low.contains("housecount")
            || low.contains("house count")
        {
            let sec = RE_SXX
                .captures(nm)
                .map(|c| c[1].to_string())
                .or(hp_sec);
            let _ = hp_num;
            return (Cat::Hp, sec, extra);
        }

        if low.contains("slack") || toks.iter().any(|t| t.contains("slack")) {
            return (Cat::Slack, None, extra);
        }

        if RE_HH_WORD.is_match(&low)
            || low.contains("handhole")
            || low.contains("hand hole")
            || low.contains("chamber")
            || toks.iter().any(|t| {
                t == "hh" || t.contains("handhole") || t.contains("hand hole") || t.contains("chamber")
            })
        {
            extra.hh_ext = low.contains("ext")
                || low.contains("existing")
                || toks.iter().any(|t| t.contains("ext"));
            return (Cat::Hh, None, extra);
        }

        if low.contains("pole")
            || low.contains("tiang")
            || toks
                .iter()
                .any(|t| t.contains("pole") || t.contains("tiang"))
        {
            return (Cat::Pole, None, extra);
        }

        if toks.iter().any(|t| t == "boundary fat") || low.contains("boundary fat") {
            return (Cat::BoundaryFat, None, extra);
        }

        // Kode FDT/FAT dari project lain tetap merupakan asset yang valid.
        // Tanpa ini mereka jatuh ke REVIEW hanya karena beda kode project.
        if RE_CODE_RE.is_match(nm) || RE_DCODE.is_match(nm) {
            let is_existing = low.contains("existing")
                || toks.iter().any(|t| t.contains("existing") || t.contains("ext "));
            return (
                if is_existing { Cat::FdtExisting } else { Cat::Fdt },
                None,
                extra,
            );
        }
    }

    fn has_polygon(node: &XmlNode) -> bool {
        if node.local == "Polygon" {
            return true;
        }
        node.children.iter().any(has_polygon)
    }

    if has_polygon(pm) {
        let mut sec = None;
        for t in &toks {
            let s = RE_PAREN_TRAIL.replace(t.trim(), "");
            if let Some(cap) = RE_PATH_SXX.captures(&s) {
                sec = Some(cap[1].to_string());
                break;
            }
        }
        if let Some(s) = sec
            && toks.iter().any(|t| {
                t.contains("housecount") || t.contains("house count") || t.contains("mapstrain")
            })
        {
            return (Cat::BoundaryFat, Some(s), extra);
        }
        return (Cat::Boundary, None, extra);
    }

    (Cat::Unknown, None, extra)
}

#[derive(Clone)]
struct FlatItem {
    path: Vec<String>,
    pm: XmlNode,
    s2_order: usize,
}

fn flatten_level(folders: &[&XmlNode], base: &[String], order_map: &FxHashMap<usize, usize>) -> Vec<FlatItem> {
    let mut out = Vec::new();
    fn walk(
        elem: &XmlNode,
        path: &[String],
        order_map: &FxHashMap<usize, usize>,
        out: &mut Vec<FlatItem>,
    ) {
        for ch in &elem.children {
            if ch.local == "Folder" {
                let mut np = path.to_vec();
                np.push(ch.child_text("name").unwrap_or("").to_string());
                walk(ch, &np, order_map, out);
            } else if ch.local == "Placemark" {
                let ord = ch
                    .pmidx
                    .and_then(|id| order_map.get(&id).copied())
                    .unwrap_or(1 << 30);
                out.push(FlatItem {
                    path: path.to_vec(),
                    pm: ch.clone(),
                    s2_order: ord,
                });
            } else {
                walk(ch, path, order_map, out);
            }
        }
    }
    for f in folders {
        walk(f, base, order_map, &mut out);
    }
    out
}

fn partition_cluster(flat: Vec<FlatItem>, project: &str, survey: bool) -> (Vec<FlatItem>, Vec<FlatItem>) {
    let mut fold = Vec::new();
    let mut review = Vec::new();
    for item in flat {
        let toks: Vec<String> = item
            .path
            .iter()
            .map(|p| p.trim().to_ascii_lowercase())
            .collect();
        // Pole dengan annotation jumlah (`POLE EXT (159) / S01 (20)`) dulu
        // selalu dibuang ke REVIEW. Kalau path-nya punya seksi, pole itu masih
        // bisa ditempatkan ke LINE folder yang bersangkutan.
        let has_section = path_sec(&item.path).is_some() || line_letter_sec(&item.path).is_some();
        if toks
            .iter()
            .any(|t| RE_POLE_COUNT_PATH.is_match(t) || RE_POLE_DCODE_PATH.is_match(t))
            && !has_section
        {
            review.push(item);
            continue;
        }
        if toks.iter().any(|t| RE_POLE_FEEDER_PARENS.is_match(t)) && !has_section {
            review.push(item);
            continue;
        }
        if survey && toks.iter().any(|t| RE_JB_BRANCH_PARENS.is_match(t)) {
            review.push(item);
            continue;
        }
        if toks.iter().any(|t| {
            t.contains("petikan") || t.contains("reject") || t.contains("ditolak") || t.contains("asli")
        }) {
            review.push(item);
            continue;
        }
        if toks
            .iter()
            .any(|t| t.contains("existing") || t.contains("ext ") || t.contains("ext tiang"))
        {
            if foreign_region(item.pm.folder_name(), project)
                && !item.path.iter().any(|p| is_own_coded_str(p, project))
                && !has_section
            {
                review.push(item);
            } else {
                fold.push(item);
            }
        } else {
            fold.push(item);
        }
    }
    (fold, review)
}

fn path_sec(path: &[String]) -> Option<String> {
    for t in path {
        let s = RE_PAREN_TRAIL.replace(t.trim(), "");
        if let Some(cap) = RE_PATH_SXX.captures(&s) {
            return Some(cap[1].to_string());
        }
    }
    None
}

/// Seksi juga bisa berasal dari nama folder `LINE A`, `LINE B`, ... yang
/// dipakai desain tanpa kode `Sxx`. Dikembalikan dalam format dua digit agar
/// konsisten dengan `cable_section`/`path_sec`.
fn line_letter_sec(path: &[String]) -> Option<String> {
    for t in path {
        let s = t.trim().to_ascii_uppercase();
        let Some(rest) = s.strip_prefix("LINE ") else { continue };
        let Some(letter) = rest.chars().next() else { continue };
        if !letter.is_ascii_uppercase() {
            continue;
        }
        let n = (letter as u8 - b'A' + 1) as usize;
        if n <= BCD.len() {
            return Some(format!("{n:02}"));
        }
    }
    None
}

fn get_or_create_folder_idx(parent: &mut XmlNode, name: &str) -> usize {
    if let Some(pos) = parent
        .children
        .iter()
        .position(|c| c.local == "Folder" && c.folder_name() == name)
    {
        return pos;
    }
    let mut f = XmlNode::new("Folder");
    f.children.push(XmlNode::with_text("name", name));
    parent.children.push(f);
    parent.children.len() - 1
}

fn line_name(letter: &str, fdt_n: Option<usize>) -> String {
    match fdt_n {
        Some(n) => format!("LINE {letter} FDT {n}"),
        None => format!("LINE {letter}"),
    }
}

fn remove_styleurl(pm: &mut XmlNode) {
    pm.children.retain(|c| c.local != "styleUrl");
}

fn pole_category_nm(pm: &XmlNode, path: &[String]) -> String {
    let nm = pm.folder_name();
    let low = nm.to_ascii_lowercase();
    let toks: Vec<String> = path.iter().map(|p| p.trim().to_ascii_lowercase()).collect();

    let pe_marker = low.contains("pe ")
        || low.starts_with("pe ")
        || low.starts_with("pe-")
        || low.contains("pe pole");
    let ln_name = RE_LN_WORD.is_match(&low)
        && !RE_LINKNET.is_match(&low)
        && !toks.iter().any(|t| RE_LINKNET.is_match(t));
    let mut has_new = toks.iter().any(|t| t.contains("new") || t.contains("baru"))
        || low.contains("new")
        || low.contains("baru");
    if RE_NP_NEW.is_match(&low) {
        has_new = true;
    }
    let ext_path = toks
        .iter()
        .any(|t| t.contains("ext ") || t.starts_with("ext-") || t.contains("existing"));
    let ext_name = low.contains("ext")
        || low.contains("existing")
        || low.contains("sewa")
        || low.contains("sharing")
        || low.contains("ex-");

    if has_new && !ext_path {
        let mut height = "7-4";
        if let Some(cap) = RE_POLE_HM.captures(&low)
            && let Ok(h) = cap[1].parse::<u32>()
        {
            height = if h >= 12 {
                "12-12"
            } else if h == 9 {
                "9-4"
            } else {
                "7-4"
            };
        } else if RE_9_4.is_match(&low) {
            height = "9-4";
        } else if RE_12_12.is_match(&low) {
            height = "12-12";
        } else if let Some(cap) = RE_T_HEIGHT.captures(&low)
            && cap[1].parse::<u32>().ok() == Some(9)
        {
            height = "9-4";
        }
        return format!("NEW POLE {height}");
    }

    let is_ext = ext_path || ext_name || pe_marker;
    if ln_name && !ext_path {
        return "LN_REVIEW".to_string();
    }
    let mut owner = {
        if low.contains("telkom") {
            "TELKOM"
        } else if RE_PLN_WORD.is_match(&low) {
            "PLN"
        } else if low.contains("mti") || low.contains("moratel") {
            "MTI"
        } else if low.contains("linknet") || RE_LN_WORD.is_match(&low) {
            "PARTNER"
        } else {
            let mut found = "";
            for w in &toks {
                if w.contains("telkom") {
                    found = "TELKOM";
                    break;
                } else if RE_PLN_WORD.is_match(w) {
                    found = "PLN";
                    break;
                } else if w.contains("mti") || w.contains("moratel") {
                    found = "MTI";
                    break;
                } else if w.contains("linknet") || RE_LN_WORD.is_match(w) {
                    found = "PARTNER";
                    break;
                }
            }
            found
        }
    };
    if ln_name && ext_path {
        owner = "MTI";
    }
    if !is_ext && owner.is_empty() {
        return "NEW POLE 7-4".to_string();
    }
    if !owner.is_empty() {
        let height = if RE_EXT_9M.is_match(&low) { "9-4" } else { "7-4" };
        return format!("EXISTING POLE {owner} {height}");
    }
    "NEW POLE 7-4".to_string()
}

fn sort_level_folders(level_folder: &mut XmlNode, kind: &str) {
    let (lead, tail): (&[&str], &[&str]) = match kind {
        "CLUSTER" => (CLUSTER_ORDER_LEAD, &[]),
        "LINE" => (LINE_ORDER_LEAD, LINE_ORDER_TAIL),
        "FEEDER" => (FEEDER_ORDER_LEAD, FEEDER_ORDER_TAIL),
        _ => (&[], &[]),
    };

    let mut non_folders = Vec::new();
    let mut fols = Vec::new();
    for c in level_folder.children.drain(..) {
        if c.local == "Folder" {
            fols.push(c);
        } else {
            non_folders.push(c);
        }
    }

    fols.sort_by(|a, b| {
        fn sort_key(f: &XmlNode, kind: &str, lead: &[&str], tail: &[&str]) -> (u8, usize, String, String) {
            let nm = f.folder_name();
            if let Some(pos) = lead.iter().position(|x| *x == nm) {
                return (0, pos, String::new(), String::new());
            }
            if let Some(pos) = tail.iter().position(|x| *x == nm) {
                return (2, pos, String::new(), String::new());
            }
            if kind == "CLUSTER" && nm.starts_with("LINE ") {
                let dcode = f.attr("data-dcode").unwrap_or("").to_string();
                return (1, 1, dcode, nm.to_ascii_lowercase());
            }
            (1, 0, nm.to_ascii_lowercase(), String::new())
        }
        sort_key(a, kind, lead, tail).cmp(&sort_key(b, kind, lead, tail))
    });

    level_folder.children = non_folders;
    level_folder.children.extend(fols);
}

#[derive(Clone)]
struct ProvenanceStyle {
    icon: String,
    color: String,
    scale: String,
    width: String,
}

fn build_style_resolver<'a>(doc: &'a XmlNode) -> (FxHashMap<String, String>, FxHashMap<String, &'a XmlNode>) {
    let mut maps = FxHashMap::default();
    let mut styles = FxHashMap::default();
    for ch in &doc.children {
        if ch.local == "StyleMap" {
            let id = ch.attr("id").unwrap_or("").to_string();
            for p in &ch.children {
                if p.local == "Pair" && p.child_text("key").unwrap_or("") == "normal" {
                    let su = p.child_text("styleUrl").unwrap_or("").trim_start_matches('#').to_string();
                    maps.insert(id.clone(), su);
                }
            }
        } else if ch.local == "Style" {
            styles.insert(ch.attr("id").unwrap_or("").to_string(), ch);
        }
    }
    (maps, styles)
}

fn resolve_provenance_style(
    maps: &FxHashMap<String, String>,
    styles: &FxHashMap<String, &XmlNode>,
    style_url: &str,
) -> ProvenanceStyle {
    let mut tgt = style_url.trim_start_matches('#').to_string();
    let mut guard = FxHashSet::default();
    while let Some(next) = maps.get(&tgt) {
        if !guard.insert(tgt.clone()) {
            break;
        }
        tgt = next.clone();
    }
    let mut out = ProvenanceStyle {
        icon: String::new(),
        color: String::new(),
        scale: String::new(),
        width: String::new(),
    };
    if let Some(st) = styles.get(&tgt) {
        for sub in &st.children {
            if sub.local == "IconStyle" {
                if let Some(c) = sub.child_text("color")
                    && !c.is_empty()
                {
                    out.color = c.to_string();
                }
                if let Some(sc) = sub.child_text("scale")
                    && !sc.is_empty()
                {
                    out.scale = sc.to_string();
                }
                if let Some(ico) = sub.child("Icon") {
                    out.icon = ico.child_text("href").unwrap_or("").to_string();
                }
            } else if sub.local == "LineStyle" {
                if out.color.is_empty()
                    && let Some(c) = sub.child_text("color")
                    && !c.is_empty()
                {
                    out.color = c.to_string();
                }
                if let Some(w) = sub.child_text("width")
                    && !w.is_empty()
                {
                    out.width = w.to_string();
                }
            }
        }
    }
    out
}

fn add_provenance(
    pm: &mut XmlNode,
    path: &[String],
    maps: &FxHashMap<String, String>,
    styles: &FxHashMap<String, &XmlNode>,
) {
    let path_joined: String = path
        .iter()
        .map(|s| s.as_str())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" / ");
    let path_str = if path_joined.is_empty() {
        "(folder asal tidak diketahui)".to_string()
    } else {
        path_joined
    };
    let src = pm.child_text("name").unwrap_or("").trim_end().to_string();
    let style_url = pm.child_text("styleUrl").unwrap_or("").to_string();
    let resolved = resolve_provenance_style(maps, styles, &style_url);

    let ed_idx = if let Some(pos) = pm.children.iter().position(|c| c.local == "ExtendedData") {
        pos
    } else {
        pm.children.push(XmlNode::new("ExtendedData"));
        pm.children.len() - 1
    };
    let ed = &mut pm.children[ed_idx];

    let pairs = [
        ("OriginalItemName", src),
        ("OriginalFolderPath", path_str),
        ("OriginalStyleUrl", style_url),
        ("OriginalIconHref", resolved.icon),
        ("OriginalColorKml", resolved.color),
        ("OriginalScale", resolved.scale),
        ("OriginalLineWidth", resolved.width),
    ];
    for (dname, dval) in pairs {
        let mut data = XmlNode::new("Data");
        data.set_attr("name", dname);
        let val_node = if dval.is_empty() {
            XmlNode::new("value")
        } else {
            XmlNode::with_text("value", dval)
        };
        data.children.push(val_node);
        ed.children.push(data);
    }
}

/// Tentukan asset class untuk item yang gagal diklasifikasikan tahap normal.
/// Urutan matter: kabel/JB/FAT/FDT lebih spesifik daripada fallback.
fn rescue_asset_folder(nm: &str, pm: &XmlNode, path: &[String]) -> &'static str {
    let low = nm.to_ascii_lowercase();
    if get_line(pm).is_some()
        || low.contains("cable")
        || low.contains("kabel")
        || low.contains("feeder")
    {
        "CABLE"
    } else if RE_WORD_JB.is_match(&low) || low.starts_with("jb ") || low.contains("jb-") {
        "JOINT CLOSURE"
    } else if RE_FAT_CODE.is_match(nm) || (low.contains("-v") && low.contains("-a")) {
        "FAT"
    } else if RE_CODE_RE.is_match(nm) || RE_DCODE.is_match(nm) {
        "FDT"
    } else if low.contains("slack") {
        "SLACK HANGER"
    } else if low.contains("pole") || low.contains("tiang") {
        "POLE"
    } else if path
        .iter()
        .any(|p| p.to_ascii_lowercase().contains("housecount"))
    {
        "HP COVER"
    } else {
        "UNCLASSIFIED_ASSET"
    }
}

/// Buang shell `REVIEW` kosong yang tertinggal dari S2 walaupun semua
/// placemark-nya sudah dipindahkan ke asset class.
fn prune_empty_review_folders(el: &mut XmlNode) {
    fn has_pm(n: &XmlNode) -> bool {
        n.children.iter().any(|c| {
            c.local == "Placemark" || (c.local == "Folder" && has_pm(c))
        })
    }
    let mut i = 0usize;
    while i < el.children.len() {
        prune_empty_review_folders(&mut el.children[i]);
        let is_review = el.children[i].local == "Folder"
            && el.children[i].folder_name().to_ascii_uppercase().contains("REVIEW");
        if is_review && !has_pm(&el.children[i]) {
            el.children.remove(i);
        } else {
            i += 1;
        }
    }
}

fn ensure_review(
    level_folder: &mut XmlNode,
    review_items: Vec<FlatItem>,
    maps: &FxHashMap<String, String>,
    styles: &FxHashMap<String, &XmlNode>,
) {
    // Setiap item harus punya asset class. REVIEW bukan tempat pembuangan:
    // provenance tetap disimpan supaya asal folder bisa dilacak.
    for mut item in review_items {
        let folder = rescue_asset_folder(&item.pm.folder_name().to_string(), &item.pm, &item.path);
        add_provenance(&mut item.pm, &item.path, maps, styles);
        let idx = get_or_create_folder_idx(level_folder, folder);
        level_folder.children[idx].children.push(item.pm);
    }
}

fn fill_level(
    level_folder: &mut XmlNode,
    lv: &str,
    flat: Vec<FlatItem>,
    project_name: &str,
    dset: &BTreeSet<u32>,
    review_pool: &mut Vec<FlatItem>,
    survey: bool,
    boundary_k: &FxHashMap<String, usize>,
) {
    let own = project_dcode(project_name);

    let mut cable_sec_map: FxHashMap<LineKey, Vec<Vec<(f64, f64)>>> = FxHashMap::default();
    for item in &flat {
        let nm = item.pm.folder_name();
        let sec = cable_section(nm).or_else(|| path_sec(&item.path));
        let Some(sec) = sec else { continue };
        if let Some(pts) = get_line(&item.pm) {
            let dcode = path_dcode(&item.path, own);
            cable_sec_map
                .entry(LineKey { dcode, sec })
                .or_default()
                .push(pts);
        }
    }

    if lv == L_CLUSTER {
        let mut line_keys: Vec<LineKey> = cable_sec_map.keys().cloned().collect();
        // LINE folder juga harus ada untuk seksi yang hanya dipakai asset
        // (mis. housecount S01 / pole S03) walaupun tidak punya kabel. Tanpa ini
        // semua asset di seksi itu jatuh ke REVIEW.
        let mut seen_secs: Vec<String> = line_keys.iter().map(|k| k.sec.clone()).collect();
        for it in &flat {
            for sec in [path_sec(&it.path), line_letter_sec(&it.path)]
                .into_iter()
                .flatten()
            {
                if !seen_secs.contains(&sec) {
                    seen_secs.push(sec.clone());
                    line_keys.push(LineKey { dcode: own, sec });
                }
            }
        }
        line_keys.sort_by_key(|lk| {
            (
                fdt_rank(dset, lk.dcode).unwrap_or(0),
                lk.dcode.unwrap_or(0),
                lk.sec.parse::<u32>().unwrap_or(0),
            )
        });

        let cable_entries: Vec<(LineKey, Vec<Vec<(f64, f64)>>)> = line_keys
            .iter()
            .filter_map(|k| cable_sec_map.get(k).map(|v| (k.clone(), v.clone())))
            .collect();
        let mut li = LineIndex::new(cable_entries);

        let mut line_folder_indices: FxHashMap<LineKey, usize> = FxHashMap::default();
        for k in &line_keys {
            let n = fdt_rank(dset, k.dcode);
            let lname = line_name(section_letter(&k.sec), n);
            let lf_idx = get_or_create_folder_idx(level_folder, &lname);
            level_folder.children[lf_idx].set_attr(
                "data-dcode",
                k.dcode.map_or_else(|| "None".into(), |d| d.to_string()),
            );
            get_or_create_folder_idx(&mut level_folder.children[lf_idx], "DISTRIBUTION CABLE");
            line_folder_indices.insert(k.clone(), lf_idx);
        }

        let survey_boundary_key: Option<(Vec<String>, usize)> = if survey {
            let mut best_id: Option<(Vec<String>, usize)> = None;
            let mut pmax = -1.0_f64;
            for item in &flat {
                let (cat, _, _) = classify_placemark(&item.pm, project_name, &item.path);
                if cat != Cat::BoundaryFat {
                    continue;
                }
                let pr = polygon_perimeter(&item.pm);
                if pr > pmax {
                    pmax = pr;
                    best_id = Some((item.path.clone(), item.s2_order));
                }
            }
            best_id
        } else {
            None
        };

        let mut boundary_fat_by_sec: FxHashMap<String, Vec<FlatItem>> = FxHashMap::default();

        let resolve_line_idx = |dcode: Option<u32>, sec: Option<&str>, path: &[String]| -> Option<usize> {
            let sec = sec
                .map(str::to_string)
                .or_else(|| path_sec(path))
                .or_else(|| line_letter_sec(path));
            if let Some(s) = sec {
                let key = LineKey {
                    dcode,
                    sec: s.clone(),
                };
                if let Some(idx) = line_folder_indices.get(&key).copied() {
                    return Some(idx);
                }
                // dcode FDT tetangga sering tidak ada di cable_sec_map project
                // ini — cocokkan berdasarkan seksi saja.
                if let Some(idx) = line_folder_indices
                    .iter()
                    .find(|(k, _)| k.sec == s)
                    .map(|(_, idx)| *idx)
                {
                    return Some(idx);
                }
            }
            if line_folder_indices.len() == 1 {
                line_folder_indices.values().next().copied()
            } else {
                // Upaya terakhir: jangan pernah buang asset ke REVIEW hanya
                // karena seksinya tidak dikenal. LINE pertama dipakai sebagai
                // default deterministik (line_keys sudah diurutkan).
                line_keys
                    .iter()
                    .find_map(|k| line_folder_indices.get(k).copied())
            }
        };

        for item in flat {
            let (cat, csec, extra) = classify_placemark(&item.pm, project_name, &item.path);
            let nm = item.pm.folder_name().to_string();

            match cat {
                Cat::Boundary => {
                    let bf_idx = get_or_create_folder_idx(level_folder, "BOUNDARY CLUSTER");
                    let mut cp = item.pm;
                    remove_styleurl(&mut cp);
                    level_folder.children[bf_idx].children.push(cp);
                }
                Cat::Fdt => {
                    if survey {
                        review_pool.push(item);
                    } else if !line_folder_indices.is_empty() {
                        let ff_idx = get_or_create_folder_idx(level_folder, "FDT");
                        level_folder.children[ff_idx].children.push(item.pm);
                    } else {
                        review_pool.push(item);
                    }
                }
                Cat::FdtExisting => {
                    review_pool.push(item);
                }
                Cat::Cable => {
                    if survey {
                        review_pool.push(item);
                        continue;
                    }
                    let mut sec = path_sec(&item.path).or(csec).or_else(|| cable_section(&nm));
                    let dcode = path_dcode(&item.path, own);
                    if sec.is_none()
                        && let Some(pts) = get_line(&item.pm)
                        && !pts.is_empty()
                    {
                        let mid = pts[pts.len() / 2];
                        sec = li.assign(mid.0, mid.1).map(|k| k.sec);
                    }
                    if let Some(lf_idx) = resolve_line_idx(dcode, sec.as_deref(), &item.path) {
                        let cf_idx = get_or_create_folder_idx(
                            &mut level_folder.children[lf_idx],
                            "DISTRIBUTION CABLE",
                        );
                        level_folder.children[lf_idx].children[cf_idx]
                            .children
                            .push(item.pm);
                    } else {
                        review_pool.push(item);
                    }
                }
                Cat::Fat => {
                    if survey {
                        review_pool.push(item);
                        continue;
                    }
                    let sec = RE_SXX
                        .captures(&nm)
                        .map(|c| c[1].to_string())
                        .or_else(|| path_sec(&item.path));
                    let dcode = path_dcode(&item.path, own);
                    if let Some(lf_idx) = resolve_line_idx(dcode, sec.as_deref(), &item.path) {
                        let ff_idx =
                            get_or_create_folder_idx(&mut level_folder.children[lf_idx], "FAT");
                        let mut cp = item.pm;
                        remove_styleurl(&mut cp);
                        level_folder.children[lf_idx].children[ff_idx]
                            .children
                            .push(cp);
                    } else {
                        review_pool.push(item);
                    }
                }
                Cat::BoundaryFat => {
                    if survey
                        && survey_boundary_key
                            .as_ref()
                            .is_some_and(|(p, o)| *p == item.path && *o == item.s2_order)
                    {
                        let bf_idx = get_or_create_folder_idx(level_folder, "BOUNDARY CLUSTER");
                        let mut cp = item.pm;
                        remove_styleurl(&mut cp);
                        level_folder.children[bf_idx].children.push(cp);
                        continue;
                    }
                    let sec = RE_SXX
                        .captures(&nm)
                        .map(|c| c[1].to_string())
                        .or_else(|| path_sec(&item.path));
                    if let Some(ref s) = sec {
                        boundary_fat_by_sec
                            .entry(s.clone())
                            .or_default()
                            .push(item.clone());
                    }
                    let dcode = path_dcode(&item.path, own);
                    if let Some(lf_idx) = resolve_line_idx(dcode, sec.as_deref(), &item.path) {
                        let bf_idx = get_or_create_folder_idx(
                            &mut level_folder.children[lf_idx],
                            "BOUNDARY FAT",
                        );
                        let mut cp = item.pm;
                        remove_styleurl(&mut cp);
                        level_folder.children[lf_idx].children[bf_idx]
                            .children
                            .push(cp);
                    } else {
                        review_pool.push(item);
                    }
                }
                Cat::Hp => {
                    let sec = RE_SXX
                        .captures(&nm)
                        .map(|c| c[1].to_string())
                        .or_else(|| path_sec(&item.path));
                    let dcode = path_dcode(&item.path, own);
                    if let Some(lf_idx) = resolve_line_idx(dcode, sec.as_deref(), &item.path) {
                        let hp_idx = get_or_create_folder_idx(
                            &mut level_folder.children[lf_idx],
                            "HP COVER",
                        );
                        let letter = section_letter(sec.as_deref().unwrap_or(""));
                        let mut num: Option<String> = None;
                        for t in item.path.iter().rev() {
                            let s = RE_PAREN_TRAIL.replace(t.trim(), "");
                            if RE_CODE_RE.is_match(&s) || RE_D_TOKEN.is_match(&s) {
                                continue;
                            }
                            if let Some(cap) = RE_HP_SA.captures(&s) {
                                num = Some(cap[2].to_string());
                                break;
                            }
                            if RE_HP_S_PREFIX.is_match(&s) {
                                num = Some("01".to_string());
                                break;
                            }
                            if let Some(cap) = RE_HP_COLON.captures(&s) {
                                num = Some(cap[2].to_string());
                                break;
                            }
                            if let Some(cap) = RE_HP_PLAIN.captures(&s)
                                && !RE_ONLY_D.is_match(&s)
                            {
                                num = Some(cap[2].to_string());
                                break;
                            }
                        }
                        if num.is_none()
                            && let Some(cap) = RE_HP_A.captures(&nm)
                        {
                            num = Some(cap[2].to_string());
                        }
                        let mut cp = item.pm;
                        remove_styleurl(&mut cp);
                        if let Some(n_str) = num {
                            let sub_name = format!("{letter}{n_str}");
                            let sub_idx = get_or_create_folder_idx(
                                &mut level_folder.children[lf_idx].children[hp_idx],
                                &sub_name,
                            );
                            level_folder.children[lf_idx].children[hp_idx].children[sub_idx]
                                .children
                                .push(cp);
                        } else {
                            level_folder.children[lf_idx].children[hp_idx]
                                .children
                                .push(cp);
                        }
                    } else {
                        review_pool.push(item);
                    }
                }
                Cat::Jb => {
                    if survey {
                        review_pool.push(item);
                        continue;
                    }
                    let sec = RE_SXX
                        .captures(&nm)
                        .map(|c| c[1].to_string())
                        .or_else(|| path_sec(&item.path));
                    let dcode = path_dcode(&item.path, own);
                    if let Some(lf_idx) = resolve_line_idx(dcode, sec.as_deref(), &item.path) {
                        let jf_idx = get_or_create_folder_idx(
                            &mut level_folder.children[lf_idx],
                            "JOINT CLOSURE",
                        );
                        level_folder.children[lf_idx].children[jf_idx]
                            .children
                            .push(item.pm);
                    } else {
                        review_pool.push(item);
                    }
                }
                Cat::Pole => {
                    if survey && !survey_pole_folds(&nm) {
                        review_pool.push(item);
                        continue;
                    }
                    let key = get_point(&item.pm).and_then(|(x, y)| li.assign(x, y));
                    let sec = path_sec(&item.path)
                        .or_else(|| RE_SXX.captures(&nm).map(|c| c[1].to_string()))
                        .or_else(|| key.map(|k| k.sec));
                    let dcode = path_dcode(&item.path, own);
                    let category = pole_category_nm(&item.pm, &item.path);
                    if category == "LN_REVIEW" {
                        review_pool.push(item);
                        continue;
                    }
                    if let Some(lf_idx) = resolve_line_idx(dcode, sec.as_deref(), &item.path) {
                        let pf_idx = get_or_create_folder_idx(
                            &mut level_folder.children[lf_idx],
                            &category,
                        );
                        level_folder.children[lf_idx].children[pf_idx]
                            .children
                            .push(item.pm);
                    } else {
                        review_pool.push(item);
                    }
                }
                Cat::Hh => {
                    let key = get_point(&item.pm).and_then(|(x, y)| li.assign(x, y));
                    let sec = path_sec(&item.path)
                        .or_else(|| key.map(|k| k.sec))
                        .or_else(|| RE_SXX.captures(&nm).map(|c| c[1].to_string()));
                    let dcode = path_dcode(&item.path, own);
                    let category = if extra.hh_ext {
                        "EXISTING HH 80X80X130"
                    } else {
                        "NEW HH 80X80X130"
                    };
                    if let Some(lf_idx) = resolve_line_idx(dcode, sec.as_deref(), &item.path) {
                        let hf_idx = get_or_create_folder_idx(
                            &mut level_folder.children[lf_idx],
                            category,
                        );
                        level_folder.children[lf_idx].children[hf_idx]
                            .children
                            .push(item.pm);
                    } else {
                        review_pool.push(item);
                    }
                }
                Cat::Slack => {
                    let key = get_point(&item.pm).and_then(|(x, y)| li.assign(x, y));
                    let sec = path_sec(&item.path)
                        .or_else(|| RE_SXX.captures(&nm).map(|c| c[1].to_string()))
                        .or_else(|| key.map(|k| k.sec));
                    let dcode = path_dcode(&item.path, own);
                    if let Some(lf_idx) = resolve_line_idx(dcode, sec.as_deref(), &item.path) {
                        let sf_idx = get_or_create_folder_idx(
                            &mut level_folder.children[lf_idx],
                            "SLACK HANGER",
                        );
                        level_folder.children[lf_idx].children[sf_idx]
                            .children
                            .push(item.pm);
                    } else {
                        review_pool.push(item);
                    }
                }
                Cat::Olt => {
                    if !line_folder_indices.is_empty() {
                        let ff_idx = get_or_create_folder_idx(level_folder, "FDT");
                        level_folder.children[ff_idx].children.push(item.pm);
                    } else {
                        review_pool.push(item);
                    }
                }
                Cat::Unknown => {
                    review_pool.push(item);
                }
            }
        }

        sort_level_folders(level_folder, "CLUSTER");
        for f in &mut level_folder.children {
            if f.local == "Folder" && f.folder_name().starts_with("LINE ") {
                sort_level_folders(f, "LINE");
            }
        }

        if !boundary_fat_by_sec.is_empty() && !boundary_k.is_empty() {
            let bc_idx = get_or_create_folder_idx(level_folder, "BOUNDARY CLUSTER");
            for (bsec, mut bitems) in boundary_fat_by_sec {
                let kpromote = boundary_k.get(&bsec).copied().unwrap_or(0);
                if kpromote == 0 {
                    continue;
                }
                bitems.sort_by(|a, b| {
                    let cmp_area = bbox_area(&b.pm)
                        .partial_cmp(&bbox_area(&a.pm))
                        .unwrap_or(std::cmp::Ordering::Equal);
                    if cmp_area != std::cmp::Ordering::Equal {
                        return cmp_area;
                    }
                    polygon_perimeter(&b.pm)
                        .partial_cmp(&polygon_perimeter(&a.pm))
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
                for item in bitems.into_iter().take(kpromote) {
                    let dcode = path_dcode(&item.path, own);
                    let lf_name = line_name(section_letter(&bsec), fdt_rank(dset, dcode));
                    if let Some(lf_idx) = level_folder
                        .children
                        .iter()
                        .position(|c| c.local == "Folder" && c.folder_name() == lf_name)
                        && let Some(bf_pos) = level_folder.children[lf_idx]
                            .children
                            .iter()
                            .position(|c| c.local == "Folder" && c.folder_name() == "BOUNDARY FAT")
                    {
                        let pm_coord = polygon_outer_coords(&item.pm).map(|s| s.to_string());
                        if let Some(ref target_coord) = pm_coord {
                            let bf_fat = &mut level_folder.children[lf_idx].children[bf_pos];
                            if let Some(rem_pos) = bf_fat.children.iter().position(|c| {
                                c.local == "Placemark"
                                    && c.folder_name() == "Untitled Polygon"
                                    && polygon_outer_coords(c) == Some(target_coord.as_str())
                            }) {
                                bf_fat.children.remove(rem_pos);
                            }
                        }
                    }
                    let mut cp = item.pm;
                    remove_styleurl(&mut cp);
                    level_folder.children[bc_idx].children.push(cp);
                }
            }
        }
        return;
    }

    // FEEDER / SUBFEEDER
    let mut feeder_review_heads: FxHashSet<String> = FxHashSet::default();
    if lv == L_FEEDER {
        let mut groups: FxHashMap<String, Vec<&FlatItem>> = FxHashMap::default();
        for item in &flat {
            if let Some(first) = item.path.first() {
                let low0 = first.trim().to_ascii_lowercase();
                if low0 == "pole feeder" {
                    groups.entry(low0).or_default().push(item);
                }
            }
        }
        for (head, gitems) in groups {
            let rev = gitems.iter().any(|it| {
                let nm = it.pm.folder_name();
                foreign_region(nm, project_name)
                    || it.path[1..]
                        .iter()
                        .any(|t| t.to_ascii_lowercase().contains("ext"))
                    || (!is_own_coded_str(nm, project_name) && RE_CODE_RE.is_match(nm))
            });
            if rev {
                feeder_review_heads.insert(head);
            }
        }
    }

    let mut fcat: FxHashMap<String, usize> = FxHashMap::default();
    for (fi, item) in flat.into_iter().enumerate() {
        let (cat, _csec, extra) = classify_placemark(&item.pm, project_name, &item.path);
        let nm = item.pm.folder_name().to_string();
        let low = nm.to_ascii_lowercase();
        let ptoks: Vec<String> = item
            .path
            .iter()
            .map(|p| p.trim().to_ascii_lowercase())
            .collect();
        let head = ptoks.first().map(String::as_str).unwrap_or("");
        if feeder_review_heads.contains(head) {
            review_pool.push(item);
            continue;
        }
        let target: Option<String> = if ptoks.iter().any(|t| t.contains("jb")) {
            let idx = get_or_create_folder_idx(level_folder, "JOINT CLOSURE");
            level_folder.children[idx].children.push(item.pm);
            Some("JOINT CLOSURE".into())
        } else if cat == Cat::Olt {
            let idx = get_or_create_folder_idx(level_folder, "OLT");
            level_folder.children[idx].children.push(item.pm);
            Some("OLT".into())
        } else if low.contains("slack") || low.contains("coil") || low.contains("coilan") {
            let idx = get_or_create_folder_idx(level_folder, "SLACK HANGER");
            level_folder.children[idx].children.push(item.pm);
            Some("SLACK HANGER".into())
        } else if RE_WORD_JB.is_match(&low) {
            let idx = get_or_create_folder_idx(level_folder, "JOINT CLOSURE");
            level_folder.children[idx].children.push(item.pm);
            Some("JOINT CLOSURE".into())
        } else if cat == Cat::Cable || get_line(&item.pm).is_some() {
            let idx = get_or_create_folder_idx(level_folder, "CABLE");
            level_folder.children[idx].children.push(item.pm);
            Some("CABLE".into())
        } else if cat == Cat::Jb {
            let idx = get_or_create_folder_idx(level_folder, "JOINT CLOSURE");
            level_folder.children[idx].children.push(item.pm);
            Some("JOINT CLOSURE".into())
        } else if cat == Cat::Slack {
            let idx = get_or_create_folder_idx(level_folder, "SLACK HANGER");
            level_folder.children[idx].children.push(item.pm);
            Some("SLACK HANGER".into())
        } else if cat == Cat::Hh {
            let t = if extra.hh_ext {
                "EXISTING HH 80X80X130"
            } else {
                "NEW HH 80X80X130"
            };
            let idx = get_or_create_folder_idx(level_folder, t);
            level_folder.children[idx].children.push(item.pm);
            Some(t.into())
        } else if cat == Cat::Pole {
            let f_coded = foreign_region(&nm, project_name);
            if f_coded
                || (head == "pole feeder" && ptoks[1..].iter().any(|t| t.contains("ext")))
            {
                review_pool.push(item);
                continue;
            }
            let category = pole_category_nm(&item.pm, &item.path);
            if category == "LN_REVIEW" {
                review_pool.push(item);
                continue;
            }
            let idx = get_or_create_folder_idx(level_folder, &category);
            level_folder.children[idx].children.push(item.pm);
            Some(category)
        } else if RE_CODE_RE.is_match(&nm) || RE_DCODE.is_match(&nm) {
            let idx = get_or_create_folder_idx(level_folder, "FDT");
            level_folder.children[idx].children.push(item.pm);
            Some("FDT".into())
        } else if low.starts_with("penanda") {
            let idx = get_or_create_folder_idx(level_folder, "POLE");
            level_folder.children[idx].children.push(item.pm);
            Some("POLE".into())
        } else {
            review_pool.push(item);
            None
        };
        if let Some(t) = target {
            fcat.entry(t).or_insert(fi);
        }
    }

    fn pole_rank(nm: &str) -> Option<usize> {
        if let Some(rest) = nm.strip_prefix("EXISTING POLE ") {
            let owner = rest.split_whitespace().next().unwrap_or("");
            let r = match owner {
                "MTI" => 0,
                "PARTNER" => 1,
                "TELKOM" => 2,
                "PLN" => 3,
                _ => 4,
            };
            Some(r)
        } else if let Some(rest) = nm.strip_prefix("NEW POLE ") {
            let h = rest.split('-').next().unwrap_or("").trim();
            Some(if h == "12" {
                7
            } else if h == "9" {
                6
            } else {
                5
            })
        } else {
            None
        }
    }

    let first_pole_idx = fcat
        .iter()
        .filter(|(c, _)| pole_rank(c).is_some())
        .map(|(_, &idx)| idx)
        .min()
        .unwrap_or(1 << 30);

    sort_level_folders(level_folder, "FEEDER");
    let mut non_fol = Vec::new();
    let mut fols = Vec::new();
    for c in level_folder.children.drain(..) {
        if c.local == "Folder" {
            fols.push(c);
        } else {
            non_fol.push(c);
        }
    }
    fols.sort_by_key(|f| {
        let nm = f.folder_name();
        if nm == "OLT" {
            (0usize, 0usize, 0usize)
        } else if nm == "CABLE" {
            (1, 0, 0)
        } else if nm == "SLACK HANGER" {
            (4, 0, 0)
        } else if nm == "NEW HH 80X80X130" || nm == "EXISTING HH 80X80X130" {
            (3, 0, 0)
        } else if let Some(pr) = pole_rank(nm) {
            (2, first_pole_idx, pr)
        } else {
            (2, fcat.get(nm).copied().unwrap_or(1 << 20), 0)
        }
    });
    level_folder.children = non_fol;
    level_folder.children.extend(fols);
}

pub fn build_s3(
    s2_root: &XmlNode,
    project_name: &str,
    merged_proj: Option<&XmlNode>,
    dset_in: Option<&BTreeSet<u32>>,
) -> XmlNode {
    build_s3_with_styles(s2_root, project_name, merged_proj, dset_in, None)
}

pub fn build_s3_with_styles<'a>(
    s2_root: &'a XmlNode,
    project_name: &str,
    merged_proj: Option<&XmlNode>,
    dset_in: Option<&BTreeSet<u32>>,
    style_doc: Option<&'a XmlNode>,
) -> XmlNode {
    let s2_doc = s2_root.document().unwrap_or(s2_root);
    let all_top: Vec<&XmlNode> = s2_doc
        .children
        .iter()
        .filter(|c| c.local == "Folder")
        .collect();
    let is_shell = all_top.len() == 1
        && !matches!(
            all_top[0].folder_name(),
            L_CLUSTER | L_FEEDER | L_SUBFEEDER | L_REVIEW
        );

    let (shell_opt, shell_name, s2_level_folders): (Option<&XmlNode>, Option<String>, Vec<&XmlNode>) =
        if is_shell {
            let sh = all_top[0];
            let sname = sh.folder_name().to_string();
            let lvls = sh.children.iter().filter(|c| c.local == "Folder").collect();
            (Some(sh), Some(sname), lvls)
        } else {
            (None, None, all_top)
        };

    let mut level_content: FxHashMap<String, Vec<&XmlNode>> = FxHashMap::default();
    for lf in &s2_level_folders {
        level_content
            .entry(lf.folder_name().to_string())
            .or_default()
            .push(*lf);
    }

    fn has_pm(folder: &XmlNode) -> bool {
        folder.children.iter().any(|c| {
            c.local == "Placemark" || (c.local == "Folder" && has_pm(c))
        })
    }

    let mut dset: BTreeSet<u32> = if let Some(ds) = dset_in {
        ds.clone()
    } else if let Some(mp) = merged_proj {
        doc_dset(mp)
    } else {
        doc_dset(s2_doc)
    };
    if let Some(own) = project_dcode(project_name) {
        dset.insert(own);
    }

    let survey = survey_cable_mismatch(s2_doc, project_name);

    let mut out_root = XmlNode::new("kml");
    let mut d = XmlNode::new("Document");
    d.children.push(XmlNode::with_text("name", project_name));
    for styl in &s2_doc.children {
        if styl.local == "Style" || styl.local == "StyleMap" {
            d.children.push(styl.clone());
        }
    }
    d.children.push(XmlNode::with_text("open", "1"));

    let mut wrapper = if let Some(sh) = shell_opt {
        let mut w = sh.clone();
        w.children.retain(|c| c.local != "Folder");
        w
    } else {
        let nonempty: Vec<&str> = level_content
            .iter()
            .filter(|(_, v)| v.iter().any(|f| has_pm(f)))
            .map(|(k, _)| k.as_str())
            .collect();
        let wname = if nonempty.len() == 1 && nonempty[0] != L_REVIEW {
            nonempty[0]
        } else if s2_level_folders.len() == 1 && s2_level_folders[0].folder_name() != L_REVIEW {
            s2_level_folders[0].folder_name()
        } else {
            project_name
        };
        let mut w = XmlNode::new("Folder");
        w.children.push(XmlNode::with_text(
            "name",
            if wname.is_empty() { project_name } else { wname },
        ));
        w
    };

    let mut order_map = FxHashMap::default();
    let mut ord_cnt = 0usize;
    fn collect_order(el: &XmlNode, cnt: &mut usize, map: &mut FxHashMap<usize, usize>) {
        for c in &el.children {
            if c.local == "Placemark"
                && let Some(id) = c.pmidx
            {
                map.insert(id, *cnt);
                *cnt += 1;
            }
            collect_order(c, cnt, map);
        }
    }
    collect_order(s2_doc, &mut ord_cnt, &mut order_map);

    let mut review_pool: Vec<FlatItem> = Vec::new();
    let base: Vec<String> = shell_name.into_iter().collect();
    let boundary_k = branching_jb_k(merged_proj);

    for lv in [L_CLUSTER, L_SUBFEEDER, L_FEEDER, L_REVIEW] {
        let Some(items) = level_content.get(lv) else {
            continue;
        };
        if !items.iter().any(|f| has_pm(f)) {
            continue;
        }
        let flat = flatten_level(items, &base, &order_map);
        if lv == L_CLUSTER {
            let mut level_folder = XmlNode::new("Folder");
            level_folder.children.push(XmlNode::with_text("name", lv));
            let (fold_items, review_items) = partition_cluster(flat, project_name, survey);
            review_pool.extend(review_items);
            fill_level(
                &mut level_folder,
                lv,
                fold_items,
                project_name,
                &dset,
                &mut review_pool,
                survey,
                &boundary_k,
            );
            wrapper.children.push(level_folder);
        } else if lv == L_REVIEW {
            review_pool.extend(flat);
        } else {
            let mut level_folder = XmlNode::new("Folder");
            level_folder.children.push(XmlNode::with_text("name", lv));
            fill_level(
                &mut level_folder,
                lv,
                flat,
                project_name,
                &dset,
                &mut review_pool,
                false,
                &FxHashMap::default(),
            );
            wrapper.children.push(level_folder);
        }
    }

    if !review_pool.is_empty()
        && let Some(cluster_items) = level_content.get(L_CLUSTER)
    {
        let mut cable_sec: FxHashMap<LineKey, Vec<Vec<(f64, f64)>>> = FxHashMap::default();
        let own = project_dcode(project_name);
        for item in flatten_level(cluster_items, &base, &order_map) {
            let nm = item.pm.folder_name();
            let Some(sec) = cable_section(nm).or_else(|| path_sec(&item.path)) else {
                continue;
            };
            if let Some(pts) = get_line(&item.pm) {
                let dcode = path_dcode(&item.path, own);
                cable_sec.entry(LineKey { dcode, sec }).or_default().push(pts);
            }
        }
        if !cable_sec.is_empty() {
            let mut li = LineIndex::new(cable_sec.into_iter().collect());
            let cluster_pos = wrapper
                .children
                .iter()
                .position(|c| c.local == "Folder" && c.folder_name() == L_CLUSTER);
            let mut remaining = Vec::with_capacity(review_pool.len());
            for item in review_pool {
                let su = item.pm.child_text("styleUrl").unwrap_or("");
                if get_point(&item.pm).is_some() && su.contains("forbidden") {
                    let (cat, _, _) = classify_placemark(&item.pm, project_name, &item.path);
                    if survey && cat == Cat::Jb {
                        remaining.push(item);
                        continue;
                    }
                    if let (Some(pt), Some(cpos)) = (get_point(&item.pm), cluster_pos)
                        && let Some(assigned) = li.assign(pt.0, pt.1)
                    {
                        let lname = line_name(
                            section_letter(&assigned.sec),
                            fdt_rank(&dset, own),
                        );
                        let cf = &mut wrapper.children[cpos];
                        let lf_idx = get_or_create_folder_idx(cf, &lname);
                        let jf_idx =
                            get_or_create_folder_idx(&mut cf.children[lf_idx], "JOINT CLOSURE");
                        cf.children[lf_idx].children[jf_idx].children.push(item.pm);
                        continue;
                    }
                }
                remaining.push(item);
            }
            review_pool = remaining;
        }
    }

    if !review_pool.is_empty() {
        let (mut maps, mut styles) = build_style_resolver(s2_doc);
        if let Some(sd) = style_doc {
            let (sd_maps, sd_styles) = build_style_resolver(sd);
            for (k, v) in sd_maps {
                maps.entry(k).or_insert(v);
            }
            for (k, v) in sd_styles {
                styles.entry(k).or_insert(v);
            }
        }
        let mut level_folder = XmlNode::new("Folder");
        // Item recovery tetap berada di hierarchy normal, bukan di folder
        // bernama REVIEW — kalau tidak, summary tetap menghitungnya sebagai
        // review walaupun sudah punya asset class.
        level_folder
            .children
            .push(XmlNode::with_text("name", "RECOVERED"));
        ensure_review(&mut level_folder, review_pool, &maps, &styles);
        wrapper.children.push(level_folder);
    }

    d.children.push(wrapper);
    let mut link = XmlNode::new("atom:link");
    link.attrs = vec![
        ("rel".into(), "app".into()),
        (
            "href".into(),
            "https://www.google.com/earth/about/versions/#earth-pro".into(),
        ),
        ("title".into(), "Google Earth Pro 7.3.7.1155".into()),
        ("xmlns:atom".into(), ATOM_NS.into()),
    ];
    d.children.push(link);
    prune_empty_folders(&mut d);
    prune_empty_review_folders(&mut d);
    out_root.children.push(d);
    crate::pipeline::tidy::tidy_tree(&mut out_root);
    out_root
}
