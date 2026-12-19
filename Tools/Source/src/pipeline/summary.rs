use std::sync::LazyLock;

use regex::Regex;
use rustc_hash::{FxHashMap, FxHashSet};
use serde::{Deserialize, Serialize};

use crate::xml_dom::{XmlNode, serialize_node};

static RE_SPACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProjectSummary {
    pub markers: usize,
    pub matched: usize,
    pub icons_changed: usize,
    pub styles_changed: usize,
    pub names_changed: usize,
    pub folders_changed: usize,
    pub review: usize,
    pub unmatched: usize,
    pub added: usize,
    #[serde(default)]
    pub project: String,
}

fn pm_coords(pm: &XmlNode) -> String {
    let mut out = Vec::new();
    let mut stack = vec![pm];
    while let Some(el) = stack.pop() {
        if matches!(el.local.as_str(), "Point" | "LineString" | "LinearRing")
            && let Some(c) = el.child_text("coordinates")
        {
            out.push(RE_SPACE.replace_all(c.trim(), " ").into_owned());
        }
        for c in el.children.iter().rev() {
            stack.push(c);
        }
    }
    out.join("|")
}

#[inline]
fn pm_name(pm: &XmlNode) -> &str {
    pm.child_text("name").unwrap_or("")
}

fn pm_style_key(pm: &XmlNode) -> String {
    let url = pm.child_text("styleUrl").unwrap_or("");
    let sty_str = if let Some(sty) = pm.child("Style") {
        let mut s = String::new();
        serialize_node(&mut s, sty, true);
        s
    } else {
        String::new()
    };
    format!("{url}::{sty_str}")
}

fn pm_has_icon(pm: &XmlNode) -> bool {
    let Some(sty) = pm.child("Style") else {
        return false;
    };
    fn find_icon(el: &XmlNode) -> bool {
        if el.local == "Icon" {
            return true;
        }
        el.children.iter().any(find_icon)
    }
    find_icon(sty)
}

fn collect_pms_with_path<'a>(
    node: &'a XmlNode,
    path: &mut Vec<String>,
    out: &mut Vec<(&'a XmlNode, Vec<String>)>,
) {
    for c in &node.children {
        if c.local == "Placemark" {
            out.push((c, path.clone()));
        } else if c.local == "Folder" {
            let fname = c.child_text("name").unwrap_or("").trim().to_string();
            path.push(fname);
            collect_pms_with_path(c, path, out);
            path.pop();
        } else {
            collect_pms_with_path(c, path, out);
        }
    }
}

fn is_in_review_folder(path: &[String]) -> bool {
    path.iter().any(|seg| {
        let u = seg.trim().to_ascii_uppercase();
        u == "REVIEW" || u.starts_with("REVIEW_") || u.starts_with("REVIEW ") || u.contains("REVIEW")
    })
}

/// Compare S1 pristine tree against S4 tree matching `repo_pipeline.py::change_summary`.
pub fn change_summary(s1_root: &XmlNode, s4_root: &XmlNode, project: &str) -> ProjectSummary {
    let mut s1_pms = Vec::new();
    let mut path_buf = Vec::new();
    collect_pms_with_path(s1_root, &mut path_buf, &mut s1_pms);

    let mut s4_pms = Vec::new();
    path_buf.clear();
    collect_pms_with_path(s4_root, &mut path_buf, &mut s4_pms);

    let mut s4_idx: FxHashMap<String, Vec<(usize, &XmlNode, &[String])>> = FxHashMap::default();
    for (uid, (pm, fpath)) in s4_pms.iter().enumerate() {
        s4_idx
            .entry(pm_coords(pm))
            .or_default()
            .push((uid, *pm, fpath.as_slice()));
    }

    let mut s4_seen: FxHashSet<usize> = FxHashSet::default();
    let mut markers = 0usize;
    let mut matched = 0usize;
    let mut icons_changed = 0usize;
    let mut styles_changed = 0usize;
    let mut names_changed = 0usize;
    let mut folders_changed = 0usize;
    let mut unmatched = 0usize;

    for (pm, path1) in &s1_pms {
        markers += 1;
        let fp = pm_coords(pm);
        let name1 = pm_name(pm);
        let cands = s4_idx.get(&fp);
        let mut found: Option<(usize, &XmlNode, &[String])> = None;
        if let Some(list) = cands {
            for &(uid, c, p4) in list {
                if !s4_seen.contains(&uid) && pm_name(c) == name1 {
                    found = Some((uid, c, p4));
                    break;
                }
            }
            if found.is_none() {
                for &(uid, c, p4) in list {
                    if !s4_seen.contains(&uid) {
                        found = Some((uid, c, p4));
                        break;
                    }
                }
            }
        }
        let Some((uid, m, path4)) = found else {
            unmatched += 1;
            continue;
        };
        s4_seen.insert(uid);
        matched += 1;
        if name1 != pm_name(m) {
            names_changed += 1;
        }
        if path1.as_slice() != path4 {
            folders_changed += 1;
        }
        let sty1 = pm_style_key(pm);
        let sty4 = pm_style_key(m);
        if sty1 != sty4 {
            styles_changed += 1;
            if pm_has_icon(m) {
                icons_changed += 1;
            }
        }
    }

    let review = s4_pms
        .iter()
        .filter(|(_, fpath)| is_in_review_folder(fpath))
        .count();

    let added = s4_pms
        .len()
        .saturating_sub(matched)
        .saturating_sub(unmatched);

    ProjectSummary {
        markers,
        matched,
        icons_changed,
        styles_changed,
        names_changed,
        folders_changed,
        review,
        unmatched,
        added,
        project: project.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xml_dom::parse_xml;

    #[test]
    fn test_change_summary_counts_review_and_folders() {
        let s1 = parse_xml(
            r#"<kml><Document><Folder><name>RAW</name>
                <Placemark><name>P1</name><Point><coordinates>106.7,-6.2,0</coordinates></Point></Placemark>
                <Placemark><name>P2</name><Point><coordinates>106.8,-6.3,0</coordinates></Point></Placemark>
            </Folder></Document></kml>"#,
        )
        .unwrap();
        let s4 = parse_xml(
            r#"<kml><Document>
                <Folder><name>CLUSTER</name>
                    <Placemark><name>P1</name><Point><coordinates>106.7,-6.2,0</coordinates></Point></Placemark>
                </Folder>
                <Folder><name>REVIEW</name><Folder><name>REVIEW_UNCLASSIFIED</name>
                    <Placemark><name>P2</name><Point><coordinates>106.8,-6.3,0</coordinates></Point></Placemark>
                </Folder></Folder>
            </Document></kml>"#,
        )
        .unwrap();
        let sum = change_summary(&s1, &s4, "TEST-PROJ");
        assert_eq!(sum.markers, 2);
        assert_eq!(sum.matched, 2);
        assert_eq!(sum.folders_changed, 2);
        assert_eq!(sum.review, 1);
    }
}
