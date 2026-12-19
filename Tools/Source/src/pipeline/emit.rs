use std::sync::LazyLock;

use regex::Regex;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::pipeline::s2::{L_CLUSTER, L_FEEDER, L_SUBFEEDER};
use crate::span_index::{SpanIndex, collect_pm_raw_spans, document_region, inner_range, unescape_xml};
use crate::xml_dom::{XmlNode, push_escaped_text};

static RE_NAME_TEXT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)<name>(.*?)</name>").unwrap());
static RE_GEOMETRY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"<(?:Point|LineString|Polygon|gx:Track|Track|Model)[ >]").unwrap()
});
static RE_STYLE_URL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)<styleUrl>.*?</styleUrl>").unwrap());

// REVIEW sengaja tidak termasuk: item recovery kini masuk asset class normal,
// jadi folder REVIEW kosong dari S1 tidak perlu dipertahankan.
const LEVEL_CANON: &[&str] = &[L_CLUSTER, L_FEEDER, L_SUBFEEDER];
const BODY_START: &[&str] = &["open", "Folder", "Placemark", "MultiGeometry"];
const STRAY_KEPT: &[&str] = &[
    "Style",
    "StyleMap",
    "gx:CascadingStyle",
    "description",
    "LookAt",
    "TimeSpan",
    "Schema",
    "ExtendedData",
    "Region",
    "ScreenOverlay",
];

#[inline]
fn esc_str(v: &str) -> String {
    let mut s = String::with_capacity(v.len());
    push_escaped_text(&mut s, v);
    s
}

fn raw_first_name(x: &str, s: usize, e: usize) -> Option<String> {
    RE_NAME_TEXT
        .captures(&x[s..e])
        .map(|c| unescape_xml(&c[1]))
}

struct ItemTail<'a> {
    nm: &'a str,
    s: usize,
    e: usize,
    tail: &'a str,
}

fn item_tails<'a>(idx: &'a SpanIndex<'a>, start: usize, end: usize) -> Vec<ItemTail<'a>> {
    let spans = idx.children(start, end);
    let mut out = Vec::with_capacity(spans.len());
    for (i, sp) in spans.iter().enumerate() {
        let nxt = if i + 1 < spans.len() {
            spans[i + 1].start
        } else {
            end
        };
        out.push(ItemTail {
            nm: sp.name(idx.text),
            s: sp.start,
            e: sp.end,
            tail: &idx.text[sp.end..nxt],
        });
    }
    out
}

fn pm_provenance_bytes(el: &XmlNode) -> String {
    let Some(ed) = el.child("ExtendedData") else {
        return String::new();
    };
    let mut out = String::new();
    for ch in &ed.children {
        if ch.local == "Data"
            && let Some(dname) = ch.attr("name")
            && dname.starts_with("Original")
        {
            let v = ch
                .child("value")
                .and_then(|val| val.text.as_deref())
                .unwrap_or("");
            if v.is_empty() {
                out.push_str(&format!("<Data name=\"{dname}\"><value/></Data>"));
            } else {
                out.push_str(&format!(
                    "<Data name=\"{dname}\"><value>{}</value></Data>",
                    esc_str(v)
                ));
            }
        }
    }
    out
}

fn style_bytes(style_el: &XmlNode) -> String {
    let mut out = String::from("<Style>");
    for ch in &style_el.children {
        if ch.local == "LineStyle" {
            let c = ch.child_text("color").unwrap_or("");
            let w = ch.child_text("width").unwrap_or("");
            out.push_str(&format!(
                "<LineStyle><color>{}</color><width>{}</width></LineStyle>",
                esc_str(c),
                esc_str(w)
            ));
        } else if ch.local == "IconStyle" {
            let col = ch.child_text("color").unwrap_or("");
            let sc = ch.child_text("scale").unwrap_or("");
            let href = ch
                .child("Icon")
                .and_then(|ic| ic.child_text("href"))
                .unwrap_or("");
            out.push_str("<IconStyle><color>");
            out.push_str(&esc_str(col));
            out.push_str("</color>");
            if !sc.is_empty() {
                out.push_str("<scale>");
                out.push_str(&esc_str(sc));
                out.push_str("</scale>");
            }
            out.push_str("<Icon><href>");
            out.push_str(&esc_str(href));
            out.push_str("</href></Icon></IconStyle>");
        }
    }
    out.push_str("</Style>");
    out
}

fn fallback_pm_bytes(el: &XmlNode) -> String {
    let mut out = String::from("<Placemark>");
    for ch in &el.children {
        if matches!(
            ch.local.as_str(),
            "name" | "styleUrl" | "Point" | "LineString" | "Polygon" | "ExtendedData" | "TimeStamp" | "description" | "gx:TimeStamp"
        ) {
            out.push('<');
            out.push_str(&ch.raw_tag);
            out.push('>');
            out.push_str(&esc_str(ch.text.as_deref().unwrap_or("")));
            out.push_str("</");
            out.push_str(&ch.raw_tag);
            out.push('>');
        }
    }
    out.push_str("</Placemark>");
    out
}

fn pm_bytes(el: &XmlNode, stage: &str, pm_raw: &[&str]) -> String {
    let mut src = el
        .pmidx
        .and_then(|idx| pm_raw.get(idx).copied())
        .map(|s| s.to_string())
        .unwrap_or_else(|| fallback_pm_bytes(el));
    if stage == "S2" {
        return src;
    }

    let prov = pm_provenance_bytes(el);
    if !prov.is_empty() {
        if let Some(k) = src.rfind("</ExtendedData>") {
            src.insert_str(k, &prov);
        } else if let Some(gm) = RE_GEOMETRY.find(&src) {
            let gpos = gm.start();
            let blk = format!("<ExtendedData>{prov}</ExtendedData>");
            src.insert_str(gpos, &blk);
        } else {
            src.push_str(&format!("<ExtendedData>{prov}</ExtendedData>"));
        }
    }
    if stage == "S3" {
        return src;
    }

    // S4: bila tahap tidying mengubah nama item (mis. `S01` -> `S01-24C`),
    // name dari tree harus menimpa name mentah S1.
    let tree_name = el.child_text("name").unwrap_or("");
    if !tree_name.is_empty()
        && RE_NAME_TEXT
            .captures(&src)
            .and_then(|m| m.get(1))
            .map(|m| unescape_xml(m.as_str()) != tree_name)
            .unwrap_or(false)
    {
        if let Some(m) = RE_NAME_TEXT.captures(&src).and_then(|c| c.get(0)) {
            src.replace_range(
                m.start()..m.end(),
                &format!("<name>{}</name>", esc_str(tree_name)),
            );
        }
    }

    // S4
    let geo_idx = el.children.iter().position(|c| {
        matches!(
            c.local.as_str(),
            "Point" | "LineString" | "Polygon" | "Track" | "Model" | "MultiGeometry"
        )
    });
    let sty = geo_idx.and_then(|gi| {
        if gi > 0 && el.children[gi - 1].local == "Style" {
            Some(&el.children[gi - 1])
        } else {
            None
        }
    });
    let Some(sty) = sty else {
        return src;
    };

    if let Some(su) = RE_STYLE_URL.find(&src) {
        src = format!("{}{}", &src[..su.start()], &src[su.end()..]);
    }
    let sb = style_bytes(sty);
    if let Some(gm) = RE_GEOMETRY.find(&src) {
        src.insert_str(gm.start(), &sb);
    }
    src
}

fn folder_bytes(el: &XmlNode, stage: &str, pm_raw: &[&str], out: &mut String) {
    out.push_str("<Folder>");
    if let Some(n) = el.child_text("name") {
        out.push_str("<name>");
        out.push_str(&esc_str(n));
        out.push_str("</name>");
    }
    for ch in &el.children {
        if ch.local == "Folder" {
            folder_bytes(ch, stage, pm_raw, out);
        } else if ch.local == "Placemark" {
            out.push_str(&pm_bytes(ch, stage, pm_raw));
        }
    }
    out.push_str("</Folder>");
}

fn shell_bytes(
    s1_raw: &str,
    idx: &SpanIndex<'_>,
    shell_s: usize,
    shell_e: usize,
    tree_shell: Option<&XmlNode>,
    stage: &str,
    pm_raw: &[&str],
    out: &mut String,
) {
    let gt = s1_raw[shell_s..shell_e].find('>').map(|p| shell_s + p + 1).unwrap_or(shell_s);
    let inner_end = s1_raw[shell_s..shell_e]
        .rfind("</Folder>")
        .map(|p| shell_s + p)
        .unwrap_or(shell_e);
    out.push_str(&s1_raw[shell_s..gt]);
    let children = item_tails(idx, gt, inner_end);
    let mut pending = if let Some(first) = children.first() {
        s1_raw[gt..first.s].to_string()
    } else {
        s1_raw[gt..inner_end].to_string()
    };
    for it in children {
        if it.nm == "Folder" || it.nm == "Placemark" {
            pending.push_str(it.tail);
        } else {
            out.push_str(&pending);
            out.push_str(&s1_raw[it.s..it.e]);
            pending = it.tail.to_string();
        }
    }
    out.push_str(&pending);
    if let Some(sh) = tree_shell {
        for ch in &sh.children {
            if ch.local == "Folder" {
                folder_bytes(ch, stage, pm_raw, out);
            } else if ch.local == "Placemark" {
                out.push_str(&pm_bytes(ch, stage, pm_raw));
            }
        }
    }
    out.push_str("</Folder>");
}

fn keep_folder_bytes(
    s1_raw: &str,
    idx: &SpanIndex<'_>,
    s: usize,
    e: usize,
    out: &mut String,
) {
    let gt = s1_raw[s..e].find('>').map(|p| s + p + 1).unwrap_or(s);
    let inner_end = s1_raw[s..e]
        .rfind("</Folder>")
        .map(|p| s + p)
        .unwrap_or(e);
    out.push_str(&s1_raw[s..gt]);
    let children = item_tails(idx, gt, inner_end);
    let mut pending = if let Some(first) = children.first() {
        s1_raw[gt..first.s].to_string()
    } else {
        s1_raw[gt..inner_end].to_string()
    };
    let mut end_blocks = Vec::new();
    for it in children {
        if it.nm == "Folder" {
            out.push_str(&pending);
            keep_folder_bytes(s1_raw, idx, it.s, it.e, out);
            pending = it.tail.to_string();
        } else if it.nm == "Placemark" {
            pending.push_str(it.tail);
            end_blocks.push(&s1_raw[it.s..it.e]);
        } else {
            out.push_str(&pending);
            out.push_str(&s1_raw[it.s..it.e]);
            pending = it.tail.to_string();
        }
    }
    out.push_str(&pending);
    for blk in end_blocks {
        out.push_str(blk);
    }
    out.push_str("</Folder>");
}

/// Serialize a built S2/S3/S4 root into byte-faithful `doc.kml`.
pub fn emit_doc_kml(s1_raw: &str, root: &XmlNode, project: &str, stage: &str) -> String {
    emit_doc_kml_fast(s1_raw, "", 0, root, project, stage)
}

/// Fast S2/S3/S4 `doc.kml` serializer that operates only on the project's body KML slice and
/// splices the shared `<Style>`/`<StyleMap>` block once at `styles_insert_pos`.
pub fn emit_doc_kml_fast(
    s1_body_raw: &str,
    shared_styles_decls: &str,
    styles_insert_pos: usize,
    root: &XmlNode,
    _project: &str,
    stage: &str,
) -> String {

    let idx = SpanIndex::build(s1_body_raw);
    let (ds, de) = document_region(s1_body_raw).unwrap_or((0, s1_body_raw.len()));
    let pm_spans = collect_pm_raw_spans(&idx, ds, de);
    let pm_raw: Vec<&str> = pm_spans.into_iter().map(|(s, e)| &s1_body_raw[s..e]).collect();

    let items = item_tails(&idx, ds, de);
    let mut hdr_end = de;
    for it in &items {
        if BODY_START.contains(&it.nm) {
            hdr_end = it.s;
            break;
        }
    }

    let body: Vec<&ItemTail> = items.iter().filter(|it| it.s >= hdr_end).collect();
    let top_folders: Vec<(usize, usize)> = body
        .iter()
        .filter(|it| it.nm == "Folder")
        .map(|it| (it.s, it.e))
        .collect();
    let singleton = top_folders.len() == 1;
    // Kalau satu-satunya folder S1 bernama REVIEW, jangan pakai sebagai shell:
    // nanti seluruh output terbungkus REVIEW walaupun isinya sudah recovery.
    let shell = if singleton {
        let (s, e) = top_folders[0];
        let nm = raw_first_name(s1_body_raw, s, e).unwrap_or_default();
        if nm.to_ascii_uppercase().contains("REVIEW") {
            None
        } else {
            Some((s, e))
        }
    } else {
        None
    };

    let mut canon_kept: FxHashSet<String> = FxHashSet::default();
    if !singleton {
        for it in &body {
            if it.nm == "Folder"
                && let Some(nmn) = raw_first_name(s1_body_raw, it.s, it.e)
                && LEVEL_CANON.contains(&nmn.as_str())
            {
                canon_kept.insert(nmn);
            }
        }
    }

    let doc = root.document().unwrap_or(root);
    let tree_doc_folders: FxHashMap<&str, &XmlNode> = doc
        .children
        .iter()
        .filter(|c| c.local == "Folder")
        .map(|c| (c.folder_name(), c))
        .collect();

    let mut out = String::with_capacity(s1_body_raw.len() + shared_styles_decls.len() + 65536);
    if !shared_styles_decls.is_empty() && hdr_end >= styles_insert_pos {
        out.push_str(&s1_body_raw[..styles_insert_pos]);
        out.push_str(shared_styles_decls);
        out.push_str(&s1_body_raw[styles_insert_pos..hdr_end]);
    } else {
        out.push_str(&s1_body_raw[..hdr_end]);
    }
    let mut pending = if let Some(first) = body.first() {
        s1_body_raw[hdr_end..first.s].to_string()
    } else {
        s1_body_raw[hdr_end..de].to_string()
    };

    if stage == "S3" || stage == "S4" {
        for it in &body {
            if it.nm == "Folder" {
                pending.push_str(it.tail);
            } else if it.nm == "open" || it.nm == "atom:link" || STRAY_KEPT.contains(&it.nm) {
                out.push_str(&pending);
                out.push_str(&s1_body_raw[it.s..it.e]);
                pending = it.tail.to_string();
            } else {
                pending.push_str(it.tail);
            }
        }
        out.push_str(&pending);

        if let Some((sh_s, sh_e)) = shell {
            let sh_name = raw_first_name(s1_body_raw, sh_s, sh_e).unwrap_or_default();
            let tsh = tree_doc_folders.get(sh_name.as_str()).copied();
            shell_bytes(s1_body_raw, &idx, sh_s, sh_e, tsh, stage, &pm_raw, &mut out);
        } else {
            for c in &doc.children {
                if c.local == "Folder" {
                    folder_bytes(c, stage, &pm_raw, &mut out);
                }
            }
        }
        out.push_str("</Document></kml>");
        let _ = inner_range;
        return out;
    }

    // S2
    for it in &body {
        if it.nm == "Folder"
            && let Some((sh_s, sh_e)) = shell
            && (it.s, it.e) == (sh_s, sh_e)
        {
            out.push_str(&pending);
            let sh_name = raw_first_name(s1_body_raw, sh_s, sh_e).unwrap_or_default();
            let tsh = tree_doc_folders.get(sh_name.as_str()).copied();
            shell_bytes(s1_body_raw, &idx, sh_s, sh_e, tsh, stage, &pm_raw, &mut out);
            pending = it.tail.to_string();
        } else if it.nm == "open" || it.nm == "atom:link" || STRAY_KEPT.contains(&it.nm) {
            out.push_str(&pending);
            out.push_str(&s1_body_raw[it.s..it.e]);
            pending = it.tail.to_string();
        } else if it.nm == "Folder" && !singleton {
            if let Some(nmn) = raw_first_name(s1_body_raw, it.s, it.e)
                && canon_kept.contains(&nmn)
            {
                out.push_str(&pending);
                keep_folder_bytes(s1_body_raw, &idx, it.s, it.e, &mut out);
                pending = it.tail.to_string();
            } else {
                pending.push_str(it.tail);
            }
        } else {
            pending.push_str(it.tail);
        }
    }
    out.push_str(&pending);

    for c in &doc.children {
        if c.local != "Folder" {
            continue;
        }
        let nm = c.folder_name();
        if !singleton && canon_kept.contains(nm) {
            continue;
        }
        if singleton {
            continue;
        }
        folder_bytes(c, stage, &pm_raw, &mut out);
    }
    out.push_str("</Document></kml>");
    out
}
