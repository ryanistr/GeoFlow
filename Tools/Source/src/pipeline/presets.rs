use std::sync::LazyLock;

use regex::Regex;
use rustc_hash::FxHashMap;

use crate::xml_dom::XmlNode;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresetKind {
    Line,
    Point,
}

#[derive(Debug, Clone, Copy)]
pub struct StylePreset {
    pub kind: PresetKind,
    pub color: &'static str,
    pub width: &'static str,
    pub scale: &'static str,
    pub href: &'static str,
}

impl StylePreset {
    const fn line(color: &'static str, width: &'static str) -> Self {
        Self {
            kind: PresetKind::Line,
            color,
            width,
            scale: "",
            href: "",
        }
    }

    const fn point(color: &'static str, scale: &'static str, href: &'static str) -> Self {
        Self {
            kind: PresetKind::Point,
            color,
            width: "",
            scale,
            href,
        }
    }
}

pub const CABLE_12: StylePreset = StylePreset::line("ffFFAA00", "3");
pub const CABLE_24: StylePreset = StylePreset::line("ff00FF00", "3");
pub const CABLE_36: StylePreset = StylePreset::line("ffFF00FF", "3");
pub const CABLE_48: StylePreset = StylePreset::line("ffFF00AA", "3");
pub const CABLE_72: StylePreset = StylePreset::line("ff000055", "3");
pub const CABLE_96: StylePreset = StylePreset::line("ff0000FF", "3");
pub const CABLE_144: StylePreset = StylePreset::line("ff00FFFF", "3");
pub const CABLE_288: StylePreset = StylePreset::line("ff00AAFF", "3");
pub const CABLE_EXT: StylePreset = StylePreset::line("ffFFFFFF", "3");

pub const HOMEPASS_COVER: StylePreset = StylePreset::point(
    "ff00FF00",
    "0.8",
    "http://maps.google.com/mapfiles/kml/shapes/homegardenbusiness.png",
);
pub const POLE_7M_4: StylePreset = StylePreset::point(
    "ff00FF00",
    "0.8",
    "http://maps.google.com/mapfiles/kml/shapes/placemark_circle.png",
);
pub const POLE_9M_4: StylePreset = StylePreset::point(
    "ff0000FF",
    "0.8",
    "http://maps.google.com/mapfiles/kml/shapes/placemark_circle.png",
);
pub const POLE_12M_12: StylePreset = StylePreset::point(
    "ff000055",
    "0.8",
    "http://maps.google.com/mapfiles/kml/shapes/placemark_circle.png",
);
pub const POLE_6M_25: StylePreset = StylePreset::point(
    "ff00FFFF",
    "0.8",
    "http://maps.google.com/mapfiles/kml/shapes/placemark_circle.png",
);
pub const POLE_7M_25: StylePreset = StylePreset::point(
    "ffFF00AA",
    "0.8",
    "http://maps.google.com/mapfiles/kml/shapes/placemark_circle.png",
);
pub const POLE_7M_3: StylePreset = StylePreset::point(
    "ffFFFF00",
    "0.8",
    "http://maps.google.com/mapfiles/kml/shapes/placemark_circle.png",
);
pub const POLE_ULIN_8M_3: StylePreset = StylePreset::point(
    "ffFF0000",
    "0.8",
    "http://maps.google.com/mapfiles/kml/shapes/placemark_circle.png",
);
pub const POLE_SHARING: StylePreset = StylePreset::point(
    "ffFFFFFF",
    "0.8",
    "http://maps.google.com/mapfiles/kml/shapes/placemark_circle.png",
);
pub const FAT_16: StylePreset = StylePreset::point(
    "ff00FFFF",
    "0.8",
    "http://maps.google.com/mapfiles/kml/shapes/triangle.png",
);
pub const FAT_EXISTING: StylePreset = StylePreset::point(
    "ffFFFFFF",
    "0.8",
    "http://maps.google.com/mapfiles/kml/shapes/triangle.png",
);
pub const FDT_144: StylePreset = StylePreset::point(
    "ff00FFFF",
    "0.8",
    "http://maps.google.com/mapfiles/kml/shapes/cross-hairs.png",
);
pub const FDT_SHARING: StylePreset = StylePreset::point(
    "ffFFFFFF",
    "0.8",
    "http://maps.google.com/mapfiles/kml/shapes/cross-hairs.png",
);
pub const OLT_PRESET: StylePreset = StylePreset::point(
    "ffFFFFFF",
    "0.8",
    "http://maps.google.com/mapfiles/kml/shapes/ranger_station.png",
);
pub const SLACK_CABLE: StylePreset = StylePreset::point(
    "ff0000FF",
    "0.8",
    "http://maps.google.com/mapfiles/kml/shapes/target.png",
);
pub const SLACK_CABLE_EXISTING: StylePreset = StylePreset::point(
    "ffFFFFFF",
    "0.8",
    "http://maps.google.com/mapfiles/kml/shapes/target.png",
);
pub const JC_24: StylePreset = StylePreset::point(
    "ff00FF00",
    "0.8",
    "http://maps.google.com/mapfiles/kml/shapes/forbidden.png",
);
pub const JC_36: StylePreset = StylePreset::point(
    "ffFF00FF",
    "0.8",
    "http://maps.google.com/mapfiles/kml/shapes/forbidden.png",
);
pub const JC_48: StylePreset = StylePreset::point(
    "ffFF00AA",
    "0.8",
    "http://maps.google.com/mapfiles/kml/shapes/forbidden.png",
);
pub const JC_96: StylePreset = StylePreset::point(
    "ff0000FF",
    "0.8",
    "http://maps.google.com/mapfiles/kml/shapes/forbidden.png",
);
pub const JC_144: StylePreset = StylePreset::point(
    "ff00FFFF",
    "0.8",
    "http://maps.google.com/mapfiles/kml/shapes/forbidden.png",
);
pub const JC_288: StylePreset = StylePreset::point(
    "ff00AAFF",
    "0.8",
    "http://maps.google.com/mapfiles/kml/shapes/forbidden.png",
);
pub const JC_EXISTING: StylePreset = StylePreset::point(
    "ffFFFFFF",
    "0.8",
    "http://maps.google.com/mapfiles/kml/shapes/forbidden.png",
);
pub const HH_80: StylePreset = StylePreset::point(
    "ff00AAFF",
    "0.8",
    "http://maps.google.com/mapfiles/kml/shapes/square.png",
);
pub const HH_EXISTING: StylePreset = StylePreset::point(
    "ffFFFFFF",
    "0.8",
    "http://maps.google.com/mapfiles/kml/shapes/square.png",
);
pub const DEFAULT_PRESET: StylePreset = StylePreset::point(
    "ff808080",
    "0.7",
    "http://maps.google.com/mapfiles/kml/shapes/placemark_circle.png",
);

const CORES: &[u32] = &[288, 144, 96, 72, 48, 36, 24, 12];
const PINK_COLORS: &[&str] = &["FF00FF", "FFFF00FF"];
const POLE_SIZES: &[&str] = &["12-12", "9-5", "9-4", "8-3", "7-5", "7-4", "7-3", "7-2.5", "6-2.5"];

static RE_D_STRIP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"D\d{1,3}").unwrap());
static RE_DIGITS_23: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d{2,3}").unwrap());
static RE_OWNER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(?:MTI|TELKOM|PLN|PARTNER|SHARING|3RD)\b").unwrap());
static RE_CABLE_CTX_EXT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(?:ext|existing|future|belum aktif)\b").unwrap());
static RE_CTX_EXT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(?:ext|existing)\b").unwrap());
static RE_D_BOUNDARY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bD(\d{2,3})\b").unwrap());
static RE_BRACKET_POINT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[\s*\d+\s*:\s*POINT\s*\]").unwrap());
static RE_POLE_9M: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|[^A-Z0-9])0?9\s*(?:M|METER)?(?:$|[^A-Z0-9])").unwrap());
static RE_ASAL_MAIN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"ASAL \u{2014} Main / S\d\d").unwrap());
static RE_LINE_REVIEW: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:route|krossing|crossing|borring|tranching|trenching|plan|dropcore|line)\b")
        .unwrap()
});
static RE_FAT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bfat\b").unwrap());
static RE_FDT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bfdt\b").unwrap());
static RE_PAREN_STRIP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)\([^)]*\)").unwrap());
static RE_JB: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bjb\b|\bjoint").unwrap());
static RE_POLE_KW: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bpole\b|\btiang\b|\bt7\b|\bt9\b|\bnew pole\b|\bsewa\b").unwrap());
static RE_POLE_EXT_KW: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(?:pole ext|ext pole|existing pole|pole sharing)\b").unwrap());
static RE_SLACK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bslack\b|\bhanger\b").unwrap());
static RE_OLT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bolt\b").unwrap());
static RE_A_SUFFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"-A\d{2}$").unwrap());
static RE_CABLE_KW: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bcable\b|\bkabel\b|\bbranching\b|\bmain\b|\bcore\b").unwrap());
static RE_BRANCH_ROUTE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(?:branch|route)\b").unwrap());
static RE_D_EXT_CODE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"-D\d{2,3}(?:\D|$)").unwrap());
static RE_BIDI: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\u{200e}\u{200f}]").unwrap());

#[inline]
fn is_dash_or_word(b: u8) -> bool {
    b == b'-' || b == b'_' || b.is_ascii_alphanumeric()
}

/// Whole-word EXT / EXISTING token avoiding `-` adjacent matches (e.g. `EXT-11` is false).
pub fn ext_is(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let b = lower.as_bytes();
    for pat in [b"existing".as_slice(), b"ext".as_slice()] {
        let mut start = 0usize;
        while let Some(pos) = lower[start..].find(std::str::from_utf8(pat).unwrap()) {
            let abs = start + pos;
            let end = abs + pat.len();
            let left_ok = abs == 0 || !is_dash_or_word(b[abs - 1]);
            let right_ok = end == b.len() || !is_dash_or_word(b[end]);
            if left_ok && right_ok {
                return true;
            }
            start = abs + 1;
        }
    }
    false
}

pub fn core_of(name: &str) -> Option<u32> {
    let coreless = RE_D_STRIP.replace_all(name, "");
    let mut last = None;
    for m in RE_DIGITS_23.find_iter(&coreless) {
        if let Ok(v) = m.as_str().parse::<u32>()
            && CORES.contains(&v)
        {
            last = Some(v);
        }
    }
    last
}

fn cable_preset(core: Option<u32>, ext: bool) -> StylePreset {
    if ext {
        return CABLE_EXT;
    }
    match core.unwrap_or(24) {
        12 => CABLE_12,
        24 => CABLE_24,
        36 => CABLE_36,
        48 => CABLE_48,
        72 => CABLE_72,
        96 => CABLE_96,
        144 => CABLE_144,
        288 => CABLE_288,
        _ => CABLE_24,
    }
}

fn jc_preset(core: Option<u32>, ext: bool) -> StylePreset {
    if ext {
        return JC_EXISTING;
    }
    match core.unwrap_or(24) {
        24 => JC_24,
        36 => JC_36,
        48 => JC_48,
        96 => JC_96,
        144 => JC_144,
        288 => JC_288,
        _ => JC_24,
    }
}

fn jc_core(nm: &str) -> u32 {
    if let Some(c) = core_of(nm) {
        return c;
    }
    if let Some(cap) = RE_D_BOUNDARY.captures(nm)
        && let Ok(v) = cap[1].parse::<u32>()
        && CORES.contains(&v)
    {
        return v;
    }
    24
}

pub fn style_lookup(doc: Option<&XmlNode>) -> (FxHashMap<String, (String, String)>, FxHashMap<String, String>) {
    let mut colors = FxHashMap::default();
    let mut maps = FxHashMap::default();
    let Some(doc) = doc else {
        return (colors, maps);
    };
    for ch in &doc.children {
        if ch.local == "Style"
            && let Some(sid) = ch.attr("id")
        {
            let href = ch
                .child("IconStyle")
                .and_then(|is| is.child("Icon"))
                .and_then(|ic| ic.child_text("href"))
                .or_else(|| ch.child("Icon").and_then(|ic| ic.child_text("href")))
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            let mut color = String::new();
            for st_tag in ["IconStyle", "LineStyle"] {
                if let Some(st) = ch.child(st_tag)
                    && let Some(c) = st.child_text("color")
                {
                    color = c.trim().to_string();
                    break;
                }
            }
            colors.insert(format!("#{sid}"), (href, color));
        } else if ch.local == "StyleMap"
            && let Some(mid) = ch.attr("id")
        {
            for p in &ch.children {
                if p.local == "Pair"
                    && p.child_text("key").is_some_and(|k| k.trim() == "normal")
                {
                    let su = p.child_text("styleUrl").unwrap_or("").trim().to_string();
                    maps.insert(format!("#{mid}"), su);
                }
            }
        }
    }
    (colors, maps)
}

fn source_color<'a>(
    pm: &XmlNode,
    colors: &'a FxHashMap<String, (String, String)>,
    maps: &'a FxHashMap<String, String>,
) -> &'a str {
    if colors.is_empty() {
        return "";
    }
    let u = pm.child_text("styleUrl").unwrap_or("").trim();
    if u.is_empty() {
        return "";
    }
    let target = maps.get(u).map(String::as_str).unwrap_or(u);
    colors.get(target).map(|(_, c)| c.as_str()).unwrap_or("")
}

fn cable_core(
    pm: &XmlNode,
    nm: &str,
    colors: &FxHashMap<String, (String, String)>,
    maps: &FxHashMap<String, String>,
) -> u32 {
    if let Some(c) = core_of(nm) {
        return c;
    }
    let col = source_color(pm, colors, maps).to_ascii_uppercase();
    if PINK_COLORS.contains(&col.as_str()) {
        12
    } else {
        24
    }
}

fn pole_size(s: &str) -> &'static str {
    let u = s.to_ascii_uppercase();
    for tok in POLE_SIZES {
        if u.contains(tok) {
            return tok;
        }
    }
    ""
}

fn pole_preset(nm: &str, nine: bool, force_ext: bool, blob: Option<&str>) -> StylePreset {
    if force_ext || ext_is(nm) || RE_OWNER.is_match(nm) {
        return POLE_SHARING;
    }
    let mut size = blob.map(pole_size).unwrap_or("");
    if size.is_empty() {
        let up = nm.to_ascii_uppercase().replace('[', " ");
        let item = RE_BRACKET_POINT.replace_all(&up, " ");
        if RE_POLE_9M.is_match(&item) {
            size = "9-4";
        } else {
            size = "7-4";
        }
        if nine && size == "7-4" {
            size = "9-4";
        }
    }
    match size {
        "6-2.5" => POLE_6M_25,
        "7-2.5" => POLE_7M_25,
        "7-3" => POLE_7M_3,
        "7-4" | "7-5" => POLE_7M_4,
        "9-4" => POLE_9M_4,
        "9-5" | "8-3" => POLE_ULIN_8M_3,
        "12-12" => POLE_12M_12,
        _ => POLE_7M_4,
    }
}

pub fn preset_for(
    pm: &XmlNode,
    path: &[String],
    colors: &FxHashMap<String, (String, String)>,
    maps: &FxHashMap<String, String>,
) -> Option<StylePreset> {
    let leaves: Vec<&str> = path
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    let raw_nm = pm.folder_name();
    let nm_clean = RE_BIDI.replace_all(raw_nm, "");
    let nm = nm_clean.trim();

    if leaves
        .iter()
        .any(|x| *x == "BOUNDARY CLUSTER" || *x == "BOUNDARY FAT")
    {
        return None;
    }

    let Some(&leaf) = leaves.last() else {
        return Some(DEFAULT_PRESET);
    };
    let parent = if leaves.len() >= 2 {
        leaves[leaves.len() - 2]
    } else {
        ""
    };

    if parent == "HP COVER" || leaf == "HP COVER" {
        return Some(HOMEPASS_COVER);
    }
    if leaf == "FAT" {
        return Some(if ext_is(nm) { FAT_EXISTING } else { FAT_16 });
    }
    if leaf == "FDT" {
        return Some(if ext_is(nm) { FDT_SHARING } else { FDT_144 });
    }
    if leaf == "OLT" {
        return Some(OLT_PRESET);
    }
    if leaf.starts_with("EXISTING POLE") {
        return Some(POLE_SHARING);
    }
    if leaf.starts_with("NEW POLE") {
        let nine = leaf.contains('9');
        let blob = format!("{} / {}", leaves.join(" / "), nm);
        return Some(pole_preset(nm, nine, false, Some(&blob)));
    }
    if leaf == "SLACK HANGER" {
        return Some(if ext_is(nm) {
            SLACK_CABLE_EXISTING
        } else {
            SLACK_CABLE
        });
    }
    if leaf == "NEW HH 80X80X130" || leaf == "EXISTING HH 80X80X130" {
        return Some(if leaf.starts_with("EXISTING") {
            HH_EXISTING
        } else {
            HH_80
        });
    }
    if leaf == "JOINT CLOSURE" {
        return Some(jc_preset(Some(jc_core(nm)), ext_is(nm)));
    }
    if leaf == "DISTRIBUTION CABLE" {
        if nm.is_empty() {
            return None;
        }
        let core = core_of(nm).unwrap_or_else(|| {
            let col = source_color(pm, colors, maps).to_ascii_uppercase();
            if PINK_COLORS.contains(&col.as_str()) {
                12
            } else {
                24
            }
        });
        return Some(cable_preset(Some(core), false));
    }
    if leaf == "CABLE" {
        if nm.is_empty() {
            return None;
        }
        let joined = leaves.join(" ");
        let ext = ext_is(nm) || RE_CABLE_CTX_EXT.is_match(&joined);
        let core = cable_core(pm, nm, colors, maps);
        return Some(cable_preset(Some(core), ext));
    }

    // ASAL / review branches
    let is_line = pm
        .children
        .iter()
        .any(|c| matches!(c.local.as_str(), "LineString" | "Polygon"));
    let in_path = leaf.to_ascii_lowercase();
    let txt = format!("{leaf} {nm}").to_ascii_lowercase();
    let joined = leaves.join(" ");
    let ctx_ext = ext_is(nm) || RE_CTX_EXT.is_match(&joined);

    if RE_ASAL_MAIN.is_match(leaf) {
        return None;
    }
    if is_line && RE_LINE_REVIEW.is_match(nm) {
        return None;
    }
    if RE_FAT.is_match(&txt) {
        return Some(if ctx_ext { FAT_EXISTING } else { FAT_16 });
    }
    let fdt_txt = RE_PAREN_STRIP.replace_all(&txt, " ");
    if RE_FDT.is_match(&fdt_txt) {
        let ext = ext_is(nm) || in_path.contains("existing");
        return Some(if ext { FDT_SHARING } else { FDT_144 });
    }
    if RE_JB.is_match(&txt) {
        return Some(jc_preset(Some(jc_core(nm)), ctx_ext));
    }
    if RE_POLE_KW.is_match(&txt) {
        let ext = ctx_ext || in_path.contains("pole ext") || RE_POLE_EXT_KW.is_match(&txt);
        let blob = format!("{} / {}", leaves.join(" / "), nm);
        return Some(pole_preset(nm, false, ext, Some(&blob)));
    }
    if RE_SLACK.is_match(&txt) {
        return Some(if ctx_ext {
            SLACK_CABLE_EXISTING
        } else {
            SLACK_CABLE
        });
    }
    if txt.contains("house count") {
        return Some(HOMEPASS_COVER);
    }
    if RE_OLT.is_match(&txt) {
        return Some(OLT_PRESET);
    }
    if !is_line && RE_A_SUFFIX.is_match(nm) {
        return Some(FDT_144);
    }
    if is_line && (RE_CABLE_KW.is_match(&txt) || core_of(nm).is_some()) {
        if nm.is_empty() {
            return None;
        }
        let core = cable_core(pm, nm, colors, maps);
        if in_path.contains("branch") || in_path.contains("route") || RE_BRANCH_ROUTE.is_match(nm) {
            return Some(cable_preset(Some(core), false));
        }
        let ext = ext_is(nm) || RE_CABLE_CTX_EXT.is_match(&joined);
        return Some(cable_preset(Some(core), ext));
    }
    if ext_is(nm) {
        if RE_D_EXT_CODE.is_match(nm) {
            return Some(FDT_SHARING);
        }
        return Some(DEFAULT_PRESET);
    }
    if is_line {
        return None;
    }
    Some(DEFAULT_PRESET)
}

pub fn style_element_for(preset: StylePreset) -> XmlNode {
    let mut st = XmlNode::new("Style");
    match preset.kind {
        PresetKind::Line => {
            let mut ls = XmlNode::new("LineStyle");
            ls.children.push(XmlNode::with_text("color", preset.color));
            ls.children.push(XmlNode::with_text("width", preset.width));
            st.children.push(ls);
        }
        PresetKind::Point => {
            let mut ic = XmlNode::new("IconStyle");
            ic.children.push(XmlNode::with_text("color", preset.color));
            ic.children.push(XmlNode::with_text("scale", preset.scale));
            let mut ii = XmlNode::new("Icon");
            ii.children.push(XmlNode::with_text("href", preset.href));
            ic.children.push(ii);
            st.children.push(ic);
        }
    }
    st
}
