// Pass optimizer — port group relocate_a (rentang baris Python ~1208-3446).

use crate::helpers as H;
use crate::kml::model::{NodeId, Tree};
use crate::passes::classify;
use crate::passes::relocate_b;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

fn ra_find_folder_upper(tree: &Tree, ns: &str, upper: &str) -> Option<NodeId> {
    let folder_tag = H::q(ns, "Folder");
    tree.findall(&folder_tag)
        .into_iter()
        .find(|&f| H::folder_name(tree, f, ns).to_uppercase() == upper)
}

fn ra_create_folder(tree: &mut Tree, parent: NodeId, ns: &str, title: &str) -> NodeId {
    let nf = tree.create(H::q(ns, "Folder"));
    tree.append_child(parent, nf);
    let nm = tree.create(H::q(ns, "name"));
    tree.append_child(nf, nm);
    tree.set_text(nm, Some(title.to_string()));
    nf
}

/// `seed_feeder_route_from_review` (py:1208) — bila file belum punya line
/// berjangkar di LINE/FEEDER, selamatkan kabel REVIEW ke FEEDER > CABLE.
pub fn seed_feeder_route_from_review(tree: &mut Tree, ns: &str) {
    let pm_tag = H::q(ns, "Placemark");
    let ls_tag = H::q(ns, "LineString");
    let folder_tag = H::q(ns, "Folder");
    let name_tag = H::q(ns, "name");
    let doc_tag = H::q(ns, "Document");

    let mut anchored = false;
    let mut stranded_lines: Vec<NodeId> = Vec::new();
    for p in tree.findall(&pm_tag) {
        if tree.find_first_from(p, &ls_tag).is_none() {
            continue;
        }
        let mut state = 0u8;
        for anc in tree.ancestors(p) {
            if tree.tag(anc) == folder_tag.as_str() {
                if let Some(fn_el) = tree.child(anc, &name_tag) {
                    if let Some(txt) = tree.text(fn_el) {
                        if !txt.is_empty() {
                            let fu = txt.to_uppercase();
                            if fu.contains("LINE") || fu.contains("FEEDER") {
                                state = 1;
                                break;
                            }
                            if fu.contains("REVIEW") {
                                state = 2;
                                break;
                            }
                        }
                    }
                }
            }
        }
        if state == 1 {
            anchored = true;
        } else if state == 2 {
            stranded_lines.push(p);
        }
    }

    if anchored || stranded_lines.is_empty() {
        return;
    }

    let doc_node = tree.find_first_from(tree.root, &doc_tag).unwrap_or(tree.root);
    let Some(target_feeder) = H::find_feeder_folder(tree, ns, doc_node) else {
        return;
    };
    let cable_folder = H::get_or_create_subfolder(tree, target_feeder, ns, "CABLE");

    // Resolve original styles before apply_style mutates placemark nodes.
    let style_idx = classify::StyleIdIndex::build(tree, tree.root);
    let path_folders = vec!["FEEDER".to_string(), "CABLE".to_string()];
    let mut actions: Vec<(NodeId, Option<String>, Option<String>)> =
        Vec::with_capacity(stranded_lines.len());
    for &p in &stranded_lines {
        let name = H::placemark_name(tree, p, ns)
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        let (orig_color, orig_icon) = classify::resolve_original_style(tree, ns, p, &style_idx);
        let preset = classify::get_preset_for_item(
            &name,
            &path_folders,
            false,
            true,
            orig_color.as_deref(),
            orig_icon.as_deref(),
            "",
        );
        actions.push((p, orig_icon, preset));
    }
    for (p, orig_icon, preset) in actions {
        tree.append_child(cable_folder, p);
        let preset_name = preset.as_deref().unwrap_or("CABLE ADSS 144 CORE");
        crate::passes::style::apply_style(tree, p, ns, preset_name, orig_icon.as_deref());
    }
}

/// `relocate_housecounts` (py:1769) — placemark housecount (marker pada
/// ExtendedData OriginalFolderPath/StyleUrl/ItemName, atau nama folder
/// leluhur) dipindah ke HP COVER di LINE terdekat + preset HOMEPASS COVER;
/// folder housecount/mapstrain di-drop bottom-up.
pub fn relocate_housecounts(tree: &mut Tree, ns: &str) -> usize {
    let pm_tag = H::q(ns, "Placemark");
    let folder_tag = H::q(ns, "Folder");
    let name_tag = H::q(ns, "name");
    let point_tag = H::q(ns, "Point");
    let coords_tag = H::q(ns, "coordinates");
    let ed_tag = H::q(ns, "ExtendedData");
    let data_tag = H::q(ns, "Data");
    let value_tag = H::q(ns, "value");
    let linestring_tag = H::q(ns, "LineString");

    let lines = relocate_b::line_index(tree, ns);

    let hc_kw = |s: &str| {
        let c = s.replace(' ', "").to_lowercase();
        c.contains("housecount")
            || c.contains("homecount")
            || c.contains("mapstrain")
            || c.contains("strainmap")
    };

    let mut hcs: Vec<NodeId> = Vec::new();
    for p in tree.findall_from(tree.root, &pm_tag) {
        if tree.find_first_from(p, &linestring_tag).is_some() {
            continue;
        }
        let mut is_hc = false;
        'prov: {
            let Some(ed) = tree.child(p, &ed_tag) else {
                break 'prov;
            };
            for d in tree.children(ed) {
                if tree.tag(d) != data_tag.as_str() {
                    continue;
                }
                let nm = tree.get(d, "name").unwrap_or("");
                let prov = nm == "OriginalFolderPath"
                    || nm == "OriginalStyleUrl"
                    || nm == "OriginalItemName";
                if !prov {
                    continue;
                }
                if let Some(v) = tree.child(d, &value_tag) {
                    if let Some(t) = tree.text(v) {
                        if hc_kw(t) {
                            is_hc = true;
                            break 'prov;
                        }
                    }
                }
            }
        }
        if !is_hc {
            let mut curr = Some(p);
            while let Some(c) = curr {
                let cname = tree
                    .child(c, &name_tag)
                    .and_then(|n| tree.text(n))
                    .unwrap_or("");
                if hc_kw(cname) {
                    is_hc = true;
                    break;
                }
                curr = tree.parent_of(c);
            }
        }
        if is_hc {
            hcs.push(p);
        }
    }

    let mut relocated = 0usize;
    for p in hcs {
        if !tree.is_alive(p) {
            continue;
        }
        let Some(pt) = tree.find_first_from(p, &point_tag) else {
            continue;
        };
        let Some(ct) = tree.child(pt, &coords_tag) else {
            continue;
        };
        let Some(txt) = tree.text(ct) else {
            continue;
        };
        let pts = H::parse_coords(txt);
        if pts.is_empty() {
            continue;
        }
        let Some(best) = relocate_b::nearest_line_folder(&lines, pts[0].0, pts[0].1) else {
            continue;
        };
        // subfolder HP COVER di best folder
        let mut target = None;
        for f_node in tree.findall_from(best, &folder_tag) {
            if H::folder_name(tree, f_node, ns).trim().to_uppercase() == "HP COVER" {
                target = Some(f_node);
                break;
            }
        }
        let target = match target {
            Some(t) => t,
            None => {
                let nf = tree.create(folder_tag.clone());
                tree.append_child(best, nf);
                let nm = tree.create(name_tag.clone());
                tree.append_child(nf, nm);
                tree.set_text(nm, Some("HP COVER".into()));
                nf
            }
        };
        tree.append_child(target, p);
        crate::passes::style::apply_style(tree, p, ns, "HOMEPASS COVER", None);
        relocated += 1;
    }

    // bottom-up: folder housecount/mapstrain di-drop
    for f in tree
        .findall_from(tree.root, &folder_tag)
        .into_iter()
        .rev()
    {
        let nm = tree
            .child(f, &name_tag)
            .and_then(|n| tree.text(n))
            .unwrap_or("");
        if hc_kw(nm) {
            H::drop_subtree(tree, f);
        }
    }
    relocated
}

fn ra_line_name_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)^LINE [A-Z](?: FDT \d+)?$").unwrap())
}

fn ra_seg_mark_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)(?:^|-)S(\d{2})(?:-|$)").unwrap())
}

fn ra_mapstrain_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)\b(?:MAPSTRAIN|HOUSE\s*COUNT)\b").unwrap())
}

fn ra_orig_seg_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)^\s*S([0-9]{1,2})(?:\s|$)").unwrap())
}

fn ra_hp_count_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)^D\d{2}-S\d{2}-\d{2,4}$").unwrap())
}

fn ra_core_cable_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?:-|\b)0?(288|144|96|72|48|36|24|12)(?:c|core)?\b").unwrap())
}

fn ra_point_in_ring(point: (f64, f64), ring: &[(f64, f64)]) -> Option<bool> {
    if ring.len() < 4 || ring[0] != ring[ring.len() - 1] {
        return None;
    }
    let (x, y) = point;
    let mut inside = false;
    for w in ring.windows(2) {
        let (x1, y1) = w[0];
        let (x2, y2) = w[1];
        if H::dist_point_to_segment(x, y, x1, y1, x2, y2) <= 1e-10 {
            return None;
        }
        if (y1 > y) != (y2 > y) && x < (x2 - x1) * (y - y1) / (y2 - y1) + x1 {
            inside = !inside;
        }
    }
    Some(inside)
}

/// `route_proven_homepass` (py:1863) — HP berikon homegardenbusiness yang
/// terkurung poligon MAPSTRAIN/HOUSECOUNT bersegmen tunggal dipindah ke HP COVER.
pub fn route_proven_homepass(tree: &mut Tree, ns: &str) -> usize {
    let folder_tag = H::q(ns, "Folder");
    let pm_tag = H::q(ns, "Placemark");
    let name_tag = H::q(ns, "name");
    let poly_tag = H::q(ns, "Polygon");
    let outer_tag = H::q(ns, "outerBoundaryIs");
    let inner_tag = H::q(ns, "innerBoundaryIs");
    let lr_tag = H::q(ns, "LinearRing");
    let coords_tag = H::q(ns, "coordinates");
    let point_tag = H::q(ns, "Point");
    let ed_tag = H::q(ns, "ExtendedData");
    let data_tag = H::q(ns, "Data");
    let value_tag = H::q(ns, "value");

    let mut moved = 0usize;
    let clusters: Vec<NodeId> = tree
        .iter_tag(&folder_tag)
        .into_iter()
        .filter(|&f| H::folder_name(tree, f, ns).to_uppercase() == "CLUSTER")
        .collect();

    for cluster in clusters {
        if !tree.is_alive(cluster) {
            continue;
        }
        let mut by_segment: HashMap<String, Vec<NodeId>> = HashMap::new();
        for line in tree.children(cluster) {
            if tree.tag(line) != folder_tag.as_str() {
                continue;
            }
            if !ra_line_name_re().is_match(H::folder_name(tree, line, ns)) {
                continue;
            }
            let mut codes: HashSet<String> = HashSet::new();
            for pm in tree.findall_from(line, &pm_tag) {
                let txt = tree
                    .child(pm, &name_tag)
                    .and_then(|n| tree.text(n))
                    .unwrap_or("");
                for m in ra_seg_mark_re().captures_iter(txt) {
                    if let Some(g) = m.get(1) {
                        codes.insert(g.as_str().to_string());
                    }
                }
            }
            if codes.len() == 1 {
                if let Some(code) = codes.into_iter().next() {
                    by_segment.entry(code).or_default().push(line);
                }
            }
        }

        let mut boundaries: Vec<(NodeId, Vec<(f64, f64)>, Vec<Vec<(f64, f64)>>)> = Vec::new();
        for pm in tree.findall_from(cluster, &pm_tag) {
            let original_path = H::get_original_folder_path(tree, pm, ns).unwrap_or_default();
            if !ra_mapstrain_re().is_match(&original_path) {
                continue;
            }
            let mut codes: Vec<u32> = Vec::new();
            for part in original_path.split('/') {
                if let Some(c) = ra_orig_seg_re().captures(part) {
                    if let Some(m) = c.get(1) {
                        if let Ok(num) = m.as_str().parse::<u32>() {
                            codes.push(num);
                        }
                    }
                }
            }
            if codes.len() != 1 {
                continue;
            }
            let key = format!("{:02}", codes[0]);
            let Some(lines) = by_segment.get(&key) else {
                continue;
            };
            if lines.len() != 1 {
                continue;
            }
            let target_line = lines[0];
            for polygon in tree.findall_from(pm, &poly_tag) {
                let Some(outer) = tree
                    .child(polygon, &outer_tag)
                    .and_then(|ob| tree.child(ob, &lr_tag))
                    .and_then(|lr| tree.child(lr, &coords_tag))
                else {
                    continue;
                };
                let outer_pts = H::parse_coords(tree.text(outer).unwrap_or(""));
                let mut holes_pts: Vec<Vec<(f64, f64)>> = Vec::new();
                for ib in tree.children(polygon) {
                    if tree.tag(ib) != inner_tag.as_str() {
                        continue;
                    }
                    for lr in tree.children(ib) {
                        if tree.tag(lr) != lr_tag.as_str() {
                            continue;
                        }
                        for co in tree.children(lr) {
                            if tree.tag(co) == coords_tag.as_str() {
                                holes_pts.push(H::parse_coords(tree.text(co).unwrap_or("")));
                            }
                        }
                    }
                }
                boundaries.push((target_line, outer_pts, holes_pts));
            }
        }

        for pm in tree.findall_from(cluster, &pm_tag) {
            let Some(point) = tree
                .child(pm, &point_tag)
                .and_then(|pt| tree.child(pt, &coords_tag))
            else {
                continue;
            };
            let Some(parent) = tree.parent_of(pm) else {
                continue;
            };
            if H::folder_name(tree, parent, ns).to_uppercase() != "HP" {
                continue;
            }
            let mut orig_folder_path = String::new();
            let mut orig_icon_href = String::new();
            for ed in tree.children(pm) {
                if tree.tag(ed) != ed_tag.as_str() {
                    continue;
                }
                for d in tree.children(ed) {
                    if tree.tag(d) != data_tag.as_str() {
                        continue;
                    }
                    let dname = tree.get(d, "name");
                    if dname == Some("OriginalFolderPath") {
                        orig_folder_path = tree
                            .child(d, &value_tag)
                            .and_then(|v| tree.text(v))
                            .unwrap_or("")
                            .to_string();
                    } else if dname == Some("OriginalIconHref") {
                        orig_icon_href = tree
                            .child(d, &value_tag)
                            .and_then(|v| tree.text(v))
                            .unwrap_or("")
                            .to_string();
                    }
                }
            }
            if orig_folder_path
                .rsplit('/')
                .next()
                .unwrap_or("")
                .trim()
                .to_uppercase()
                != "HP"
                || !orig_icon_href
                    .to_lowercase()
                    .ends_with("/homegardenbusiness.png")
            {
                continue;
            }
            let coords = H::parse_coords(tree.text(point).unwrap_or(""));
            if coords.len() != 1 || !coords[0].0.is_finite() || !coords[0].1.is_finite() {
                continue;
            }
            let pt = coords[0];
            let mut matches: HashSet<NodeId> = HashSet::new();
            let mut uncertain = false;
            for (line, outer, holes) in &boundaries {
                let hit = ra_point_in_ring(pt, outer);
                if hit.is_none() {
                    uncertain = true;
                }
                if hit != Some(true) {
                    continue;
                }
                let mut hole_none = false;
                let mut hole_true = false;
                for h in holes {
                    match ra_point_in_ring(pt, h) {
                        None => hole_none = true,
                        Some(true) => hole_true = true,
                        Some(false) => {}
                    }
                }
                if hole_none {
                    uncertain = true;
                } else if !hole_true {
                    matches.insert(*line);
                }
            }
            if uncertain || matches.len() != 1 {
                continue;
            }
            let Some(target_line) = matches.into_iter().next() else {
                continue;
            };
            let target = H::get_or_create_subfolder(tree, target_line, ns, "HP COVER");
            tree.append_child(target, pm);
            crate::passes::style::apply_style(tree, pm, ns, "HOMEPASS COVER", None);
            moved += 1;
        }
    }
    moved
}

/// `relocate_fdt_hp_counters` (py:2059) — point `D##-S##-###` di CLUSTER
/// dipindah ke `CLUSTER/HP COVER` dengan style HOMEPASS COVER.
pub fn relocate_fdt_hp_counters(tree: &mut Tree, ns: &str) {
    let folder_tag = H::q(ns, "Folder");
    let pm_tag = H::q(ns, "Placemark");
    let point_tag = H::q(ns, "Point");
    let name_tag = H::q(ns, "name");

    let clusters: Vec<NodeId> = tree
        .findall(&folder_tag)
        .into_iter()
        .filter(|&f| H::folder_name(tree, f, ns).to_uppercase() == "CLUSTER")
        .collect();

    for cluster in clusters {
        let target = H::get_or_create_subfolder(tree, cluster, ns, "HP COVER");
        for p in tree.findall_from(cluster, &pm_tag) {
            if tree.child(p, &point_tag).is_none() {
                continue;
            }
            let under_hp_cover = tree.ancestors(p).into_iter().any(|anc| {
                tree.tag(anc) == folder_tag.as_str()
                    && H::folder_name(tree, anc, ns).to_uppercase() == "HP COVER"
            });
            if under_hp_cover {
                continue;
            }
            let name = tree
                .child(p, &name_tag)
                .and_then(|n| tree.text(n))
                .map(str::trim)
                .unwrap_or("");
            if !ra_hp_count_re().is_match(name) {
                continue;
            }
            tree.append_child(target, p);
            crate::passes::style::apply_style(tree, p, ns, "HOMEPASS COVER", None);
        }
    }
}

/// `clean_review_unclassified` (py:2105) — hapus anotasi REVIEW (hanging,
/// housecount, mapstrain, issue, relokasi).
pub fn clean_review_unclassified(tree: &mut Tree, ns: &str) -> (usize, bool) {
    const REVIEW_DELETE_KEYWORDS: &[&str] = &[
        "housecount",
        "house count",
        "mapstrain",
        "strain map",
        "strainmap",
        "issue",
        "relokasi",
    ];
    let folder_tag = H::q(ns, "Folder");
    let pm_tag = H::q(ns, "Placemark");
    let name_tag = H::q(ns, "name");

    let mut deleted_count = 0usize;
    let mut hanging_deleted = false;

    let review_folders: Vec<NodeId> = tree
        .findall(&folder_tag)
        .into_iter()
        .filter(|&f| {
            tree.child(f, &name_tag)
                .and_then(|n| tree.text(n))
                .is_some_and(|t| !t.is_empty() && t.to_uppercase().contains("REVIEW"))
        })
        .collect();

    for rev_f in review_folders {
        if !tree.is_alive(rev_f) {
            continue;
        }
        let has_hanging = tree.findall_from(rev_f, &pm_tag).into_iter().any(|p| {
            tree.child(p, &name_tag)
                .and_then(|n| tree.text(n))
                .is_some_and(|t| !t.is_empty() && t.to_lowercase().contains("hanging"))
        });
        if has_hanging {
            hanging_deleted = true;
            if tree.parent_of(rev_f).is_some() {
                deleted_count += tree.findall_from(rev_f, &pm_tag).len();
                H::drop_subtree(tree, rev_f);
            }
            continue;
        }

        for sub_f in tree.findall_from(rev_f, &folder_tag) {
            if !tree.is_alive(sub_f) {
                continue;
            }
            let name = tree
                .child(sub_f, &name_tag)
                .and_then(|n| tree.text(n))
                .map(str::to_lowercase)
                .unwrap_or_default();
            if REVIEW_DELETE_KEYWORDS.iter().any(|kw| name.contains(kw))
                && tree.parent_of(sub_f).is_some()
            {
                deleted_count += tree.findall_from(sub_f, &pm_tag).len();
                H::drop_subtree(tree, sub_f);
            }
        }

        for p in tree.findall_from(rev_f, &pm_tag) {
            if !tree.is_alive(p) {
                continue;
            }
            let name = tree
                .child(p, &name_tag)
                .and_then(|n| tree.text(n))
                .map(str::to_lowercase)
                .unwrap_or_default();
            if REVIEW_DELETE_KEYWORDS.iter().any(|kw| name.contains(kw))
                && tree.parent_of(p).is_some()
            {
                H::drop_subtree(tree, p);
                deleted_count += 1;
            }
        }
    }

    (deleted_count, hanging_deleted)
}

/// `relocate_review_boundaries_info` (py:2166) — subfolder boundary/polygon
/// di REVIEW dipindah ke `BOUNDARY INFO` di folder proyek root.
pub fn relocate_review_boundaries_info(tree: &mut Tree, ns: &str) -> usize {
    let folder_tag = H::q(ns, "Folder");
    let pm_tag = H::q(ns, "Placemark");
    let poly_tag = H::q(ns, "Polygon");

    let mut top = None;
    for f in tree.findall(&folder_tag) {
        let mut has_feeder = false;
        let mut has_cluster = false;
        for c in tree.children(f) {
            if tree.tag(c) == folder_tag.as_str() {
                match H::folder_name(tree, c, ns).to_uppercase().as_str() {
                    "FEEDER" => has_feeder = true,
                    "CLUSTER" => has_cluster = true,
                    _ => {}
                }
            }
        }
        if has_feeder && has_cluster {
            top = Some(f);
            break;
        }
    }
    let Some(top) = top else {
        return 0;
    };

    let target = H::get_or_create_subfolder(tree, top, ns, "BOUNDARY INFO");
    let is_select = |tree: &Tree, f: NodeId| -> bool {
        let nm = H::folder_name(tree, f, ns).to_lowercase();
        if nm.contains("boundary") || nm.contains("boundery") {
            return true;
        }
        tree.findall_from(f, &pm_tag)
            .into_iter()
            .any(|p| tree.find_first_from(p, &poly_tag).is_some())
    };

    let mut moved = 0usize;
    for rev_f in tree.findall(&folder_tag) {
        if H::folder_name(tree, rev_f, ns).to_uppercase() != "REVIEW" {
            continue;
        }
        for sub in tree.children(rev_f) {
            if tree.tag(sub) != folder_tag.as_str() {
                continue;
            }
            if is_select(tree, sub) {
                tree.append_child(target, sub);
                moved += 1;
            } else if H::folder_name(tree, sub, ns).to_uppercase() == "REVIEW_UNCLASSIFIED" {
                for sub2 in tree.children(sub) {
                    if tree.tag(sub2) == folder_tag.as_str() && is_select(tree, sub2) {
                        tree.append_child(target, sub2);
                        moved += 1;
                    }
                }
            }
        }
    }
    moved
}

/// `relocate_review_boundaries` (py:2232) — subfolder boundary di REVIEW
/// dipindahkan ke `BOUNDARY CLUSTER` dengan nama dari nama foldernya.
pub fn relocate_review_boundaries(tree: &mut Tree, ns: &str) -> usize {
    let folder_tag = H::q(ns, "Folder");
    let pm_tag = H::q(ns, "Placemark");
    let name_tag = H::q(ns, "name");
    let doc_tag = H::q(ns, "Document");

    let mut boundary_cluster = ra_find_folder_upper(tree, ns, "BOUNDARY CLUSTER");
    let review_folders: Vec<NodeId> = tree
        .findall(&folder_tag)
        .into_iter()
        .filter(|&f| {
            tree.child(f, &name_tag)
                .and_then(|n| tree.text(n))
                .is_some_and(|t| !t.is_empty() && t.to_uppercase().contains("REVIEW"))
        })
        .collect();

    let mut moved_count = 0usize;
    for rev_f in review_folders {
        if !tree.is_alive(rev_f) {
            continue;
        }
        for sub_f in tree.children(rev_f) {
            if !tree.is_alive(sub_f) || tree.tag(sub_f) != folder_tag.as_str() {
                continue;
            }
            let name = tree
                .child(sub_f, &name_tag)
                .and_then(|n| tree.text(n))
                .unwrap_or("")
                .to_string();
            if !name.to_lowercase().contains("boundary") {
                continue;
            }
            let target_name = if name.contains('/') {
                name.rsplit('/').next().unwrap_or("").trim().to_string()
            } else {
                name
            };
            let bc = match boundary_cluster {
                Some(b) => b,
                None => {
                    let parent_node = ra_find_folder_upper(tree, ns, "CLUSTER")
                        .or_else(|| tree.find_first_from(tree.root, &doc_tag))
                        .unwrap_or(tree.root);
                    let b = ra_create_folder(tree, parent_node, ns, "BOUNDARY CLUSTER");
                    boundary_cluster = Some(b);
                    b
                }
            };
            for p in tree.findall_from(sub_f, &pm_tag) {
                let pn = match tree.child(p, &name_tag) {
                    Some(n) => n,
                    None => {
                        let n = tree.create(name_tag.clone());
                        tree.append_child(p, n);
                        n
                    }
                };
                tree.set_text(pn, Some(target_name.clone()));
                tree.append_child(bc, p);
                moved_count += 1;
            }
            if tree.findall_from(sub_f, &pm_tag).is_empty() && tree.parent_of(sub_f).is_some() {
                H::drop_subtree(tree, sub_f);
            }
        }
    }
    moved_count
}

/// `relocate_cluster_boundary_polygons` (py:2295) — poligon boundary/rw di luar
/// LINE group dipindah ke `CLUSTER/BOUNDARY CLUSTER`.
pub fn relocate_cluster_boundary_polygons(tree: &mut Tree, ns: &str) -> usize {
    let folder_tag = H::q(ns, "Folder");
    let pm_tag = H::q(ns, "Placemark");
    let poly_tag = H::q(ns, "Polygon");

    let Some(cluster_node) = ra_find_folder_upper(tree, ns, "CLUSTER") else {
        return 0;
    };
    let mut boundary_cluster = tree.children(cluster_node).into_iter().find(|&f| {
        tree.tag(f) == folder_tag.as_str()
            && H::folder_name(tree, f, ns).to_uppercase() == "BOUNDARY CLUSTER"
    });

    let mut moved = 0usize;
    for pm in tree.findall(&pm_tag) {
        if tree.find_first_from(pm, &poly_tag).is_none() {
            continue;
        }
        let nm = H::placemark_name(tree, pm, ns)
            .unwrap_or("")
            .to_lowercase();
        if !(nm.contains("rw") || nm.contains("boundary") || nm.contains("boundery")) {
            continue;
        }
        let mut under_line = false;
        for anc in tree.ancestors(pm) {
            if tree.tag(anc) == folder_tag.as_str() {
                let fu = H::folder_name(tree, anc, ns).to_uppercase();
                if fu.starts_with("LINE ") || fu.starts_with("BOUNDARY") {
                    under_line = true;
                    break;
                }
                if fu == "CLUSTER" {
                    break;
                }
            }
        }
        if under_line {
            continue;
        }
        let mut already = false;
        for anc in tree.ancestors(pm) {
            if tree.tag(anc) == folder_tag.as_str() {
                if H::folder_name(tree, anc, ns).to_uppercase() == "BOUNDARY CLUSTER" {
                    already = true;
                    break;
                }
                if anc == cluster_node {
                    break;
                }
            }
        }
        if already {
            continue;
        }
        let bc = match boundary_cluster {
            Some(b) => b,
            None => {
                let b = ra_create_folder(tree, cluster_node, ns, "BOUNDARY CLUSTER");
                boundary_cluster = Some(b);
                b
            }
        };
        tree.append_child(bc, pm);
        moved += 1;
    }
    moved
}

/// `relocate_olt_pop` (py:2377) — site OLT/POP/chamber dipindah ke `FEEDER/OLT`.
pub fn relocate_olt_pop(tree: &mut Tree, ns: &str) {
    let pm_tag = H::q(ns, "Placemark");
    let ls_tag = H::q(ns, "LineString");
    let poly_tag = H::q(ns, "Polygon");
    let folder_tag = H::q(ns, "Folder");
    let doc_tag = H::q(ns, "Document");

    let style_idx = classify::StyleIdIndex::build(tree, tree.root);
    let mut olt_placemarks: Vec<NodeId> = Vec::new();
    for p in tree.findall(&pm_tag) {
        if tree.find_first_from(p, &ls_tag).is_some()
            || tree.find_first_from(p, &poly_tag).is_some()
        {
            continue;
        }
        let Some(raw_name) = H::placemark_name(tree, p, ns) else {
            continue;
        };
        if raw_name.is_empty() {
            continue;
        }
        let name_stripped = H::us(raw_name);
        let name_lower = name_stripped.to_lowercase();
        let is_olt = name_lower.contains("olt")
            || name_lower.contains("pop")
            || name_lower.contains("chamber")
            || classify::is_olt_dash_name(name_stripped)
            || (H::is_olt_node(tree, p, ns, &style_idx) && H::under_review(tree, p, ns));
        if !is_olt {
            continue;
        }
        let is_homepass = tree.ancestors(p).into_iter().any(|anc| {
            tree.tag(anc) == folder_tag.as_str()
                && H::folder_name(tree, anc, ns).to_uppercase() == "HP COVER"
        });
        if is_homepass {
            continue;
        }
        if let Some(par) = tree.parent_of(p) {
            if H::folder_name(tree, par, ns).to_uppercase() == "OLT" {
                continue;
            }
        }
        olt_placemarks.push(p);
    }

    if olt_placemarks.is_empty() {
        return;
    }

    let mut feeder_folder = ra_find_folder_upper(tree, ns, "FEEDER");
    if feeder_folder.is_none() {
        if let Some(cluster_f) = ra_find_folder_upper(tree, ns, "CLUSTER") {
            if let Some(parent) = tree.parent_of(cluster_f) {
                if tree.tag(parent) == folder_tag.as_str() {
                    feeder_folder = Some(ra_create_folder(tree, parent, ns, "FEEDER"));
                }
            }
        }
    }
    let feeder_folder = match feeder_folder {
        Some(f) => f,
        None => {
            let target_parent = tree.find_first_from(tree.root, &doc_tag).unwrap_or(tree.root);
            ra_create_folder(tree, target_parent, ns, "FEEDER")
        }
    };
    let olt_folder = H::get_or_create_subfolder(tree, feeder_folder, ns, "OLT");
    for p in olt_placemarks {
        tree.append_child(olt_folder, p);
    }
}

/// `relocate_hdpe` (py:2486) — garis HDPE / sub-duct dipindah ke `FEEDER/CABLE`
/// dengan preset `SUB DUCT 40/34`.
pub fn relocate_hdpe(tree: &mut Tree, ns: &str) {
    let pm_tag = H::q(ns, "Placemark");
    let ls_tag = H::q(ns, "LineString");
    let doc_tag = H::q(ns, "Document");

    let mut hdpe_placemarks: Vec<NodeId> = Vec::new();
    for p in tree.findall(&pm_tag) {
        if tree.find_first_from(p, &ls_tag).is_none() {
            continue;
        }
        let Some(raw) = H::placemark_name(tree, p, ns) else {
            continue;
        };
        if raw.is_empty() {
            continue;
        }
        let name_lower = raw.to_lowercase();
        if name_lower.contains("hdpe") || (name_lower.contains("sub") && name_lower.contains("duct"))
        {
            hdpe_placemarks.push(p);
        }
    }
    if hdpe_placemarks.is_empty() {
        return;
    }
    let doc_node = tree.find_first_from(tree.root, &doc_tag).unwrap_or(tree.root);
    let Some(target_feeder) = H::find_feeder_folder(tree, ns, doc_node) else {
        return;
    };
    let cable_folder = H::get_or_create_subfolder(tree, target_feeder, ns, "CABLE");
    for p in hdpe_placemarks {
        tree.append_child(cable_folder, p);
        crate::passes::style::apply_style(tree, p, ns, "SUB DUCT 40/34", None);
    }
}

fn ra_bbox_gap(px: f64, py: f64, bbox: &(f64, f64, f64, f64)) -> f64 {
    let (minx, miny, maxx, maxy) = *bbox;
    let dx = if px < minx {
        minx - px
    } else if px > maxx {
        px - maxx
    } else {
        0.0
    };
    let dy = if py < miny {
        miny - py
    } else if py > maxy {
        py - maxy
    } else {
        0.0
    };
    if dx == 0.0 && dy == 0.0 {
        0.0
    } else {
        f64::hypot(dx, dy)
    }
}

fn ra_line_color(tree: &Tree, pm: NodeId, ns: &str) -> Option<String> {
    let st = tree.child(pm, &H::q(ns, "Style"))?;
    let ls = tree.child(st, &H::q(ns, "LineStyle"))?;
    let c = tree.child(ls, &H::q(ns, "color"))?;
    let txt = tree.text(c)?.trim().to_lowercase();
    if txt.is_empty() {
        None
    } else {
        Some(txt)
    }
}

fn ra_step_down_preset(color: &str) -> Option<(&'static str, u32)> {
    match color {
        "ff00aaff" => Some(("CABLE ADSS 144 CORE", 144)),
        "ff00ffff" => Some(("CABLE ADSS 96 CORE", 96)),
        "ff0000ff" => Some(("CABLE ADSS 48 CORE", 48)),
        "ff000055" => Some(("CABLE ADSS 48 CORE", 48)),
        "ffff00aa" => Some(("CABLE ADSS 24 CORE", 24)),
        "ffff00ff" => Some(("CABLE ADSS 24 CORE", 24)),
        "ff00ff00" => Some(("CABLE ADSS 12 CORE", 12)),
        "ffffaa00" => Some(("CABLE ADSS 12 CORE", 12)),
        _ => None,
    }
}

/// `resolve_review_lines` (py:2529) — turunkan preset kabel unspecified / REVIEW
/// lewat JB ujung yang menyentuh kabel upstream terbesar.
pub fn resolve_review_lines(tree: &mut Tree, ns: &str) {
    const TOL: f64 = 0.0002;
    const SUBDUCT_COLORS: [&str; 3] = ["4d0000ff", "4dff00ff", "4dffffff"];

    let pm_tag = H::q(ns, "Placemark");
    let point_tag = H::q(ns, "Point");
    let coords_tag = H::q(ns, "coordinates");
    let ls_tag = H::q(ns, "LineString");
    let folder_tag = H::q(ns, "Folder");
    let name_tag = H::q(ns, "name");
    let lstyle_tag = H::q(ns, "LineStyle");
    let color_tag = H::q(ns, "color");

    let mut jbs: Vec<((f64, f64), NodeId)> = Vec::new();
    for p in tree.findall(&pm_tag) {
        let Some(raw) = H::placemark_name(tree, p, ns) else {
            continue;
        };
        if raw.is_empty() {
            continue;
        }
        let name_lower = raw.to_lowercase();
        if classify::is_jb_name(&name_lower) {
            if let Some(pt) = tree.find_first_from(p, &point_tag) {
                if let Some(c) = tree.child(pt, &coords_tag) {
                    if let Some(txt) = tree.text(c) {
                        if !txt.is_empty() {
                            let pt_c = H::parse_coords(txt);
                            if let Some(&first) = pt_c.first() {
                                jbs.push((first, p));
                            }
                        }
                    }
                }
            }
        }
    }

    let mut all_lines: Vec<(Vec<(f64, f64)>, NodeId, (f64, f64, f64, f64))> = Vec::new();
    for ls in tree.findall(&ls_tag) {
        let mut p_opt = tree.parent_of(ls);
        while let Some(cur) = p_opt {
            if tree.tag(cur) == pm_tag.as_str() {
                break;
            }
            p_opt = tree.parent_of(cur);
        }
        let Some(p) = p_opt else {
            continue;
        };
        let Some(c) = tree.child(ls, &coords_tag) else {
            continue;
        };
        let Some(txt) = tree.text(c) else {
            continue;
        };
        if txt.is_empty() {
            continue;
        }
        let pts = H::parse_coords(txt);
        if pts.is_empty() {
            continue;
        }
        let (mut minx, mut miny, mut maxx, mut maxy) =
            (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for &(x, y) in &pts {
            minx = minx.min(x);
            miny = miny.min(y);
            maxx = maxx.max(x);
            maxy = maxy.max(y);
        }
        all_lines.push((pts, p, (minx, miny, maxx, maxy)));
    }

    for idx in 0..all_lines.len() {
        let p = all_lines[idx].1;
        let p_name = H::placemark_name(tree, p, ns)
            .filter(|t| !t.is_empty())
            .map(|t| t.to_lowercase().replace(' ', ""))
            .unwrap_or_default();
        let has_explicit_core = ra_core_cable_re().is_match(&p_name);
        let in_review = H::under_review(tree, p, ns);

        if p_name.contains("hdpe") || p_name.contains("subduct") {
            continue;
        }
        let is_subduct_color = tree
            .find_first_from(p, &lstyle_tag)
            .and_then(|lss| tree.child(lss, &color_tag))
            .and_then(|ce| tree.text(ce))
            .is_some_and(|t| {
                !t.is_empty() && SUBDUCT_COLORS.contains(&t.trim().to_lowercase().as_str())
            });
        if is_subduct_color {
            continue;
        }
        if has_explicit_core && !in_review {
            continue;
        }

        let start_pt = all_lines[idx].0[0];
        let end_pt = all_lines[idx].0[all_lines[idx].0.len() - 1];
        let (lo_x, hi_x) = if start_pt.0 <= end_pt.0 {
            (start_pt.0, end_pt.0)
        } else {
            (end_pt.0, start_pt.0)
        };
        let (lo_y, hi_y) = if start_pt.1 <= end_pt.1 {
            (start_pt.1, end_pt.1)
        } else {
            (end_pt.1, start_pt.1)
        };

        let mut connected_jbs: Vec<((f64, f64), NodeId)> = Vec::new();
        for &(jb_coords, jb_p) in &jbs {
            let (jx, jy) = jb_coords;
            if jx < lo_x - TOL || jx > hi_x + TOL || jy < lo_y - TOL || jy > hi_y + TOL {
                continue;
            }
            if H::dist_point_to_segment(jx, jy, start_pt.0, start_pt.1, start_pt.0, start_pt.1)
                < TOL
                || H::dist_point_to_segment(jx, jy, end_pt.0, end_pt.1, end_pt.0, end_pt.1) < TOL
            {
                connected_jbs.push((jb_coords, jb_p));
            }
        }

        for ((jx, jy), _jb_p) in connected_jbs {
            let mut max_upstream_color: Option<String> = None;
            let mut max_upstream_core = 0u32;
            let mut best_upstream_p: Option<NodeId> = None;

            for (other_pts, other_p, other_bbox) in &all_lines {
                if *other_p == p || Some(*other_p) == best_upstream_p {
                    continue;
                }
                if ra_bbox_gap(jx, jy, other_bbox) > TOL {
                    continue;
                }
                let mut touches = false;
                let (mut ox, mut oy) = other_pts[0];
                for &(nx, ny) in &other_pts[1..] {
                    if H::dist_point_to_segment(jx, jy, ox, oy, nx, ny) < TOL {
                        touches = true;
                        break;
                    }
                    ox = nx;
                    oy = ny;
                }
                if touches {
                    if let Some(color_val) = ra_line_color(tree, *other_p, ns) {
                        let core_val = jb_core_from_color(&color_val);
                        if core_val > max_upstream_core {
                            max_upstream_core = core_val;
                            max_upstream_color = Some(color_val);
                            best_upstream_p = Some(*other_p);
                        }
                    }
                }
            }

            if let Some(best_p) = best_upstream_p {
                if let Some((target_preset, raw_core)) =
                    max_upstream_color.as_deref().and_then(ra_step_down_preset)
                {
                    let in_distribution = tree.ancestors(p).into_iter().any(|anc| {
                        tree.tag(anc) == folder_tag.as_str()
                            && tree.child(anc, &name_tag).and_then(|n| tree.text(n)).is_some_and(
                                |t| {
                                    if t.is_empty() {
                                        return false;
                                    }
                                    let tu = t.to_uppercase();
                                    tu.contains("DISTRIBUTION") || tu.contains("DISTRIB")
                                },
                            )
                    });
                    if in_distribution {
                        let explicit_core = if has_explicit_core {
                            ra_core_cable_re()
                                .captures(&p_name)
                                .and_then(|c| c.get(1))
                                .and_then(|m| m.as_str().parse::<u32>().ok())
                                .unwrap_or(0)
                        } else {
                            0
                        };
                        let calc_core = raw_core.min(24);
                        let final_core = if explicit_core > 0 && explicit_core <= 24 {
                            explicit_core
                        } else {
                            calc_core
                        };
                        let preset_str = format!("CABLE ADSS {final_core} CORE");
                        crate::passes::style::apply_style(tree, p, ns, &preset_str, None);
                    } else if !has_explicit_core {
                        crate::passes::style::apply_style(tree, p, ns, target_preset, None);
                    }
                }
                if in_review {
                    if let Some(other_parent) = tree.parent_of(best_p) {
                        tree.append_child(other_parent, p);
                    }
                }
                break;
            }
        }
    }
}

fn jb_core_from_color(color: &str) -> u32 {
    match color.to_lowercase().as_str() {
        "ff00aaff" => 288,
        "ff00ffff" => 144,
        "ff0000ff" => 96,
        "ff000055" => 72,
        "ffff00aa" => 48,
        "ffff00ff" => 36,
        "ff00ff00" => 24,
        "ffffaa00" => 12,
        _ => 0,
    }
}
fn jb_skip_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(?i)\bln\b|linknet|link\s*net|lingnet|biznet|biz\s*net").unwrap()
    })
}
fn jb_explicit_core_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?:-|\b)0?(288|144|96|72|48|36|24|12)c?\b").unwrap())
}
fn feeder_code_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^[A-Z]{3}-[A-Z0-9]{3}-F\d{2}").unwrap())
}

/// `relocate_and_style_jbs` (py:2713) — JB (joint closure): preset core
/// sesuai kabel terdekat (warna LineStyle), dipindah ke folder JOINT
/// CLOSURE pada LINE/FEEDER/SUBFEEDER pemilik; JB existing (putih) dipisah
/// ke EXISTING JOINT CLOSURE.
pub fn relocate_and_style_jbs(tree: &mut Tree, ns: &str) {
    let pm_tag = H::q(ns, "Placemark");
    let ls_tag = H::q(ns, "LineString");
    let style_tag = H::q(ns, "Style");
    let linestyle_tag = H::q(ns, "LineStyle");
    let iconstyle_tag = H::q(ns, "IconStyle");
    let color_tag = H::q(ns, "color");
    let coords_tag = H::q(ns, "coordinates");
    let point_tag = H::q(ns, "Point");
    let name_tag = H::q(ns, "name");
    let folder_tag = H::q(ns, "Folder");

    // 1. garis + core dari warna LineStyle
    let mut lines_data: Vec<(u32, Vec<((f64, f64), (f64, f64))>, NodeId)> = Vec::new();
    for p in tree.findall_from(tree.root, &pm_tag) {
        let Some(ls) = tree.find_first_from(p, &ls_tag) else {
            continue;
        };
        let mut core = 0u32;
        if let Some(st) = tree.find_first_from(p, &style_tag) {
            if let Some(lss) = tree.find_first_from(st, &linestyle_tag) {
                if let Some(col) = tree.child(lss, &color_tag) {
                    if let Some(t) = tree.text(col) {
                        core = jb_core_from_color(t);
                    }
                }
            }
        }
        if core == 0 {
            continue;
        }
        let Some(ct) = tree.child(ls, &coords_tag) else {
            continue;
        };
        let Some(txt) = tree.text(ct) else {
            continue;
        };
        let parsed = H::parse_coords(txt);
        if parsed.len() < 2 {
            continue;
        }
        let segs: Vec<((f64, f64), (f64, f64))> = parsed.windows(2).map(|w| (w[0], w[1])).collect();
        if let Some(parent) = tree.parent_of(p) {
            lines_data.push((core, segs, parent));
        }
    }

    // 2. kandidat JB
    let mut jb_list: Vec<(NodeId, Option<NodeId>)> = Vec::new();
    for p in tree.findall_from(tree.root, &pm_tag) {
        let Some(pt) = tree.find_first_from(p, &point_tag) else {
            continue;
        };
        let Some(name_raw) = tree.child(p, &name_tag).and_then(|n| tree.text(n)) else {
            continue;
        };
        let name_lower = H::us(name_raw).to_lowercase();
        if !classify::is_jb_name(&name_lower) {
            continue;
        }
        // skip pseudo-pole LN/linknet/biznet
        if jb_skip_re().is_match(&name_lower) {
            continue;
        }
        let desc = H::placemark_description(tree, p, ns);
        let mut is_existing =
            H::kw_hit(&name_lower, H::EXISTING_KW) || H::kw_hit(&desc, H::EXISTING_KW);
        let parent = tree.parent_of(p);
        if !is_existing {
            if let Some(par) = parent {
                if let Some(pt_name) = tree.child(par, &name_tag).and_then(|n| tree.text(n)) {
                    if H::kw_hit(&pt_name.to_lowercase(), H::EXISTING_KW) {
                        is_existing = true;
                    }
                }
            }
        }

        let mut closest_parent: Option<NodeId> = None;
        let mut max_core = 0u32;
        if let Some(ct) = tree.child(pt, &coords_tag) {
            if let Some(txt) = tree.text(ct) {
                let pts = H::parse_coords(txt);
                if let Some(first) = pts.first() {
                    let (px, py) = *first;
                    let mut min_dist = 9999.0f64;
                    for (core, segs, l_parent) in &lines_data {
                        for (a, b) in segs {
                            let dist = H::dist_point_to_segment(px, py, a.0, a.1, b.0, b.1);
                            if dist < 0.0002 {
                                if *core > max_core {
                                    max_core = *core;
                                }
                                if dist < min_dist {
                                    min_dist = dist;
                                    closest_parent = Some(*l_parent);
                                }
                            }
                        }
                    }
                }
            }
        }

        if !is_existing && max_core > 0 {
            let explicit = jb_explicit_core_re()
                .captures(&name_lower)
                .and_then(|c| c.get(1))
                .and_then(|m| m.as_str().parse::<u32>().ok())
                .unwrap_or(0);
            let (mut in_cluster, mut in_feeder) = (false, false);
            let mut cur = parent;
            while let Some(c) = cur {
                if let Some(fnn) = tree.child(c, &name_tag).and_then(|n| tree.text(n)) {
                    let fu = fnn.to_uppercase();
                    if fu.contains("CLUSTER") {
                        in_cluster = true;
                    }
                    if fu.contains("FEEDER") {
                        in_feeder = true;
                    }
                }
                cur = tree.parent_of(c);
            }
            if in_cluster {
                in_feeder = false;
            }
            let mut mc = max_core;
            if in_cluster && mc > 24 {
                mc = 24;
            } else if in_feeder && mc < 48 {
                mc = 48;
            }
            let final_core = if (1..=24).contains(&explicit) {
                if in_feeder { 48 } else { explicit }
            } else if explicit > 24 {
                if in_cluster { 24 } else { explicit }
            } else {
                mc
            };
            let preset = format!("JOINT CLOSURE {final_core} CORE");
            crate::passes::style::apply_style(
                tree,
                p,
                ns,
                &preset,
                Some("http://maps.google.com/mapfiles/kml/shapes/forbidden.png"),
            );
        }

        // kandidat relokasi: parent bukan folder JOINT CLOSURE
        let Some(par) = parent else {
            continue;
        };
        let parent_is_jc = tree
            .child(par, &name_tag)
            .and_then(|n| tree.text(n))
            .map(|t| t.trim().to_uppercase() == "JOINT CLOSURE")
            .unwrap_or(false);
        if !parent_is_jc {
            jb_list.push((p, closest_parent));
        }
    }

    // 3. relokasi
    for (p, closest_parent) in jb_list {
        if !tree.is_alive(p) {
            continue;
        }
        // naik dari closest_parent ke folder LINE */FEEDER/SUBFEEDER
        let mut found = None;
        let mut tp = closest_parent;
        while let Some(cur) = tp {
            let is_target = tree
                .child(cur, &name_tag)
                .and_then(|n| tree.text(n))
                .map(|t| {
                    let tu = t.trim().to_uppercase();
                    tu.starts_with("LINE ") || tu == "FEEDER" || tu == "SUBFEEDER"
                })
                .unwrap_or(false);
            if is_target {
                found = Some(cur);
                break;
            }
            tp = tree.parent_of(cur);
        }
        let mut target_parent = found;
        if target_parent.is_none() {
            // JB dengan kode F## → folder FEEDER
            let pname = tree
                .child(p, &name_tag)
                .and_then(|n| tree.text(n))
                .map(|t| H::us(t).to_uppercase())
                .unwrap_or_default();
            if feeder_code_re().is_match(&pname) {
                for f in tree.findall_from(tree.root, &folder_tag) {
                    if H::folder_name(tree, f, ns).trim().to_uppercase() == "FEEDER" {
                        target_parent = Some(f);
                        break;
                    }
                }
            }
        }
        if target_parent.is_none() {
            // JB di bawah CLUSTER yang punya LINE → LINE itu
            let mut cur = closest_parent;
            while let Some(c) = cur {
                if H::folder_name(tree, c, ns).trim().to_uppercase() == "CLUSTER" {
                    for child in tree.children(c) {
                        if tree.tag(child) == folder_tag.as_str()
                            && H::folder_name(tree, child, ns)
                                .trim()
                                .to_uppercase()
                                .starts_with("LINE ")
                        {
                            target_parent = Some(child);
                            break;
                        }
                    }
                    break;
                }
                cur = tree.parent_of(c);
            }
        }
        if target_parent.is_none() {
            target_parent = closest_parent;
        }
        if target_parent.is_none() {
            for f in tree.findall_from(tree.root, &folder_tag) {
                if H::folder_name(tree, f, ns).trim().to_uppercase() == "FEEDER" {
                    target_parent = Some(f);
                    break;
                }
            }
        }
        if target_parent.is_none() {
            for f in tree.findall_from(tree.root, &folder_tag) {
                if H::folder_name(tree, f, ns).trim().to_uppercase() == "CLUSTER" {
                    if let Some(par2) = tree.parent_of(f) {
                        if tree.tag(par2) == folder_tag.as_str() {
                            target_parent = Some(par2);
                        }
                    }
                    break;
                }
            }
        }
        let target_parent = target_parent.unwrap_or_else(|| {
            tree.find_first_from(tree.root, &H::q(ns, "Document"))
                .unwrap_or(tree.root)
        });

        let mut jb_folder = None;
        for f in tree.children(target_parent) {
            if tree.tag(f) == folder_tag.as_str()
                && H::folder_name(tree, f, ns).trim().to_uppercase() == "JOINT CLOSURE"
            {
                jb_folder = Some(f);
                break;
            }
        }
        let jb_folder = match jb_folder {
            Some(f) => f,
            None => {
                let nf = tree.create(folder_tag.clone());
                tree.append_child(target_parent, nf);
                let nm = tree.create(name_tag.clone());
                tree.append_child(nf, nm);
                tree.set_text(nm, Some("JOINT CLOSURE".into()));
                nf
            }
        };
        tree.append_child(jb_folder, p);
    }

    // 4. JB existing (IconStyle color ffffffff) ke EXISTING JOINT CLOSURE
    for f in tree.findall_from(tree.root, &folder_tag) {
        if H::folder_name(tree, f, ns).trim().to_uppercase() != "JOINT CLOSURE" {
            continue;
        }
        let (mut existing, mut normal): (Vec<NodeId>, Vec<NodeId>) = (Vec::new(), Vec::new());
        for p in tree.children(f) {
            if tree.tag(p) != pm_tag.as_str() {
                continue;
            }
            let mut color = String::new();
            if let Some(st) = tree.find_first_from(p, &style_tag) {
                if let Some(icon) = tree.find_first_from(st, &iconstyle_tag) {
                    if let Some(col) = tree.child(icon, &color_tag) {
                        if let Some(t) = tree.text(col) {
                            color = t.to_lowercase();
                        }
                    }
                }
            }
            if color == "ffffffff" {
                existing.push(p);
            } else {
                normal.push(p);
            }
        }
        if existing.is_empty() {
            continue;
        }
        if normal.is_empty() {
            if let Some(nm) = tree.child(f, &name_tag) {
                tree.set_text(nm, Some("EXISTING JOINT CLOSURE".into()));
            }
        } else {
            let mut ext_folder = None;
            for child in tree.children(f) {
                if tree.tag(child) == folder_tag.as_str()
                    && H::folder_name(tree, child, ns).trim().to_uppercase()
                        == "EXISTING JOINT CLOSURE"
                {
                    ext_folder = Some(child);
                    break;
                }
            }
            let ext = match ext_folder {
                Some(e) => e,
                None => {
                    let nf = tree.create(folder_tag.clone());
                    tree.append_child(f, nf);
                    let nm = tree.create(name_tag.clone());
                    tree.append_child(nf, nm);
                    tree.set_text(nm, Some("EXISTING JOINT CLOSURE".into()));
                    nf
                }
            };
            for p in existing {
                tree.append_child(ext, p);
            }
        }
    }
}

/// `relocate_slack_hangers` (py:2959) — titik slack/hanger ditarik ke folder
/// SLACK di bawah leluhur LINE */FEEDER/SUBFEEDER terdekat (fallback:
/// CLUSTER pertama, lalu Document).
pub fn relocate_slack_hangers(tree: &mut Tree, ns: &str) {
    let pm_tag = H::q(ns, "Placemark");
    let folder_tag = H::q(ns, "Folder");
    let name_tag = H::q(ns, "name");
    let point_tag = H::q(ns, "Point");

    let is_slack = |tree: &Tree, p: NodeId| -> bool {
        let name_lower = tree
            .child(p, &name_tag)
            .and_then(|n| tree.text(n))
            .map(|t| t.to_lowercase())
            .unwrap_or_default();
        if name_lower.contains("hanger") || name_lower.contains("slack") {
            return true;
        }
        let desc = H::placemark_description(tree, p, ns);
        desc.contains("hanger") || desc.contains("slack")
    };

    let mut slack: Vec<NodeId> = Vec::new();
    for p in tree.findall_from(tree.root, &pm_tag) {
        if tree.find_first_from(p, &point_tag).is_none() {
            continue;
        }
        if is_slack(tree, p) {
            slack.push(p);
        }
    }
    if slack.is_empty() {
        return;
    }

    let cluster_first = tree
        .findall_from(tree.root, &folder_tag)
        .into_iter()
        .find(|f| H::folder_name(tree, *f, ns).trim().to_uppercase() == "CLUSTER");

    for p in slack {
        if !tree.is_alive(p) {
            continue;
        }
        // naik dari parent p ke folder LINE */FEEDER/SUBFEEDER
        let mut found = None;
        let mut tp = tree.parent_of(p);
        while let Some(cur) = tp {
            if tree.tag(cur) == folder_tag.as_str() {
                let is_target = tree
                    .child(cur, &name_tag)
                    .and_then(|n| tree.text(n))
                    .map(|t| {
                        let tu = t.trim().to_uppercase();
                        tu.starts_with("LINE ") || tu == "FEEDER" || tu == "SUBFEEDER"
                    })
                    .unwrap_or(false);
                if is_target {
                    found = Some(cur);
                    break;
                }
            }
            tp = tree.parent_of(cur);
        }
        let mut target_parent = found.or(cluster_first);
        if target_parent.is_none() {
            target_parent = tree
                .find_first_from(tree.root, &H::q(ns, "Document"))
                .or(Some(tree.root));
        }
        let Some(target_parent) = target_parent else {
            continue;
        };

        let mut slack_folder = None;
        for f in tree.children(target_parent) {
            if tree.tag(f) == folder_tag.as_str()
                && H::folder_name(tree, f, ns).trim().to_uppercase() == "SLACK"
            {
                slack_folder = Some(f);
                break;
            }
        }
        let slack_folder = match slack_folder {
            Some(f) => f,
            None => {
                let nf = tree.create(folder_tag.clone());
                tree.append_child(target_parent, nf);
                let nm = tree.create(name_tag.clone());
                tree.append_child(nf, nm);
                tree.set_text(nm, Some("SLACK".into()));
                nf
            }
        };
        tree.append_child(slack_folder, p);
    }
}

/// `relocate_pseudo_fdt_fat` (py:3033) — bila folder FDT hanya berisi node
/// FAT tanpa FDT sungguhan (cocok segmen), FAT dipindah ke EXT FAT di
/// bawah folder FAT line terdekat + preset FAT EXISTING; folder FDT
/// kosong dibuang.
pub fn relocate_pseudo_fdt_fat(tree: &mut Tree, ns: &str, segment_names: &[String]) {
    let folder_tag = H::q(ns, "Folder");
    let pm_tag = H::q(ns, "Placemark");
    let ls_tag = H::q(ns, "LineString");
    let coords_tag = H::q(ns, "coordinates");
    let point_tag = H::q(ns, "Point");
    let name_tag = H::q(ns, "name");

    let mut main_fdt = None;
    for f in tree.findall_from(tree.root, &folder_tag) {
        if H::folder_name(tree, f, ns).trim().to_uppercase() == "FDT" {
            main_fdt = Some(f);
            break;
        }
    }
    let Some(main_fdt) = main_fdt else {
        return;
    };

    let placemarks: Vec<NodeId> = tree.children(main_fdt)
        .into_iter()
        .filter(|c| tree.tag(*c) == pm_tag.as_str())
        .collect();
    let mut fat_nodes: Vec<NodeId> = Vec::new();
    let mut has_real_fdt = false;
    for &p in placemarks.iter() {
        let p_name = tree
            .child(p, &name_tag)
            .and_then(|n| tree.text(n))
            .map(|t| t.trim().to_uppercase())
            .unwrap_or_default();
        if classify::fat_suffix_re().is_match(&p_name) || p_name.contains("FAT") {
            fat_nodes.push(p);
        } else if H::placemark_matches_segment(&p_name, segment_names) {
            has_real_fdt = true;
        }
    }
    if fat_nodes.is_empty() || has_real_fdt {
        return;
    }

    // garis: leluhur folder LINE/FEEDER terdekat tiap LineString
    let mut lines: Vec<(NodeId, Vec<(f64, f64)>)> = Vec::new();
    for ls in tree.findall_from(tree.root, &ls_tag) {
        let Some(ct) = tree.child(ls, &coords_tag) else {
            continue;
        };
        let Some(txt) = tree.text(ct) else {
            continue;
        };
        let coords = H::parse_coords(txt);
        if coords.is_empty() {
            continue;
        }
        let mut cur = Some(ls);
        while let Some(c) = cur {
            if let Some(par) = tree.parent_of(c) {
                if tree.tag(par) == folder_tag.as_str() {
                    let f_name = tree
                        .child(par, &name_tag)
                        .and_then(|n| tree.text(n))
                        .map(|t| t.to_uppercase())
                        .unwrap_or_default();
                    if f_name.contains("LINE") || f_name.contains("FEEDER") {
                        lines.push((par, coords.clone()));
                        break;
                    }
                }
                cur = Some(par);
            } else {
                break;
            }
        }
    }

    for p in fat_nodes {
        if !tree.is_alive(p) {
            continue;
        }
        let mut best: Option<NodeId> = None;
        let mut pxpy: Option<(f64, f64)> = None;
        if let Some(pt) = tree.find_first_from(p, &point_tag) {
            if let Some(ct) = tree.child(pt, &coords_tag) {
                if let Some(txt) = tree.text(ct) {
                    let pts = H::parse_coords(txt);
                    if let Some(first) = pts.first() {
                        pxpy = Some(*first);
                    }
                }
            }
        }
        if let Some((px, py)) = pxpy {
            let mut min_dist = f64::INFINITY;
            for (line_folder, coords) in &lines {
                for w in coords.windows(2) {
                    let d = H::dist_point_to_segment(px, py, w[0].0, w[0].1, w[1].0, w[1].1);
                    if d < min_dist {
                        min_dist = d;
                        best = Some(*line_folder);
                    }
                }
            }
        }
        let best_folder = best.unwrap_or(tree.root);

        // FAT folder di best_folder
        let mut fat_dir = None;
        for child in tree.children(best_folder) {
            if tree.tag(child) == folder_tag.as_str()
                && H::folder_name(tree, child, ns).trim().to_uppercase() == "FAT"
            {
                fat_dir = Some(child);
                break;
            }
        }
        let fat_dir = match fat_dir {
            Some(d) => d,
            None => {
                let nf = tree.create(folder_tag.clone());
                tree.append_child(best_folder, nf);
                let nm = tree.create(name_tag.clone());
                tree.append_child(nf, nm);
                tree.set_text(nm, Some("FAT".into()));
                nf
            }
        };
        // EXT FAT di dalam FAT folder
        let mut ext_fat = None;
        for child in tree.children(fat_dir) {
            if tree.tag(child) == folder_tag.as_str()
                && H::folder_name(tree, child, ns).trim().to_uppercase() == "EXT FAT"
            {
                ext_fat = Some(child);
                break;
            }
        }
        let ext_fat = match ext_fat {
            Some(d) => d,
            None => {
                let nf = tree.create(folder_tag.clone());
                tree.append_child(fat_dir, nf);
                let nm = tree.create(name_tag.clone());
                tree.append_child(nf, nm);
                tree.set_text(nm, Some("EXT FAT".into()));
                nf
            }
        };
        tree.append_child(ext_fat, p);
        crate::passes::style::apply_style(tree, p, ns, "FAT EXISTING", None);
    }

    // folder FDT kosong → buang
    if tree.findall_from(main_fdt, &pm_tag).is_empty() && tree.parent_of(main_fdt).is_some() {
        tree.remove(main_fdt);
    }
}

fn ra_ln_word_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\bln\b").unwrap())
}

fn ra_prefix_seg_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"([A-Z]{3}-[A-Z0-9]{3}-[DF]\d{2}-S\d{2})").unwrap())
}

fn ra_prefix_fdt_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"([A-Z]{3}-[A-Z0-9]{3}-[DF]\d{2})").unwrap())
}

fn ra_prefix_ofp_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"([A-Z]{3}-[A-Z0-9]{3}-[DF]\d{2}(?:-S\d{2})?)").unwrap())
}

fn ra_derive_prefix(tree: &Tree, p: NodeId, name: &str, ns: &str) -> Option<String> {
    let up = name.to_uppercase();
    if let Some(m) = ra_prefix_seg_re().captures(&up).and_then(|c| c.get(1)) {
        return Some(m.as_str().to_string());
    }
    if let Some(m) = ra_prefix_fdt_re().captures(&up).and_then(|c| c.get(1)) {
        return Some(m.as_str().to_string());
    }
    if let Some(ofp) = H::get_original_folder_path(tree, p, ns) {
        if !ofp.is_empty() {
            let ofp_up = ofp.to_uppercase();
            if let Some(m) = ra_prefix_ofp_re().captures(&ofp_up).and_then(|c| c.get(1)) {
                return Some(m.as_str().to_string());
            }
        }
    }
    None
}

/// `route_fat_myrep_to_poles` (py:3141) — pindahkan FAT MYREP ke
/// `FEEDER/EXISTING POLE MYREP 7-4` dan FDT MYREP ke `CLUSTER/FDT`.
pub fn route_fat_myrep_to_poles(tree: &mut Tree, ns: &str) {
    let folder_tag = H::q(ns, "Folder");
    let pm_tag = H::q(ns, "Placemark");
    let name_tag = H::q(ns, "name");
    let doc_tag = H::q(ns, "Document");

    let mut fat_myrep_folder = None;
    for f in tree.findall(&folder_tag) {
        if let Some(txt) = tree.child(f, &name_tag).and_then(|n| tree.text(n)) {
            if !txt.is_empty() {
                let fu = txt.to_lowercase();
                if fu.contains("myrep") && (fu.contains("fat") || fu.contains("fdt")) {
                    fat_myrep_folder = Some(f);
                    break;
                }
            }
        }
    }
    let Some(fat_myrep_folder) = fat_myrep_folder else {
        return;
    };

    let doc = tree.find_first_from(tree.root, &doc_tag).unwrap_or(tree.root);
    let feeder = H::find_feeder_folder(tree, ns, doc).unwrap_or(doc);
    let pole_target = H::get_or_create_subfolder(tree, feeder, ns, "EXISTING POLE MYREP 7-4");
    let mut fdt_folder: Option<NodeId> = None;

    for pm in tree.findall_from(fat_myrep_folder, &pm_tag) {
        let name_lower = H::placemark_name(tree, pm, ns)
            .unwrap_or("")
            .to_lowercase();
        if name_lower.contains("fdt") && name_lower.contains("myrep") {
            let fdt_f = match fdt_folder {
                Some(f) => f,
                None => {
                    let found = ra_find_folder_upper(tree, ns, "FDT").unwrap_or_else(|| {
                        let host = ra_find_folder_upper(tree, ns, "CLUSTER").unwrap_or(doc);
                        ra_create_folder(tree, host, ns, "FDT")
                    });
                    fdt_folder = Some(found);
                    found
                }
            };
            tree.append_child(fdt_f, pm);
            classify::mark_ext_fdt(tree, ns, pm);
        } else {
            tree.append_child(pole_target, pm);
            crate::passes::style::apply_style(
                tree,
                pm,
                ns,
                "POLE SHARING / 3RD PARTY / EXT",
                None,
            );
        }
    }

    if tree.findall_from(fat_myrep_folder, &pm_tag).is_empty()
        && tree.parent_of(fat_myrep_folder).is_some()
    {
        H::drop_subtree(tree, fat_myrep_folder);
    }
}

/// `route_leftover_review_points` (py:3223) — sapu sisa placemark di REVIEW
/// (slack, kabel, JB, FAT, OLT, pole) ke subfolder FEEDER yang sesuai.
pub fn route_leftover_review_points(tree: &mut Tree, ns: &str) {
    let pm_tag = H::q(ns, "Placemark");
    let name_tag = H::q(ns, "name");
    let doc_tag = H::q(ns, "Document");
    let ls_tag = H::q(ns, "LineString");

    let leftovers: Vec<NodeId> = tree
        .findall(&pm_tag)
        .into_iter()
        .filter(|&p| H::under_review(tree, p, ns))
        .collect();
    if leftovers.is_empty() {
        return;
    }

    let target_feeder = ra_find_folder_upper(tree, ns, "FEEDER").unwrap_or_else(|| {
        let parent_for_feeder = ra_find_folder_upper(tree, ns, "CLUSTER")
            .and_then(|c| tree.parent_of(c))
            .unwrap_or_else(|| tree.find_first_from(tree.root, &doc_tag).unwrap_or(tree.root));
        ra_create_folder(tree, parent_for_feeder, ns, "FEEDER")
    });

    let style_idx = classify::StyleIdIndex::build(tree, tree.root);
    let mut sub_map: HashMap<String, NodeId> = HashMap::new();
    let mut get_sub = |tree: &mut Tree, title: &str| -> NodeId {
        if let Some(&id) = sub_map.get(title) {
            return id;
        }
        let id = H::get_or_create_subfolder(tree, target_feeder, ns, title);
        sub_map.insert(title.to_string(), id);
        id
    };

    for p in leftovers {
        let pn = tree.child(p, &name_tag);
        let name_lower = pn
            .and_then(|n| tree.text(n))
            .filter(|t| !t.is_empty())
            .map(|t| H::us(t).to_lowercase())
            .unwrap_or_default();

        let mut is_fat = false;
        let target_dir = if name_lower.contains("slack") {
            get_sub(tree, "SLACK")
        } else if tree.find_first_from(p, &ls_tag).is_some() {
            get_sub(tree, "CABLE")
        } else if classify::is_jb_name(&name_lower) {
            let skip = ra_ln_word_re().is_match(&name_lower)
                || ["linknet", "link net", "lingnet", "biznet", "biz net"]
                    .iter()
                    .any(|x| name_lower.contains(x));
            if skip {
                continue;
            }
            get_sub(tree, "JOINT CLOSURE")
        } else if classify::fat_suffix_re().is_match(&name_lower)
            || classify::fat_vcode_re().is_match(&name_lower)
            || name_lower.contains("fat")
        {
            is_fat = true;
            get_sub(tree, "FAT")
        } else if H::is_olt_node(tree, p, ns, &style_idx) {
            get_sub(tree, "OLT")
        } else {
            let Some(typed) = classify::classify_pole_target(tree, ns, p, &style_idx) else {
                continue;
            };
            get_sub(tree, &typed)
        };

        if is_fat {
            if let Some(pn_el) = pn {
                if let Some(txt) = tree.text(pn_el) {
                    let fixed = H::fix_fat_vcode_name(H::us(txt));
                    tree.set_text(pn_el, Some(fixed));
                }
            }
        }
        tree.append_child(target_dir, p);
    }
}

/// `route_uncoded_distribution_cables` (py:3331) — garis distribusi merah/magenta
/// tanpa core pada nama diberi nama `<prefix>-<core>C` dan masuk DISTRIBUTION CABLE.
pub fn route_uncoded_distribution_cables(tree: &mut Tree, ns: &str) {
    let folder_tag = H::q(ns, "Folder");
    let ls_tag = H::q(ns, "LineString");
    let pm_tag = H::q(ns, "Placemark");
    let name_tag = H::q(ns, "name");

    let Some(cluster) = ra_find_folder_upper(tree, ns, "CLUSTER") else {
        return;
    };

    let mut line_centers: Vec<(NodeId, (f64, f64))> = Vec::new();
    for lf in tree.children(cluster) {
        if tree.tag(lf) != folder_tag.as_str() {
            continue;
        }
        if !H::folder_name(tree, lf, ns).to_uppercase().starts_with("LINE ") {
            continue;
        }
        let mut pts: Vec<(f64, f64)> = Vec::new();
        for ent in tree.findall_from(lf, &ls_tag) {
            pts.extend(H::coords_of(tree, ent, ns));
        }
        if !pts.is_empty() {
            let n = pts.len() as f64;
            let cx = pts.iter().map(|pt| pt.0).sum::<f64>() / n;
            let cy = pts.iter().map(|pt| pt.1).sum::<f64>() / n;
            line_centers.push((lf, (cx, cy)));
        }
    }

    // Collect style & metadata before mutating any Placemark style/parent.
    let style_idx = classify::StyleIdIndex::build(tree, tree.root);
    let mut jobs: Vec<(NodeId, Option<NodeId>, NodeId, String, Option<String>, u32)> = Vec::new();
    for p in tree.findall(&pm_tag) {
        let Some(ls_node) = tree.child(p, &ls_tag) else {
            continue;
        };
        let name_e = tree.child(p, &name_tag);
        let name = name_e
            .and_then(|n| tree.text(n))
            .filter(|t| !t.is_empty())
            .map(|t| H::us(t).trim().to_lowercase())
            .unwrap_or_default();
        if ra_core_cable_re().is_match(&name) {
            continue;
        }
        let placed = tree.ancestors(p).into_iter().any(|anc| {
            tree.tag(anc) == folder_tag.as_str()
                && tree.child(anc, &name_tag).and_then(|n| tree.text(n)).is_some_and(
                    |t| {
                        if t.is_empty() {
                            return false;
                        }
                        let tu = t.trim().to_uppercase();
                        tu == "DISTRIBUTION CABLE"
                            || tu == "CABLE"
                            || tu.starts_with("LINE ")
                            || tu.starts_with("FEEDER")
                    },
                )
        });
        if placed {
            continue;
        }
        let (orig_c, orig_i) = classify::resolve_original_style(tree, ns, p, &style_idx);
        let core_color = orig_c
            .as_deref()
            .map(|s| s.trim().to_lowercase())
            .unwrap_or_default();
        let core = match core_color.as_str() {
            "ff0000ff" => 24u32,
            "ffff00ff" => 12u32,
            _ => continue,
        };
        jobs.push((p, name_e, ls_node, name, orig_i, core));
    }

    let mut used: HashSet<String> = HashSet::new();
    for (p, name_e, ls_node, name, orig_i, core) in jobs {
        let prefix = ra_derive_prefix(tree, p, &name, ns).unwrap_or_else(|| "CABLE".to_string());
        let base = format!("{prefix}-{core}C");
        let mut new_name = base.clone();
        let mut k = 1usize;
        while used.contains(&new_name.to_lowercase()) {
            new_name = format!("{base}-C{k:02}");
            k += 1;
        }
        used.insert(new_name.to_lowercase());

        let c = H::coords_of(tree, ls_node, ns);
        let mut lane: Option<NodeId> = None;
        if !c.is_empty() && !line_centers.is_empty() {
            let n = c.len() as f64;
            let cx = c.iter().map(|pt| pt.0).sum::<f64>() / n;
            let cy = c.iter().map(|pt| pt.1).sum::<f64>() / n;
            let mut best_d2 = f64::INFINITY;
            for &(lf, (lx, ly)) in &line_centers {
                let d2 = (lx - cx).powi(2) + (ly - cy).powi(2);
                if d2 < best_d2 {
                    best_d2 = d2;
                    lane = Some(lf);
                }
            }
        }
        let dist_parent = lane.unwrap_or(cluster);
        let dist = H::get_or_create_subfolder(tree, dist_parent, ns, "DISTRIBUTION CABLE");
        if let Some(ne) = name_e {
            if tree.text(ne).is_some() {
                tree.set_text(ne, Some(new_name));
            }
        }
        tree.append_child(dist, p);
        let preset_name = format!("CABLE ADSS {core} CORE");
        crate::passes::style::apply_style(tree, p, ns, &preset_name, orig_i.as_deref());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const NS: &str = "http://www.opengis.net/kml/2.2";

    #[test]
    fn jb_routes_from_cable_parent_not_cable_name() {
        let xml = r#"<kml xmlns="http://www.opengis.net/kml/2.2"><Document><Folder><name>LINE A</name><Folder><name>CABLE</name><Placemark><name>LINE WRONG</name><Style><LineStyle><color>ff00ff00</color></LineStyle></Style><LineString><coordinates>0,0 1,0</coordinates></LineString></Placemark></Folder></Folder><Placemark><name>JB 1</name><Point><coordinates>0.5,0</coordinates></Point></Placemark></Document></kml>"#;
        let mut tree = crate::kml::parser::parse(xml).unwrap().tree;
        relocate_and_style_jbs(&mut tree, NS);
        let jb = tree.findall(&H::q(NS, "Placemark")).into_iter()
            .find(|p| H::placemark_name(&tree, *p, NS) == Some("JB 1")).unwrap();
        let folder = tree.parent_of(jb).unwrap();
        assert_eq!(H::folder_name(&tree, folder, NS), "JOINT CLOSURE");
        let line = tree.parent_of(folder).unwrap();
        assert_eq!(H::folder_name(&tree, line, NS), "LINE A");
    }

    #[test]
    fn jb_without_cable_or_level_falls_back_to_document() {
        let xml = r#"<kml xmlns="http://www.opengis.net/kml/2.2"><Document><Placemark><name>JB 1</name><Point><coordinates>0,0</coordinates></Point></Placemark></Document></kml>"#;
        let mut tree = crate::kml::parser::parse(xml).unwrap().tree;
        relocate_and_style_jbs(&mut tree, NS);
        let jb = tree.findall(&H::q(NS, "Placemark"))[0];
        let folder = tree.parent_of(jb).unwrap();
        assert_eq!(H::folder_name(&tree, folder, NS), "JOINT CLOSURE");
        assert_eq!(tree.tag(tree.parent_of(folder).unwrap()), H::q(NS, "Document"));
    }
}
