// Klasifikasi preset placemark + resolver style + recursor process_tree.
// Sumber: optimize_process_kmz.py:101-533 (keyword/regex/classifier),
// 173-199 (id index), 201-278 (resolve_original_style), 758-845
// (_normalize_device_name_ftth, process_tree), 958-965 (mark_ext_fdt),
// 1001-1089 (predikat pole/JB/OLT).

use crate::helpers as H;
use crate::kml::model::{NodeId, Tree};
use regex::Regex;
use std::collections::HashMap;
use std::sync::OnceLock;

// ============================ keyword groups ============================

pub const NEW_POLE_KW: &[&str] = &["new pole", "np"];
pub const TELKOM_KW: &[&str] = &["telkom", "tlkm", "tel"];
pub const PLN_KW: &[&str] = &["pln", "pju"];
pub const INDIHOME_KW: &[&str] = &["indihome"];
pub const LINKNET_KW: &[&str] = &["linknet", "link net", "lingnet", "linket", "linmet", "ln"];
pub const BIZNET_KW: &[&str] = &["biznet", "biz net"];
pub const FMI_KW: &[&str] = &["fmi"];
pub const PE_KW: &[&str] = &["pe"];
pub const POLE_NAME_KW: &[&str] = &["pole", "tiang", "ploe", "te"];
pub const MTI_KW: &[&str] = &["mti"];
pub const EXISTING_FOLDER_KW: &[&str] = &["exs", "existing", "ext", "eks"];
pub const EXISTING_KW: &[&str] = &[
    "ext", "existing", "exsiting", "eksisting", "exp", "xp", "ln", "sharing", "3rd", "exs", "eks",
    "pe", "pln", "pju", "indihome", "ex", "telkom", "tlkm",
];

// ============================ regex (once) =============================

pub(crate) fn fat_suffix_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)a\d+(?:-{1,}\w+)?$").unwrap())
}
pub(crate) fn fat_vcode_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)-v\d+(?:-{1,}\w+)?$").unwrap())
}
fn segment_code_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"[A-Z]{3}-[A-Z0-9]{3}-[DF]\d{2}").unwrap())
}
fn jb_code_re() -> &'static Regex {
    // PY `(?i)(?:^|-)c\d+(?=(?:-\d{1,3})?$)` — lookahead dipindah ke konsumsi
    // (hanya dipakai untuk uji keberadaan, bukan capture).
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)(?:^|-)c\d+(?:-\d{1,3})?$").unwrap())
}
fn pole_designation_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(?i)(?:^|[\s_-])(?:NP|T7)\s*\d|(?:^|[-_\s])POLE(?:-\d+)?$").unwrap()
    })
}
fn pole_token_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)(?:^|[\s_-])POLE(?:[\s_-]|$)").unwrap())
}
fn olt_dash_re() -> &'static Regex {
    // PY `^(?=[A-Z0-9]*[A-Z])[A-Z0-9]+-(?=[A-Z0-9]*[A-Z])[A-Z0-9]+$` —
    // dua lookahead "harus mengandung huruf" dicek di kode (is_olt_dash_name).
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)^[a-z0-9]+-[a-z0-9]+$").unwrap())
}
fn ln_num_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)\bln\s*\d*\b").unwrap())
}
fn t7_inch_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r#"(?i)t7\s*"?\s*"?(\d+)"?"#).unwrap())
}
fn hp_count_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)^D\d{2}-S\d{2}-\d{2,4}$").unwrap())
}
pub(crate) fn ext_pole_label_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(?i)^ext\s+[a-z]{3}-[a-z0-9]{3}-[df]\d{2}\s+\S+\s*$").unwrap()
    })
}
fn ext_fdt_label_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)^(?:Ext\.?|Existing)\s+FDT\s+\S").unwrap())
}
fn fat_codename_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            r"^[a-z]{3}-{1,}[a-z0-9]{3}-{1,}d\d{2}(?:-{1,}s\d{2})?(?:-{1,}jb\d*)?(?:-{1,}c\d{2})?-{1,}a\d{2}(?:-{1,}\d+)?$",
        )
        .unwrap()
    })
}
fn jb_token_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)\bjb\d*(?:\b|_)").unwrap())
}
fn jb_core_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)-f\d+-0?(12|24|36|48|72|96|144|288)\b").unwrap())
}
fn jb_word_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)\bjb\d*\b").unwrap())
}
fn njb_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)\bnjb\d*\b").unwrap())
}
fn core_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?:-|\b)0?(288|144|96|72|48|36|24|12)c?\b").unwrap())
}
fn core_cable_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?:-|\b)0?(288|144|96|72|48|36|24|12)(?:c|f|core)?\b").unwrap())
}
fn parens_count_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\(\s*[\d\s]+\)").unwrap())
}
fn bare_company_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            r"(?i)(?:telkom|tlkm|tel|pln|pju|indihome|linknet|lingnet|linket|linmet|link\s*net|biznet|biz\s*net|fmi|mti|ln|np)(?:[\s_-]*\d+)?",
        )
        .unwrap()
    })
}
fn mti_space_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)^(mti|pln|fat)\s").unwrap())
}
fn ln_word_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)\bln\b").unwrap())
}
fn olt_excl_word_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)\b(?:ext|eks|exs|existing|pe|np)\b").unwrap())
}
fn olt_excl_prefix_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)^ex[-_\s]").unwrap())
}
fn bare_company_prefix_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)^(?:ext|eks|exs|existing|exp|xp)[\s_-]*").unwrap())
}

// ================== regex rantai pole (classify_pole_target) =============

fn np_word_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)\bnp\b").unwrap())
}
fn pole_num_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)\bpole\s*\d").unwrap())
}
fn mti_word_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)\bmti\b").unwrap())
}
fn t_ext_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)^t[\s_-]*(?:ext|eks|exs|existing)\b").unwrap())
}
fn tiang_ext_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)^tiang\s+(?:ext|eks|exs|existing)\b").unwrap())
}
fn pe_word_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)\bpe\b").unwrap())
}
fn pole_ext_a_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(?i)\b(?:tiang|pole|ploe)\b.*\b(?:exs|existing|ext|eks)\b").unwrap()
    })
}
fn pole_ext_b_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(?i)\b(?:exs|existing|ext|eks)\b.*\b(?:tiang|pole|ploe)\b").unwrap()
    })
}
fn ext_like_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(?i)^(?:ext|existing|eksisting|exsissing|eks|exs)[\s_-](.+)$").unwrap()
    })
}
fn hh_start_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)^(?:hh|handhole|chamber)\b").unwrap())
}
fn ctx_existing_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(?i)\b(?:existing|exsiting|eksisting|exs|eks|ext)\b").unwrap()
    })
}
fn ctx_existing_desc_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(?i)\b(?:existing|exsiting|eksisting|exs|eks)\b").unwrap()
    })
}
fn pole_suffix_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)(\d+)M\s*-\s*([\d.]+) INCH").unwrap())
}
fn bare_company_suffix_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)[\s_-]*(?:ext|eks|exs|existing|exp|xp)$").unwrap())
}

// ============================ predikat ==================================

/// `is_pole_designation` (py:1001)
pub fn is_pole_designation(name_lower: &str) -> bool {
    pole_designation_re().is_match(name_lower.trim())
}

/// `is_jb_name` (py:1014)
pub fn is_jb_name(name_lower: &str) -> bool {
    let n = name_lower.trim();
    if is_pole_designation(n) {
        return false;
    }
    if n.starts_with("mti-") || n.starts_with("fat-") {
        return false;
    }
    if mti_space_re().is_match(n) {
        return false;
    }
    if n.contains("petikan") {
        return true;
    }
    if fat_suffix_re().is_match(n) || fat_vcode_re().is_match(n) {
        return false;
    }
    if n.contains("njb") {
        return true;
    }
    if jb_token_re().is_match(n) || n.contains("joint") || n.contains("closure") {
        return true;
    }
    if jb_core_re().is_match(n) {
        return true;
    }
    jb_code_re().is_match(n)
}

/// `is_olt_dash_name` (py:1061)
pub fn is_olt_dash_name(name: &str) -> bool {
    let t = name.trim();
    if !olt_dash_re().is_match(t) {
        return false;
    }
    // dua bagian harus masing-masing mengandung minimal satu huruf
    // (padanan lookahead PY `(?=[A-Z0-9]*[A-Z])`)
    let parts: Vec<&str> = t.split('-').collect();
    if parts.len() != 2 {
        return false;
    }
    if !parts[0].chars().any(|c| c.is_ascii_alphabetic())
        || !parts[1].chars().any(|c| c.is_ascii_alphabetic())
    {
        return false;
    }
    let lower = t.to_lowercase();
    const EXCL: [&str; 14] = [
        "telkom", "tlkm", "linknet", "lingnet", "linket", "linmet", "indihome", "biznet", "pln",
        "pju", "mti", "fmi", "pole", "tiang",
    ];
    if EXCL.iter().any(|k| lower.contains(k)) {
        return false;
    }
    if olt_excl_word_re().is_match(&lower) {
        return false;
    }
    if olt_excl_prefix_re().is_match(&lower) {
        return false;
    }
    if ln_num_re().is_match(&lower) {
        return false;
    }
    true
}

pub fn is_linknet_name(name: &str) -> bool {
    let t = name.to_lowercase();
    t.contains("linknet")
        || t.contains("link net")
        || t.contains("lingnet")
        || t.contains("linket")
        || t.contains("linmet")
        || ln_num_re().is_match(&t)
}

pub fn is_biznet_name(name: &str) -> bool {
    let t = name.to_lowercase();
    t.contains("biznet") || t.contains("biz net")
}

/// `_has_exact_ancestor_folder` (py:1103)
pub fn has_exact_ancestor_folder(path_folders: &[String], names: &[&str]) -> bool {
    let names_lower: Vec<String> = names.iter().map(|n| n.to_lowercase()).collect();
    for f in path_folders {
        if names_lower.iter().any(|nl| nl == &f.trim().to_lowercase()) {
            return true;
        }
    }
    false
}

/// `is_housecount_context` (py:1117)
pub fn is_housecount_context(path_folders: &[String], desc_text: &str) -> bool {
    for f in path_folders {
        let fl = f.to_lowercase();
        if fl.contains("housecount")
            || fl.contains("homecount")
            || fl.contains("mapstrain")
            || fl.contains("strainmap")
            || fl.contains("hp cover")
            || fl.contains("homepass")
        {
            return true;
        }
    }
    let d = desc_text.to_lowercase();
    d.contains("housecount")
        || d.contains("homecount")
        || d.contains("mapstrain")
        || d.contains("strainmap")
        || d.contains("hp cover")
        || d.contains("homepass")
}

/// `_bare_company_pole_name` (py:1295)
pub fn bare_company_pole_name(p_name: &str) -> bool {
    let s = p_name.trim();
    let t = bare_company_prefix_re().replace(s, "");
    let t = bare_company_suffix_re().replace(&t, "");
    let t = t.trim();
    if t.is_empty() {
        return true;
    }
    bare_company_re().is_match(t) && bare_company_re().find(t).is_some_and(|m| m.len() == t.len())
}

// ====================== id index & resolve style ========================

/// `_get_style_id_index` (py:184) — indeks id elemen per dokumen.
pub struct StyleIdIndex {
    map: HashMap<String, NodeId>,
}

impl StyleIdIndex {
    pub fn build(tree: &Tree, root: NodeId) -> Self {
        let mut map = HashMap::new();
        if let Some(eid) = tree.get(root, "id") {
            if !eid.is_empty() {
                map.insert(eid.to_string(), root);
            }
        }
        for d in tree.descendants(root) {
            if let Some(eid) = tree.get(d, "id") {
                if !eid.is_empty() {
                    map.insert(eid.to_string(), d);
                }
            }
        }
        Self { map }
    }

    pub fn get(&self, id: &str) -> Option<NodeId> {
        self.map.get(id).copied()
    }
}

/// `resolve_original_style` (py:201) — (warna LineStyle, href IconStyle)
/// pertama yang ditemukan pada placemark, lalu styleUrl (StyleMap/Style).
pub fn resolve_original_style(
    tree: &Tree,
    ns: &str,
    pm: NodeId,
    idx: &StyleIdIndex,
) -> (Option<String>, Option<String>) {
    let mut orig_color: Option<String> = None;
    let mut orig_icon: Option<String> = None;

    let ls_tag = H::q(ns, "LineStyle");
    let color_tag = H::q(ns, "color");
    for ls in tree.findall_from(pm, &ls_tag) {
        if let Some(c) = tree.child(ls, &color_tag) {
            if let Some(t) = tree.text(c) {
                orig_color = Some(t.trim().to_lowercase());
            }
            break;
        }
    }

    let is_tag = H::q(ns, "IconStyle");
    let icon_tag = H::q(ns, "Icon");
    let href_tag = H::q(ns, "href");
    for ist in tree.findall_from(pm, &is_tag) {
        let icon = match tree.child(ist, &icon_tag) {
            Some(i) => i,
            None => continue,
        };
        if let Some(href) = tree.child(icon, &href_tag) {
            if let Some(t) = tree.text(href) {
                orig_icon = Some(t.trim().to_string());
            }
            break;
        }
    }

    let url_tag = H::q(ns, "styleUrl");
    if let Some(su) = tree.child(pm, &url_tag) {
        let txt = tree.text(su).map(str::trim).unwrap_or("");
        if !txt.is_empty() {
            let style_id = txt.strip_prefix('#').unwrap_or(txt);
            if let Some(node) = idx.get(style_id) {
                let map_tag = H::q(ns, "StyleMap");
                let style_tag = H::q(ns, "Style");
                if tree.tag(node) == map_tag.as_str() {
                    let key_tag = H::q(ns, "key");
                    'pairs: for pair in tree.children(node) {
                        let is_normal = tree
                            .child(pair, &key_tag)
                            .and_then(|k| tree.text(k))
                            .is_some_and(|t| t == "normal");
                        if !is_normal {
                            continue;
                        }
                        if let Some(sub_url) = tree.child(pair, &url_tag) {
                            let sub_txt = tree.text(sub_url).map(str::trim).unwrap_or("");
                            if sub_txt.is_empty() {
                                continue 'pairs;
                            }
                            let sub_id = sub_txt.strip_prefix('#').unwrap_or(sub_txt);
                            let mut sub_node = idx.get(sub_id);
                            if let Some(sn) = sub_node {
                                if tree.tag(sn) != style_tag.as_str() {
                                    sub_node = None;
                                }
                            }
                            if let Some(sn) = sub_node {
                                fill_from_style(
                                    tree, ns, sn, &mut orig_color, &mut orig_icon,
                                );
                            }
                        }
                    }
                } else if tree.tag(node) == style_tag.as_str() {
                    fill_from_style(tree, ns, node, &mut orig_color, &mut orig_icon);
                }
            }
        }
    }
    (orig_color, orig_icon)
}

fn fill_from_style(
    tree: &Tree,
    ns: &str,
    node: NodeId,
    orig_color: &mut Option<String>,
    orig_icon: &mut Option<String>,
) {
    let ls_tag = H::q(ns, "LineStyle");
    let color_tag = H::q(ns, "color");
    if orig_color.is_none() {
        if let Some(l) = tree.find_first_from(node, &ls_tag) {
            if let Some(c) = tree.child(l, &color_tag) {
                if let Some(t) = tree.text(c) {
                    *orig_color = Some(t.trim().to_lowercase());
                }
            }
        }
    }
    if orig_icon.is_none() {
        let is_tag = H::q(ns, "IconStyle");
        let icon_tag = H::q(ns, "Icon");
        let href_tag = H::q(ns, "href");
        if let Some(ist) = tree.find_first_from(node, &is_tag) {
            if let Some(icon) = tree.child(ist, &icon_tag) {
                if let Some(href) = tree.child(icon, &href_tag) {
                    if let Some(t) = tree.text(href) {
                        *orig_icon = Some(t.trim().to_string());
                    }
                }
            }
        }
    }
}

// ============================ classifier ================================

/// `get_preset_for_item` (py:280)
pub fn get_preset_for_item(
    name: &str,
    path_folders: &[String],
    is_point: bool,
    is_line: bool,
    _orig_color: Option<&str>,
    orig_icon: Option<&str>,
    description: &str,
) -> Option<String> {
    let name_lower = name.to_lowercase();
    // hanya dua folder terakhir, supaya nama folder root tidak mencemari
    let path_lower: Vec<String> = path_folders.iter().map(|f| f.to_lowercase()).collect();
    let from = path_lower.len().saturating_sub(2);
    let local_folders: Vec<&str> = path_lower[from..].iter().map(|s| s.as_str()).collect();
    let local_text = {
        let mut s = String::new();
        for f in &local_folders {
            s.push_str(f);
            s.push(' ');
        }
        s.push_str(&name_lower);
        s
    };
    let folder_text = local_folders.join(" ");
    let full_folder_text = path_lower.join(" ");
    let desc_text = description.to_lowercase();

    let check_ext = |t: &str| H::kw_hit(t, EXISTING_KW);

    if is_point {
        if is_housecount_context(path_folders, &desc_text) {
            return Some("HOMEPASS COVER".to_string());
        }
        if name_lower.contains("penanda") {
            return Some("POLE 7M - 4 INCH".to_string());
        }
        if name_lower.contains("chamber") {
            return Some("OLT".to_string());
        }
        if hp_count_re().is_match(name.trim()) {
            return Some("HOMEPASS COVER".to_string());
        }
        let in_homepass = path_folders.iter().any(|f| {
            let fu = f.trim().to_uppercase();
            let fl = f.to_lowercase();
            fu == "HP" || fl.contains("hp cover") || fl.contains("homepass") || fl.contains("housecount")
        });
        if is_olt_dash_name(name) && !in_homepass {
            return Some("OLT".to_string());
        }
        let in_olt_folder =
            has_exact_ancestor_folder(path_folders, &["OLT", "POP"]) && !bare_company_pole_name(&name_lower);
        let homegarden = orig_icon
            .is_some_and(|h| h.to_lowercase().ends_with("homegardenbusiness.png"));
        if !in_homepass
            && !is_housecount_context(path_folders, &desc_text)
            && (in_olt_folder || homegarden)
        {
            return Some("OLT".to_string());
        }

        let _is_hh_name = name_lower.split_whitespace().any(|w| w == "hh") || name_lower.contains("handhole");
        let _is_hh_folder = path_folders.iter().any(|f| {
            let fl = f.to_lowercase();
            fl.contains("hh") || fl.contains("handhole")
        });
        if _is_hh_name || _is_hh_folder {
            if check_ext(&local_text) || check_ext(&desc_text) {
                return Some("HANDHOLE EXISTING".to_string());
            }
            return Some("HANDHOLE 80x80x130".to_string());
        }

        if fat_codename_re().is_match(name_lower.trim()) {
            if check_ext(&folder_text) || check_ext(&local_text) || check_ext(&desc_text) {
                return Some("FAT EXISTING".to_string());
            }
            return Some("FAT 16 CORE".to_string());
        }

        let is_pole_context = local_text.contains("pole")
            || local_text.contains("ploe")
            || local_text.contains("tiang")
            || local_text.contains("7-4")
            || local_text.contains("ln fat")
            || local_text.contains("ln jb")
            || local_text.contains("linknet fat")
            || local_text.contains("linknet jb")
            || H::kw_hit(&local_text, NEW_POLE_KW)
            || H::kw_hit(&local_text, TELKOM_KW)
            || H::kw_hit(&local_text, PLN_KW)
            || H::kw_hit(&local_text, LINKNET_KW)
            || H::kw_hit(&local_text, INDIHOME_KW)
            || H::kw_hit(&local_text, FMI_KW)
            || H::kw_hit(&local_text, BIZNET_KW)
            || H::kw_hit(&local_text, PE_KW)
            || t7_inch_re().is_match(&name_lower)
            || is_linknet_name(&local_text)
            || is_biznet_name(&local_text);
        let jb_name_wins = is_jb_name(&name_lower)
            && !ln_word_re().is_match(&name_lower)
            && ![
                "linknet", "link net", "lingnet", "biznet", "biz net", "mti", "telkom", "tlkm",
                "pln", "pju", "indihome", "fmi",
            ]
            .iter()
            .any(|k| name_lower.contains(k));
        if is_pole_context && !jb_name_wins {
            if let Some(t7m) = t7_inch_re().captures(&name_lower) {
                return Some(format!("POLE 7M - {} INCH", &t7m[1]));
            }
            let is_np = H::kw_hit(&name_lower, NEW_POLE_KW);
            if is_np && name_lower.contains("7-4") {
                return Some("POLE 7M - 4 INCH".to_string());
            }
            if !is_np && (check_ext(&folder_text) || check_ext(&local_text) || check_ext(&desc_text)) {
                return Some("POLE SHARING / 3RD PARTY / EXT".to_string());
            }
            let immediate_folder = path_folders.last().map(|f| f.to_lowercase()).unwrap_or_default();
            // (N) dalam nama folder adalah jumlah placemark, bukan ukuran
            let size_folder = parens_count_re().replace_all(&immediate_folder, "");
            let size_folder = size_folder.trim();
            if size_folder.contains('6') && size_folder.contains("2.5") {
                return Some("POLE 6M - 2.5 INCH".to_string());
            }
            if size_folder.contains('7') && size_folder.contains("2.5") {
                return Some("POLE 7M - 2.5 INCH".to_string());
            }
            if size_folder.contains('7') && size_folder.contains('3') {
                return Some("POLE 7M - 3 INCH".to_string());
            }
            if name_lower.contains("t9")
                || name_lower.contains("(t9)")
                || local_text.contains("t9")
            {
                return Some("POLE 9M - 4 INCH".to_string());
            }
            if size_folder.contains('9') {
                return Some("POLE 9M - 4 INCH".to_string());
            }
            if size_folder.contains("12") {
                return Some("POLE 12M - 12 INCH".to_string());
            }
            if size_folder.contains("ulin") {
                return Some("POLE ULIN 8M - 3 INCH".to_string());
            }
            return Some("POLE 7M - 4 INCH".to_string());
        }

        if local_text.contains("hanger") {
            if check_ext(&local_text) || check_ext(&desc_text) {
                return Some("SLACK CABLE EXISTING".to_string());
            }
            return Some("SLACK CABLE".to_string());
        }
        if local_text.contains("slack") {
            if check_ext(&local_text) || check_ext(&desc_text) {
                return Some("SLACK CABLE EXISTING".to_string());
            }
            return Some("SLACK CABLE".to_string());
        }

        let folder_jb_hint =
            jb_word_re().is_match(&local_text) || local_text.contains("joint") || local_text.contains("closure");
        let is_petikan = name_lower.contains("petikan");
        if !name_lower.trim().starts_with("mti-")
            && !name_lower.trim().starts_with("fat-")
            && (is_jb_name(&name_lower) || folder_jb_hint)
            && (!fat_suffix_re().is_match(name_lower.trim()) || is_petikan)
        {
            if njb_re().is_match(&name_lower) {
                if let Some(m) = core_re().captures(&name_lower) {
                    let njb_core: u32 = m[1].parse().unwrap_or(24);
                    return Some(if njb_core <= 24 {
                        "JOINT CLOSURE 24 CORE".to_string()
                    } else {
                        format!("JOINT CLOSURE {njb_core} CORE")
                    });
                }
                return Some("JOINT CLOSURE 24 CORE".to_string());
            }
            if check_ext(&local_text) || check_ext(&desc_text) {
                return Some("JOINT CLOSURE EXISTING".to_string());
            }
            let in_cluster = full_folder_text.contains("cluster");
            let in_feeder = full_folder_text.contains("feeder") && !in_cluster;
            if let Some(m) = core_re().captures(&name_lower) {
                let core_val: u32 = m[1].parse().unwrap_or(0);
                if core_val <= 24 {
                    return Some(if in_feeder {
                        "JOINT CLOSURE 48 CORE".to_string()
                    } else {
                        "JOINT CLOSURE 24 CORE".to_string()
                    });
                }
                return Some(if in_cluster {
                    "JOINT CLOSURE 24 CORE".to_string()
                } else {
                    format!("JOINT CLOSURE {core_val} CORE")
                });
            }
            return Some(if in_feeder {
                "JOINT CLOSURE 48 CORE".to_string()
            } else {
                "JOINT CLOSURE 24 CORE".to_string()
            });
        }

        if local_text.contains("fat") || fat_suffix_re().is_match(name_lower.trim()) {
            if check_ext(&folder_text) || check_ext(&local_text) || check_ext(&desc_text) {
                return Some("FAT EXISTING".to_string());
            }
            return Some("FAT 16 CORE".to_string());
        }

        let bare_code_fdt = segment_code_re().is_match(&name.to_uppercase())
            && !ext_pole_label_re().is_match(name.trim())
            && !fat_suffix_re().is_match(name_lower.trim())
            && !is_jb_name(&name_lower)
            && !local_text.contains("pole");
        if (local_text.contains("fdt") || bare_code_fdt) && !pole_token_re().is_match(&name_lower) {
            if check_ext(&folder_text) || check_ext(&local_text) || check_ext(&desc_text) {
                return Some("FDT SHARING / 3RD PARTY / EXT".to_string());
            }
            if local_text.contains("288") {
                return Some("FDT 288 CORE".to_string());
            }
            if local_text.contains("96") {
                return Some("FDT 96 CORE".to_string());
            }
            if local_text.contains("72") {
                return Some("FDT 72 CORE".to_string());
            }
            if local_text.contains("48") {
                return Some("FDT 48 CORE".to_string());
            }
            return Some("FDT 144 CORE".to_string());
        }

        if local_text.contains("homepass")
            || local_text.contains("housecount")
            || local_text.split_whitespace().any(|w| w == "hp")
            || local_text.contains("hp cover")
        {
            return Some("HOMEPASS COVER".to_string());
        }

        if local_text.contains("handhole") || local_text.split_whitespace().any(|w| w == "hh") {
            if check_ext(&local_text) || check_ext(&desc_text) {
                return Some("HANDHOLE EXISTING".to_string());
            }
            return Some("HANDHOLE 80x80x130".to_string());
        }

        if local_text.contains("t way") {
            return Some("T WAY".to_string());
        }
    }

    if is_line {
        if local_text.contains("sling") {
            return Some("SLING WIRE".to_string());
        }
        if local_text.contains("drop") || local_text.contains("mapstrain") {
            return Some("DROP WIRE".to_string());
        }
        if local_text.contains("tali") {
            return Some("TALI PANCING".to_string());
        }
        if local_text.contains("galvanis") {
            return Some("GALVANIS".to_string());
        }
        if local_text.contains("sub") || local_text.contains("hdpe") || local_text.contains("duct") {
            if check_ext(&local_text) || check_ext(&folder_text) || check_ext(&desc_text) {
                return Some("SUB DUCT 3RD PARTY".to_string());
            }
            return Some("SUB DUCT 40/34".to_string());
        }
        if local_text.contains("pvc") {
            return Some("PVC 4INCH".to_string());
        }
        let is_dist = full_folder_text.contains("distribution") || full_folder_text.contains("distrib");
        if let Some(m) = core_cable_re().captures(&name_lower) {
            let c_val: u32 = m[1].parse().unwrap_or(0);
            if is_dist && c_val > 24 {
                return Some("CABLE ADSS 24 CORE".to_string());
            }
            return Some(format!("CABLE ADSS {c_val} CORE"));
        }
        if name_lower.contains("olt") || folder_text.contains("feeder") {
            return Some("CABLE ADSS 144 CORE".to_string());
        }
    }

    None
}

// ============================ mark & normalize ==========================

/// `mark_ext_fdt` (py:958) — FDT existing tetap di folder, warna diputihkan.
pub fn mark_ext_fdt(tree: &mut Tree, ns: &str, pm: NodeId) {
    let color_path = H::q(ns, "color");
    let mut found: Option<NodeId> = None;
    let is_tag = H::q(ns, "IconStyle");
    for ist in tree.findall_from(pm, &is_tag) {
        if let Some(c) = tree.child(ist, &color_path) {
            found = Some(c);
            break;
        }
    }
    match found {
        None => crate::passes::style::apply_style(tree, pm, ns, "FDT SHARING / 3RD PARTY / EXT", None),
        Some(col) => {
            let is_white = tree
                .text(col)
                .is_some_and(|t| t.trim().to_lowercase() == "ffffffff");
            if !is_white {
                tree.set_text(col, Some("ffffffff".to_string()));
            }
        }
    }
}

/// `_normalize_device_name_ftth` (py:764) — dash-normalisasi nama perangkat,
/// label EXT FDT portal tetap memakai spasi.
pub fn normalize_device_name_ftth(text: &str) -> String {
    if text.is_empty() {
        return text.to_string();
    }
    let stripped = text.trim();
    if ext_fdt_label_re().is_match(stripped) {
        return stripped.to_string();
    }
    stripped.replace(' ', "-").replace('_', "-")
}

/// `process_tree` (py:781) — recursor: normalisasi folder FDT + restyle
/// tiap placemark (Point/LineString) lewat classifier preset.
pub fn process_tree(
    tree: &mut Tree,
    ns: &str,
    elem: NodeId,
    path_folders: &mut Vec<String>,
    _document: NodeId,
    root: NodeId,
    segment_universe: &[String],
    idx: &StyleIdIndex,
) {
    let folder_tag = H::q(ns, "Folder");
    let name_tag = H::q(ns, "name");
    let pm_tag = H::q(ns, "Placemark");

    if tree.tag(elem) == folder_tag.as_str() {
        let name = tree
            .child(elem, &name_tag)
            .and_then(|n| tree.text(n))
            .map(str::trim)
            .unwrap_or("");
        if name.to_uppercase() == "FDT" {
            for p in tree.findall_from(elem, &pm_tag) {
                let pn = tree.child(p, &name_tag);
                let txt = pn.and_then(|n| tree.text(n));
                if txt.is_none() || H::has_preserved_geometry_name(tree, p, ns) {
                    continue;
                }
                let t = txt.unwrap_or("");
                let trimmed = t.trim();
                if trimmed.eq_ignore_ascii_case("untitled polygon")
                    || trimmed.eq_ignore_ascii_case("untitled path")
                {
                    continue;
                }
                let new = normalize_device_name_ftth(t);
                if let Some(n) = pn {
                    tree.set_text(n, Some(new));
                }
            }

            let mut has_ext = false;
            for f in tree.children(elem) {
                if tree.tag(f) != folder_tag.as_str() {
                    continue;
                }
                if let Some(fn_el) = tree.child(f, &name_tag) {
                    if tree
                        .text(fn_el)
                        .is_some_and(|t| t.trim().eq_ignore_ascii_case("EXT FDT"))
                    {
                        has_ext = true;
                        break;
                    }
                }
            }

            if !has_ext {
                let all_pms: Vec<NodeId> = tree
                    .children(elem)
                    .into_iter()
                    .filter(|c| tree.tag(*c) == pm_tag.as_str())
                    .collect();
                if all_pms.len() >= 2 {
                    for p in all_pms {
                        let p_name = tree
                            .child(p, &name_tag)
                            .and_then(|n| tree.text(n))
                            .map(str::trim)
                            .unwrap_or("");
                        if !H::placemark_matches_segment(p_name, segment_universe)
                            && H::has_existing_context(tree, p, ns)
                        {
                            mark_ext_fdt(tree, ns, p);
                        }
                    }
                }
            }
        }
    }

    let document_tag = H::q(ns, "Document");
    let point_tag = H::q(ns, "Point");
    let linestring_tag = H::q(ns, "LineString");
    for child in tree.children(elem) {
        let tag = tree.tag(child);
        if tag == folder_tag.as_str() {
            let name = tree
                .child(child, &name_tag)
                .and_then(|n| tree.text(n))
                .map(str::trim)
                .unwrap_or("")
                .to_string();
            path_folders.push(name);
            process_tree(tree, ns, child, path_folders, child, root, segment_universe, idx);
            path_folders.pop();
        } else if tag == pm_tag.as_str() {
            let name = tree
                .child(child, &name_tag)
                .and_then(|n| tree.text(n))
                .map(H::us)
                .unwrap_or("")
                .to_string();
            let is_point = tree.find_first_from(child, &point_tag).is_some();
            let is_line = tree.find_first_from(child, &linestring_tag).is_some();
            if !is_point && !is_line {
                continue;
            }
            let (orig_color, orig_icon) = resolve_original_style(tree, ns, child, idx);
            let description = H::placemark_description(tree, child, ns);
            let preset_name = get_preset_for_item(
                &name,
                path_folders,
                is_point,
                is_line,
                orig_color.as_deref(),
                orig_icon.as_deref(),
                &description,
            );
            if let Some(pn) = preset_name {
                crate::passes::style::apply_style(tree, child, ns, &pn, orig_icon.as_deref());
            }
        } else if tag == document_tag.as_str() {
            process_tree(tree, ns, child, path_folders, child, root, segment_universe, idx);
        }
    }
}

// ============================ pole routing ==============================

/// `_ext_like_name` (py:1274) — nama bare 'Ext'/'Existing'/… = pole MTI
/// existing; kecuali bila diikuti token HH/chamber (itu handhole).
pub fn ext_like_name(p_name: &str) -> bool {
    let t = p_name.trim().to_lowercase();
    if matches!(
        t.as_str(),
        "ext" | "existing" | "eks" | "exs" | "exsissing" | "eksisting" | "exisisting"
    ) {
        return true;
    }
    if let Some(caps) = ext_like_re().captures(&t) {
        let rest = caps[1].trim();
        let hh_chamber = rest.split_whitespace().any(|w| w == "hh")
            || rest.contains("handhole")
            || rest.contains("chamber")
            || hh_start_re().is_match(rest);
        return !hh_chamber;
    }
    false
}

/// `classify_pole_target` (py:1312-1494) — sumber tunggal klasifikasi
/// folder pole: kualifikasi pole → suffix dari preset → cabang keyword/
/// konteks. Mengembalikan nama folder tujuan atau None.
pub fn classify_pole_target(
    tree: &Tree,
    ns: &str,
    p: NodeId,
    idx: &StyleIdIndex,
) -> Option<String> {
    let folder_tag = H::q(ns, "Folder");
    let name_tag = H::q(ns, "name");
    let p_name = tree
        .child(p, &name_tag)
        .and_then(|n| tree.text(n))
        .map(|t| t.to_lowercase())
        .unwrap_or_default();
    let p_desc = H::placemark_description(tree, p, ns);
    let desc_is_ext = H::kw_hit(&p_desc, EXISTING_KW);

    // leluhur OLT/POP → OLT, bukan pole; nama perusahaan-bare tetap pole
    for anc in tree.ancestors(p) {
        if tree.tag(anc) == folder_tag.as_str() {
            let up = H::folder_name(tree, anc, ns).trim().to_uppercase();
            if up == "OLT" || up == "POP" {
                if bare_company_pole_name(&p_name) {
                    break;
                }
                return None;
            }
        }
    }

    // flag konteks folder (order irrelevant — semua di-OR)
    let mut in_existing = false;
    let mut is_in_review = false;
    let mut in_pole = false;
    for anc in tree.ancestors(p) {
        if tree.tag(anc) != folder_tag.as_str() {
            continue;
        }
        let txt = H::folder_name(tree, anc, ns).to_lowercase();
        if H::kw_hit(&txt, EXISTING_FOLDER_KW) {
            in_existing = true;
        }
        if txt.contains("review") {
            is_in_review = true;
        }
        if H::kw_hit(&txt, POLE_NAME_KW) || pole_num_re().is_match(&txt) {
            in_pole = true;
        }
    }

    // ctx_existing: OriginalFolderPath / description / leluhur folder
    let mut ctx_existing = false;
    if let Some(ofp) = H::get_original_folder_path(tree, p, ns) {
        ctx_existing = ctx_existing_re().is_match(&ofp.to_lowercase());
    }
    if !ctx_existing && ctx_existing_desc_re().is_match(&p_desc) {
        ctx_existing = true;
    }
    if !ctx_existing {
        for anc in tree.ancestors(p) {
            if tree.tag(anc) == folder_tag.as_str()
                && H::kw_hit(&H::folder_name(tree, anc, ns).to_lowercase(), EXISTING_FOLDER_KW)
            {
                ctx_existing = true;
                break;
            }
        }
    }

    let is_pole_node = in_pole
        || p_name.contains("penanda")
        || H::kw_hit(&p_name, POLE_NAME_KW)
        || H::kw_hit(&p_name, FMI_KW)
        || H::kw_hit(&p_name, TELKOM_KW)
        || H::kw_hit(&p_name, MTI_KW)
        || is_linknet_name(&p_name)
        || is_biznet_name(&p_name);

    let mut target: Option<String> = None;
    let mut suffix: Option<String> = None;
    if is_pole_node
        || ext_like_name(&p_name)
        || np_word_re().is_match(&p_name)
        || t7_inch_re().is_match(&p_name)
    {
        let (orig_c, orig_i) = resolve_original_style(tree, ns, p, idx);
        if let Some(t7m) = t7_inch_re().captures(&p_name) {
            return Some(format!("NEW POLE 7-{}", &t7m[1]));
        }
        let path_folders: Vec<String> = {
            let mut v: Vec<String> = tree
                .ancestors(p)
                .into_iter()
                .filter(|a| tree.tag(*a) == folder_tag.as_str())
                .map(|a| H::folder_name(tree, a, ns).to_string())
                .collect();
            v.reverse();
            v
        };
        let preset = get_preset_for_item(
            &p_name,
            &path_folders,
            true,
            false,
            orig_c.as_deref(),
            orig_i.as_deref(),
            &p_desc,
        );
        suffix = Some("7-4".to_string());
        if let Some(pr) = preset.as_ref() {
            if pr.starts_with("POLE") {
                if let Some(m) = pole_suffix_re().captures(pr) {
                    if &m[2] == "3" && !t7_inch_re().is_match(&p_name) {
                        suffix = Some(format!("{}-4", &m[1]));
                    } else {
                        suffix = Some(format!("{}-{}", &m[1], &m[2]));
                    }
                } else if pr.contains("ULIN") {
                    suffix = Some("ULIN 8-3".to_string());
                }
            }
        }
        let sfx = suffix.as_deref().unwrap_or("7-4");

        if p_name.contains("penanda") {
            target = Some(format!("NEW POLE {sfx}"));
        } else if H::kw_hit(&p_name, NEW_POLE_KW) {
            target = Some(format!("NEW POLE {sfx}"));
        } else if H::kw_hit(&p_name, TELKOM_KW)
            || H::kw_hit(&p_name, INDIHOME_KW)
            || is_linknet_name(&p_name)
            || is_biznet_name(&p_name)
            || H::kw_hit(&p_name, FMI_KW)
        {
            target = Some("EXISTING POLE PARTNER".to_string());
        } else if H::kw_hit(&p_name, PLN_KW) {
            target = Some("EXISTING POLE PLN 9-4".to_string());
        } else if ext_like_name(&p_name) {
            target = Some(format!("EXISTING POLE MTI {sfx}"));
        } else if t_ext_re().is_match(&p_name) || tiang_ext_re().is_match(&p_name) {
            target = Some(format!("EXISTING POLE MTI {sfx}"));
        } else if p_name.contains("t exs")
            || p_name.contains("pole exs")
            || p_name.contains("ploe exs")
            || pe_word_re().is_match(&p_name)
            || pole_ext_a_re().is_match(&p_name)
            || pole_ext_b_re().is_match(&p_name)
        {
            target = Some(format!("EXISTING POLE MTI {sfx}"));
        } else if p_name.starts_with("mti-")
            || p_name.contains("mti pole")
            || mti_word_re().is_match(&p_name)
        {
            if in_existing || desc_is_ext || H::kw_hit(&p_name, EXISTING_KW) {
                target = Some(format!("EXISTING POLE MTI {sfx}"));
            } else {
                target = Some(format!("NEW POLE {sfx}"));
            }
        } else {
            let mut seen_pole_folder = false;
            let mut seen_ext_folder = false;
            'anc: for anc in tree.ancestors(p) {
                if tree.tag(anc) != folder_tag.as_str() {
                    continue;
                }
                let f_name = H::folder_name(tree, anc, ns).to_lowercase();
                if H::kw_hit(&f_name, PLN_KW) {
                    target = Some("EXISTING POLE PLN 9-4".to_string());
                    break 'anc;
                }
                if H::kw_hit(&f_name, TELKOM_KW)
                    || H::kw_hit(&f_name, INDIHOME_KW)
                    || H::kw_hit(&f_name, LINKNET_KW)
                    || H::kw_hit(&f_name, BIZNET_KW)
                    || H::kw_hit(&f_name, FMI_KW)
                {
                    target = Some("EXISTING POLE PARTNER".to_string());
                    break 'anc;
                }
                if H::kw_hit(&f_name, POLE_NAME_KW) && H::kw_hit(&f_name, EXISTING_FOLDER_KW) {
                    target = Some(format!("EXISTING POLE MTI {sfx}"));
                    break 'anc;
                }
                if H::kw_hit(&f_name, POLE_NAME_KW) {
                    seen_pole_folder = true;
                }
                if H::kw_hit(&f_name, EXISTING_FOLDER_KW) {
                    seen_ext_folder = true;
                }
            }
            if target.is_none() && seen_pole_folder && seen_ext_folder {
                target = Some(format!("EXISTING POLE MTI {sfx}"));
            }
        }
    }

    if target.is_none() && suffix.is_some() {
        let sfx = suffix.as_deref().unwrap_or("7-4");
        if ctx_existing && (is_in_review || in_pole) {
            target = Some(format!("EXISTING POLE MTI {sfx}"));
        } else if (is_in_review || in_pole)
            && (np_word_re().is_match(&p_name)
                || p_name.contains("new pole")
                || p_name.contains("tiang")
                || p_name.contains("pole")
                || p_name.contains("ploe")
                || in_pole)
        {
            target = Some(format!("NEW POLE {sfx}"));
        }
    }
    target
}
