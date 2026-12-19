// Pass optimizer — port dari optimize_process_kmz.py group "finish".
// Stub awal; port oleh subagent. Jaga pub signature tetap cocok dgn optimize.rs.

use crate::helpers as H;
use crate::kml::model::Tree;
use std::collections::HashMap;

use crate::kml::model::NodeId;

/// `restyle_all_placemarks` (py:7105) — penegakan style final: tiap placemark
/// diklasifikasi ulang terhadap konteks folder AKHIR. JB yang sudah punya
/// preset core (forbidden.png) dipertahankan, kecuali yang bernama slack.
pub fn restyle_all_placemarks(tree: &mut Tree, ns: &str) -> (usize, Vec<String>) {
    let root_id = tree.root;
    let q_pm = H::q(ns, "Placemark");
    let q_point = H::q(ns, "Point");
    let q_line = H::q(ns, "LineString");
    let q_poly = H::q(ns, "Polygon");
    let q_is = H::q(ns, "IconStyle");
    let q_color = H::q(ns, "color");
    let q_icon = H::q(ns, "Icon");
    let q_href = H::q(ns, "href");
    let q_style = H::q(ns, "Style");
    let folder_tag = H::q(ns, "Folder");

    let style_index = crate::passes::classify::StyleIdIndex::build(tree, root_id);
    let mut styled = 0usize;
    let mut unidentified: Vec<String> = Vec::new();

    let placemarks = tree.findall_from(root_id, &q_pm);
    for p in placemarks {
        let is_point = tree.find_first_from(p, &q_point).is_some();
        let is_line = tree.find_first_from(p, &q_line).is_some();
        let is_poly = tree.find_first_from(p, &q_poly).is_some();
        if !is_point && !is_line && !is_poly {
            continue;
        }

        // chain folder: parent → root, lalu dibalik (root-first)
        let mut chain: Vec<String> = Vec::new();
        for anc in tree.ancestors(p) {
            if tree.tag(anc) == folder_tag.as_str() {
                chain.push(H::folder_name(tree, anc, ns).to_string());
            }
        }
        let path_folders: Vec<String> = chain.into_iter().rev().collect();

        let name = tree
            .child(p, &H::q(ns, "name"))
            .and_then(|n| tree.text(n))
            .map(H::us)
            .unwrap_or("")
            .to_string();
        let description = H::placemark_description(tree, p, ns);
        let (orig_color, orig_icon) =
            crate::passes::classify::resolve_original_style(tree, ns, p, &style_index);

        let name_lower = name.to_lowercase();
        if is_point
            && crate::passes::classify::is_jb_name(&name_lower)
            && !name_lower.contains("slack")
        {
            // Style/IconStyle/color + Style/IconStyle/Icon/href placemark
            let mut cur_color: Option<String> = None;
            let mut cur_icon: Option<String> = None;
            'wl: for st in tree.findall_from(p, &q_style) {
                for ist in tree.findall_from(st, &q_is) {
                    if let Some(c) = tree.child(ist, &q_color) {
                        cur_color = tree.text(c).map(|t| t.to_string());
                    }
                    if let Some(ic) = tree.child(ist, &q_icon) {
                        if let Some(h) = tree.child(ic, &q_href) {
                            cur_icon = tree.text(h).map(|t| t.to_string());
                        }
                    }
                    break 'wl;
                }
            }
            if let (Some(cc), Some(ci)) = (cur_color.as_deref(), cur_icon.as_deref()) {
                let cc = cc.trim().to_lowercase();
                if ci.trim().ends_with("forbidden.png")
                    && matches!(
                        cc.as_str(),
                        "ffffffff"
                            | "ff00aaff"
                            | "ff00ffff"
                            | "ff0000ff"
                            | "ff000055"
                            | "ffff00aa"
                            | "ffff00ff"
                            | "ff00ff00"
                            | "ffffaa00"
                    )
                {
                    styled += 1;
                    continue;
                }
            }
        }

        let preset_name = crate::passes::classify::get_preset_for_item(
            &name,
            &path_folders,
            is_point,
            is_line,
            orig_color.as_deref(),
            orig_icon.as_deref(),
            &description,
        );
        if let Some(pn) = preset_name {
            if is_point || is_line {
                crate::passes::style::apply_style(tree, p, ns, &pn, orig_icon.as_deref());
                styled += 1;
            }
        } else {
            let nm_l = name.to_lowercase();
            let path_str = path_folders.join(" > ");
            if nm_l.contains("boundary")
                || nm_l.contains("polygon")
                || path_str.to_lowercase().contains("boundary")
            {
                continue;
            }
            unidentified.push(if name.is_empty() {
                format!("(no name) @ {path_str}")
            } else {
                format!("{name} @ {path_str}")
            });
        }
    }
    (styled, unidentified)
}

const CABLE_CORES_FEEDER: &[u32] = &[96, 144, 288];
const CABLE_CORES_SUBFEEDER: &[u32] = &[36, 48];
const CABLE_CORES_CLUSTER: &[u32] = &[12, 24];
const LEVEL_CONTAINER_NAMES: &[&str] = &["CLUSTER", "SUBFEEDER", "FEEDER", "REVIEW"];
const FTTH_CABLE_CORES_PY: &[u32] = &[12, 24, 36, 48, 72, 96, 144, 288];

fn line_prefix_re() -> &'static regex::Regex {
    static R: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    R.get_or_init(|| regex::Regex::new(r"(?i)^LINE\s+[A-Z]").expect("static regex"))
}

fn find_first_folder_upper(tree: &Tree, ns: &str, upper: &str) -> Option<NodeId> {
    let q_folder = H::q(ns, "Folder");
    tree.iter_tag(&q_folder)
        .into_iter()
        .find(|&f| H::folder_name(tree, f, ns).to_uppercase() == upper)
}

fn find_direct_cable_folder(tree: &Tree, parent: NodeId, ns: &str) -> Option<NodeId> {
    let q_folder = H::q(ns, "Folder");
    tree.children(parent).into_iter().find(|&c| {
        tree.tag(c) == q_folder.as_str()
            && matches!(
                H::folder_name(tree, c, ns).to_uppercase().as_str(),
                "CABLE" | "DISTRIBUTION CABLE"
            )
    })
}

fn create_named_subfolder(tree: &mut Tree, parent: NodeId, ns: &str, title: &str) -> NodeId {
    let folder = tree.create(H::q(ns, "Folder"));
    tree.append_child(parent, folder);
    let name = tree.create(H::q(ns, "name"));
    tree.append_child(folder, name);
    tree.set_text(name, Some(title.to_string()));
    folder
}

/// `dedupe_folder_names` (py:7075) — simpan hanya `<name>` pertama per folder
/// dan kolapskan nama folder pole partner/PLN warisan.
pub fn dedupe_folder_names(tree: &mut Tree, ns: &str) {
    static PARTNER_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static PLN_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let partner_re = PARTNER_RE.get_or_init(|| {
        regex::Regex::new(
            r"\b(?:telkom|tlkm|indihome|linknet|lingnet|linket|linmet|biznet|fmi)\b",
        )
        .expect("static regex")
    });
    let pln_re = PLN_RE.get_or_init(|| regex::Regex::new(r"\b(?:pln|pju)\b").expect("static regex"));

    let q_folder = H::q(ns, "Folder");
    let q_name = H::q(ns, "name");
    for folder in tree.iter_tag(&q_folder) {
        let names: Vec<NodeId> = tree
            .children(folder)
            .into_iter()
            .filter(|&c| tree.tag(c) == q_name.as_str())
            .collect();
        for &extra in names.iter().skip(1) {
            H::drop_subtree(tree, extra);
        }
        let Some(&first) = names.first() else {
            continue;
        };
        let low = match tree.text(first) {
            Some(t) if !t.is_empty() => t.to_lowercase(),
            _ => continue,
        };
        if partner_re.is_match(&low) {
            tree.set_text(first, Some("EXISTING POLE PARTNER".to_string()));
        } else if pln_re.is_match(&low) {
            tree.set_text(first, Some("EXISTING POLE PLN 9-4".to_string()));
        }
    }
}

/// `route_cluster_level_poles` (py:1944) — pindahkan pole langsung di bawah
/// CLUSTER (tanpa LINE group) ke FEEDER/SUBFEEDER berdasarkan jarak anchor pole.
pub fn route_cluster_level_poles(tree: &mut Tree, ns: &str) -> usize {
    static POLE_WORD_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let pole_word_re =
        POLE_WORD_RE.get_or_init(|| regex::Regex::new(r"(?i)\bPOLE\b").expect("static regex"));

    let q_folder = H::q(ns, "Folder");
    let q_pm = H::q(ns, "Placemark");
    let mut cluster = None;
    let mut feeder = None;
    let mut subfeeder = None;
    for folder in tree.iter_tag(&q_folder) {
        let name = H::folder_name(tree, folder, ns).to_uppercase();
        if name == "CLUSTER" && cluster.is_none() {
            cluster = Some(folder);
        } else if name == "FEEDER" && feeder.is_none() {
            feeder = Some(folder);
        } else if name == "SUBFEEDER" && subfeeder.is_none() {
            subfeeder = Some(folder);
        }
    }
    let (Some(cluster), Some(feeder), Some(subfeeder)) = (cluster, feeder, subfeeder) else {
        return 0;
    };
    for child in tree.children(cluster) {
        if tree.tag(child) == q_folder.as_str()
            && line_prefix_re().is_match(H::folder_name(tree, child, ns))
        {
            return 0;
        }
    }

    let style_idx = crate::passes::classify::StyleIdIndex::build(tree, tree.root);
    let mut anchors: Vec<(&'static str, (f64, f64))> = Vec::new();
    for (level, folder) in [("FEEDER", feeder), ("SUBFEEDER", subfeeder)] {
        for pm in tree.findall_from(folder, &q_pm) {
            let Some(xy) = H::point_of(tree, pm, ns) else {
                continue;
            };
            let Some(target_name) =
                crate::passes::classify::classify_pole_target(tree, ns, pm, &style_idx)
            else {
                continue;
            };
            if !pole_word_re.is_match(&target_name) {
                continue;
            }
            anchors.push((level, xy));
        }
    }
    if !anchors.iter().any(|&(lvl, _)| lvl == "FEEDER")
        || !anchors.iter().any(|&(lvl, _)| lvl == "SUBFEEDER")
    {
        return 0;
    }

    let mut moved = 0usize;
    let leaves: Vec<NodeId> = tree
        .children(cluster)
        .into_iter()
        .filter(|&c| tree.tag(c) == q_folder.as_str())
        .collect();
    for leaf in leaves {
        let mut poles: Vec<NodeId> = Vec::new();
        for pm in tree.findall_from(leaf, &q_pm) {
            if H::point_of(tree, pm, ns).is_none() {
                continue;
            }
            let target_name =
                crate::passes::classify::classify_pole_target(tree, ns, pm, &style_idx);
            let is_pole = target_name
                .as_deref()
                .is_some_and(|tn| !tn.is_empty() && pole_word_re.is_match(tn));
            if !is_pole {
                let p_name = H::placemark_name(tree, pm, ns)
                    .map(|s| s.trim().to_lowercase())
                    .unwrap_or_default();
                if !crate::passes::classify::bare_company_pole_name(&p_name) {
                    continue;
                }
            }
            poles.push(pm);
        }
        if poles.is_empty() {
            continue;
        }
        for pm in poles {
            if !tree.is_alive(pm) {
                continue;
            }
            let Some(xy) = H::point_of(tree, pm, ns) else {
                continue;
            };
            let mut best_f: Option<f64> = None;
            let mut best_s: Option<f64> = None;
            for &(level, ax) in &anchors {
                let d = H::haversine_m(xy, ax);
                if level == "FEEDER" {
                    if best_f.is_none_or(|b| d < b) {
                        best_f = Some(d);
                    }
                } else if best_s.is_none_or(|b| d < b) {
                    best_s = Some(d);
                }
            }
            let (Some(d_f), Some(d_s)) = (best_f, best_s) else {
                continue;
            };
            let target = if d_f <= 0.5 * d_s {
                feeder
            } else if d_s <= 0.5 * d_f {
                subfeeder
            } else {
                continue;
            };
            // Samakan py:2039 yang memanggil ulang classify_pole_target sebelum memindah.
            let Some(subfolder_name) =
                crate::passes::classify::classify_pole_target(tree, ns, pm, &style_idx)
            else {
                continue;
            };
            if subfolder_name.is_empty() {
                continue;
            }
            let sub_upper = subfolder_name.to_uppercase();
            let existing = tree.children(target).into_iter().find(|&c| {
                tree.tag(c) == q_folder.as_str()
                    && H::folder_name(tree, c, ns).to_uppercase() == sub_upper
            });
            let dest = match existing {
                Some(d) => d,
                None => H::get_or_create_subfolder(tree, target, ns, &subfolder_name),
            };
            if tree.parent_of(pm).is_none() {
                continue;
            }
            tree.append_child(dest, pm);
            moved += 1;
        }
    }
    moved
}

pub fn move_pole_marker_out_of_fdt_folder(tree: &mut Tree, ns: &str) -> usize {
    super::relocate_b::move_pole_marker_out_of_fdt_folder(tree, ns)
}

/// `route_illegal_feeder_cores` (py:3749) — pindahkan kabel FEEDER ber-core
/// SUBFEEDER/CLUSTER ke level kapasitasnya (CLUSTER hanya jika punya LINE).
pub fn route_illegal_feeder_cores(tree: &mut Tree, ns: &str) -> usize {
    let q_folder = H::q(ns, "Folder");
    let q_pm = H::q(ns, "Placemark");
    let q_ls = H::q(ns, "LineString");
    let mut moved = 0usize;
    let mut cluster_lines: Vec<NodeId> = Vec::new();
    for folder in tree.iter_tag(&q_folder) {
        if H::folder_name(tree, folder, ns).to_uppercase() != "CLUSTER" {
            continue;
        }
        for child in tree.children(folder) {
            if tree.tag(child) == q_folder.as_str()
                && line_prefix_re().is_match(H::folder_name(tree, child, ns))
            {
                cluster_lines.push(child);
            }
        }
    }
    for folder in tree.iter_tag(&q_folder) {
        if H::folder_name(tree, folder, ns).to_uppercase() != "FEEDER" {
            continue;
        }
        let cables: Vec<NodeId> = tree
            .children(folder)
            .into_iter()
            .filter(|&f| {
                tree.tag(f) == q_folder.as_str()
                    && matches!(
                        H::folder_name(tree, f, ns).to_uppercase().as_str(),
                        "CABLE" | "DISTRIBUTION CABLE"
                    )
            })
            .collect();
        if cables.is_empty() {
            continue;
        }
        for cable_folder in cables {
            let pms: Vec<NodeId> = tree
                .children(cable_folder)
                .into_iter()
                .filter(|&c| tree.tag(c) == q_pm.as_str())
                .collect();
            for pm in pms {
                if !tree.is_alive(pm) || tree.find_first_from(pm, &q_ls).is_none() {
                    continue;
                }
                let label = H::placemark_name(tree, pm, ns).unwrap_or("");
                let core = H::cable_core_of(label);
                if core == 0 || CABLE_CORES_FEEDER.contains(&core) {
                    continue;
                }
                let target = if CABLE_CORES_SUBFEEDER.contains(&core) {
                    "SUBFEEDER"
                } else if CABLE_CORES_CLUSTER.contains(&core) && !cluster_lines.is_empty() {
                    "CLUSTER"
                } else {
                    continue;
                };
                let Some(destination) = find_first_folder_upper(tree, ns, target) else {
                    continue;
                };
                let dest_cable = if target == "CLUSTER" {
                    cluster_lines
                        .iter()
                        .find_map(|&line| find_direct_cable_folder(tree, line, ns))
                        .unwrap_or_else(|| {
                            create_named_subfolder(
                                tree,
                                cluster_lines[0],
                                ns,
                                "DISTRIBUTION CABLE",
                            )
                        })
                } else {
                    find_direct_cable_folder(tree, destination, ns)
                        .unwrap_or_else(|| create_named_subfolder(tree, destination, ns, "CABLE"))
                };
                tree.append_child(dest_cable, pm);
                moved += 1;
            }
        }
    }
    moved
}

/// `route_cables_by_capacity` (py:4533) — pindahkan kabel antar-level sesuai
/// kapasitas core hingga stabil (maksimum 4 pass).
pub fn route_cables_by_capacity(tree: &mut Tree, ns: &str) -> usize {
    let q_folder = H::q(ns, "Folder");
    let q_pm = H::q(ns, "Placemark");
    let q_ls = H::q(ns, "LineString");
    let mut moved = 0usize;
    for _ in 0..4 {
        let mut changed = 0usize;
        for cable_folder in tree.iter_tag(&q_folder) {
            let label = H::folder_name(tree, cable_folder, ns).to_uppercase();
            if label != "CABLE" && label != "DISTRIBUTION CABLE" {
                continue;
            }
            let Some(level) = H::level_of_folder(tree, cable_folder, ns) else {
                continue;
            };
            let pms: Vec<NodeId> = tree
                .children(cable_folder)
                .into_iter()
                .filter(|&c| tree.tag(c) == q_pm.as_str())
                .collect();
            for pm in pms {
                if !tree.is_alive(pm) || tree.find_first_from(pm, &q_ls).is_none() {
                    continue;
                }
                let text = H::placemark_name(tree, pm, ns).unwrap_or("");
                let core = H::cable_core_of(text);
                if core == 0 {
                    continue;
                }
                if (level == "FEEDER" && CABLE_CORES_FEEDER.contains(&core))
                    || (level == "SUBFEEDER" && CABLE_CORES_SUBFEEDER.contains(&core))
                    || (level == "CLUSTER" && CABLE_CORES_CLUSTER.contains(&core))
                {
                    continue;
                }
                let target = if CABLE_CORES_FEEDER.contains(&core) {
                    "FEEDER"
                } else if CABLE_CORES_SUBFEEDER.contains(&core) {
                    "SUBFEEDER"
                } else if CABLE_CORES_CLUSTER.contains(&core) {
                    "CLUSTER"
                } else {
                    continue;
                };
                if target == level {
                    continue;
                }
                if target == "CLUSTER" {
                    let has_line = tree.iter_tag(&q_folder).into_iter().any(|c| {
                        H::folder_name(tree, c, ns).to_uppercase() == "CLUSTER"
                            && tree.children(c).into_iter().any(|l| {
                                tree.tag(l) == q_folder.as_str()
                                    && line_prefix_re().is_match(H::folder_name(tree, l, ns))
                            })
                    });
                    if !has_line {
                        continue;
                    }
                }
                let Some(destination) = find_first_folder_upper(tree, ns, target) else {
                    continue;
                };
                let dest_cable = find_direct_cable_folder(tree, destination, ns)
                    .unwrap_or_else(|| create_named_subfolder(tree, destination, ns, "CABLE"));
                tree.append_child(dest_cable, pm);
                changed += 1;
                moved += 1;
            }
        }
        if changed == 0 {
            break;
        }
    }
    moved
}

/// `label_untyped_subducts` (py:3836) — tambahkan ` 40/34` pada nama subduct/HDPE
/// yang belum memiliki ukuran 40/34 maupun 32/28.
pub fn label_untyped_subducts(tree: &mut Tree, ns: &str) -> usize {
    static KW_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static SIZE_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let kw_re = KW_RE.get_or_init(|| {
        regex::Regex::new(r"SUB\s*DUCT|SUBDUCK|HDPE|(?:^|\W)DUCT(?:\W|$)").expect("static regex")
    });
    let size_re = SIZE_RE.get_or_init(|| regex::Regex::new(r"40\D*34|32\D*28").expect("static regex"));

    let q_pm = H::q(ns, "Placemark");
    let q_ls = H::q(ns, "LineString");
    let q_folder = H::q(ns, "Folder");
    let q_name = H::q(ns, "name");
    let mut labelled = 0usize;
    for pm in tree.iter_tag(&q_pm) {
        if tree.find_first_from(pm, &q_ls).is_none() {
            continue;
        }
        let chain: Vec<String> = tree
            .ancestors(pm)
            .into_iter()
            .filter(|&a| tree.tag(a) == q_folder.as_str())
            .map(|a| H::folder_name(tree, a, ns).to_string())
            .collect();
        let name_elem = tree.child(pm, &q_name);
        let pm_name = name_elem.and_then(|n| tree.text(n)).unwrap_or("");
        let text = format!("{} {pm_name}", chain.join(" ")).to_uppercase();
        if !kw_re.is_match(&text) || size_re.is_match(&text) {
            continue;
        }
        let Some(ne) = name_elem else {
            continue;
        };
        let Some(raw) = tree.text(ne) else {
            continue;
        };
        if raw.is_empty() {
            continue;
        }
        let updated = format!("{} 40/34", raw.trim());
        tree.set_text(ne, Some(updated));
        labelled += 1;
    }
    labelled
}

/// `normalize_level_containers` (py:4443) — pindahkan folder material langsung
/// di bawah folder proyek ke wadah level (FEEDER / SUBFEEDER / CLUSTER).
pub fn normalize_level_containers(tree: &mut Tree, ns: &str) -> usize {
    let q_doc = H::q(ns, "Document");
    let q_folder = H::q(ns, "Folder");
    let container = tree.find_first_from(tree.root, &q_doc).unwrap_or(tree.root);
    let project_folders: Vec<NodeId> = tree
        .children(container)
        .into_iter()
        .filter(|&c| tree.tag(c) == q_folder.as_str())
        .collect();
    for project in project_folders {
        let children: Vec<NodeId> = tree
            .children(project)
            .into_iter()
            .filter(|&c| tree.tag(c) == q_folder.as_str())
            .collect();
        let mut levels: HashMap<String, NodeId> = HashMap::new();
        for &child in &children {
            let label = H::folder_name(tree, child, ns).to_uppercase();
            if LEVEL_CONTAINER_NAMES.contains(&label.as_str()) {
                levels.entry(label).or_insert(child);
            }
        }
        for child in children {
            let label = H::folder_name(tree, child, ns).to_uppercase();
            if LEVEL_CONTAINER_NAMES.contains(&label.as_str()) {
                continue;
            }
            let target = levels
                .get("FEEDER")
                .or_else(|| levels.get("SUBFEEDER"))
                .or_else(|| levels.get("CLUSTER"))
                .copied();
            let Some(tgt) = target else {
                continue;
            };
            tree.append_child(tgt, child);
        }
    }
    0
}

/// `move_cluster_material_into_line` (py:4728) — pindahkan folder material daun
/// langsung di bawah CLUSTER ke dalam LINE group (atau gabungkan isinya).
pub fn move_cluster_material_into_line(tree: &mut Tree, ns: &str) -> usize {
    static LINE_FULL_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let line_full_re = LINE_FULL_RE.get_or_init(|| {
        regex::Regex::new(r"(?i)^LINE\s+[A-Z](?:\s+FDT\s+\d+)?$").expect("static regex")
    });

    let q_folder = H::q(ns, "Folder");
    let q_pm = H::q(ns, "Placemark");
    let mut moved = 0usize;
    for cluster in tree.iter_tag(&q_folder) {
        if !tree.is_alive(cluster)
            || H::folder_name(tree, cluster, ns).to_uppercase() != "CLUSTER"
        {
            continue;
        }
        let lines: Vec<NodeId> = tree
            .children(cluster)
            .into_iter()
            .filter(|&c| {
                tree.tag(c) == q_folder.as_str()
                    && line_full_re.is_match(H::folder_name(tree, c, ns))
            })
            .collect();
        if lines.is_empty() {
            continue;
        }
        let children: Vec<NodeId> = tree
            .children(cluster)
            .into_iter()
            .filter(|&c| tree.tag(c) == q_folder.as_str())
            .collect();
        for child in children {
            if !tree.is_alive(child) {
                continue;
            }
            let mut label = H::folder_name(tree, child, ns).to_uppercase();
            if label.is_empty()
                || label == "FDT"
                || label == "EXT FDT"
                || label.starts_with("BOUNDARY")
                || label.starts_with("LINE ")
            {
                continue;
            }
            let has_subfolder = tree
                .children(child)
                .into_iter()
                .any(|c| tree.tag(c) == q_folder.as_str());
            if has_subfolder || tree.find_first_from(child, &q_pm).is_none() {
                continue;
            }
            if label == "HP" {
                label = "HP COVER".to_string();
            }
            if label == "SLACK" || label == "SLACK HANGER" {
                continue;
            }
            let existing = lines.iter().find_map(|&line| {
                tree.children(line).into_iter().find(|&cand| {
                    tree.tag(cand) == q_folder.as_str()
                        && H::folder_name(tree, cand, ns).to_uppercase() == label
                })
            });
            if let Some(ex) = existing {
                for item in tree.children(child) {
                    tree.append_child(ex, item);
                }
                H::drop_subtree(tree, child);
            } else {
                tree.append_child(lines[0], child);
            }
            moved += 1;
        }
    }
    moved
}

/// `remove_all_empty_folders` (py:6442) — buang folder tanpa placemark &
/// tanpa subfolder; pre-order dibalik (anak sebelum induk) supaya folder
/// yang dikosongkan anaknya tertangkap dalam satu pass.
pub fn remove_all_empty_folders(tree: &mut Tree, ns: &str) {
    let q_folder = H::q(ns, "Folder");
    let q_pm = H::q(ns, "Placemark");
    let root_id = tree.root;
    let folders = tree.findall_from(root_id, &q_folder);
    for folder in folders.into_iter().rev() {
        let has_pm = tree.find_first_from(folder, &q_pm).is_some();
        let has_sub = tree
            .children(folder)
            .into_iter()
            .any(|c| tree.tag(c) == q_folder.as_str());
        if !has_pm && !has_sub {
            tree.remove(folder);
        }
    }
}

/// `drop_default_named_twins` (py:4483) — buang titik GeoFlow tak bernama
/// (`01[01:Point]`) yang berada < 1 m dari aset bernama.
pub fn drop_default_named_twins(tree: &mut Tree, ns: &str) -> usize {
    static DEFAULT_NAME_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let default_re = DEFAULT_NAME_RE
        .get_or_init(|| regex::Regex::new(r"(?i)^\d+\[\d+:Point\]$").expect("static regex"));

    let q_pm = H::q(ns, "Placemark");
    let mut named_points: Vec<(f64, f64)> = Vec::new();
    let mut defaults: Vec<(NodeId, (f64, f64))> = Vec::new();
    for pm in tree.iter_tag(&q_pm) {
        let Some(xy) = H::point_of(tree, pm, ns) else {
            continue;
        };
        let label = H::placemark_name(tree, pm, ns).unwrap_or("").trim();
        if default_re.is_match(label) {
            defaults.push((pm, xy));
        } else {
            named_points.push(xy);
        }
    }

    let near = |a: (f64, f64), b: (f64, f64)| -> f64 {
        let dx = (b.0 - a.0) * 111320.0 * ((a.1 + b.1) / 2.0).to_radians().cos();
        let dy = (b.1 - a.1) * 110540.0;
        dx.hypot(dy)
    };

    let mut removed = 0usize;
    for (pm, xy) in defaults {
        if !named_points.iter().any(|&other| near(xy, other) < 1.0) {
            continue;
        }
        if !tree.is_alive(pm) || tree.parent_of(pm).is_none() {
            continue;
        }
        H::drop_subtree(tree, pm);
        removed += 1;
    }
    removed
}

/// `remove_duplicates` (py:3910) — hapus placemark Point duplikat (nama+icon,
/// <= 2 m) dan LineString duplikat (nama+warna+himpunan koordinat 6-desimal).
pub fn remove_duplicates(tree: &mut Tree, ns: &str) -> (usize, usize) {
    const DUP_POINT_TOLERANCE_M: f64 = 2.0;

    let q_pm = H::q(ns, "Placemark");
    let q_point = H::q(ns, "Point");
    let q_line = H::q(ns, "LineString");
    let q_coords = H::q(ns, "coordinates");
    let style_idx = crate::passes::classify::StyleIdIndex::build(tree, tree.root);

    let mut point_seen: HashMap<(String, String), Vec<(f64, f64)>> = HashMap::new();
    let mut line_seen: std::collections::HashSet<(
        String,
        String,
        std::collections::BTreeSet<(i64, i64)>,
    )> = std::collections::HashSet::new();
    let mut dup_points = 0usize;
    let mut dup_lines = 0usize;

    for pm in tree.findall_from(tree.root, &q_pm) {
        if !tree.is_alive(pm) {
            continue;
        }
        let name = H::placemark_name(tree, pm, ns)
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        let (orig_line_color, icon_href) =
            crate::passes::classify::resolve_original_style(tree, ns, pm, &style_idx);

        let mut is_duplicate = false;

        if let Some(pt) = tree.find_first_from(pm, &q_point) {
            if let Some(coord_elem) = tree.child(pt, &q_coords) {
                if let Some(t) = tree.text(coord_elem).filter(|s| !s.is_empty()) {
                    let coords = H::parse_coords(t);
                    if let Some(&c0) = coords.first() {
                        let base = (name.clone(), icon_href.unwrap_or_default());
                        let cands = point_seen.entry(base).or_default();
                        if cands
                            .iter()
                            .any(|&cand| (cand.0 - c0.0).hypot(cand.1 - c0.1) * 111000.0 <= DUP_POINT_TOLERANCE_M)
                        {
                            is_duplicate = true;
                            dup_points += 1;
                        } else {
                            cands.push(c0);
                        }
                    }
                }
            }
        }

        if let Some(ls) = tree.find_first_from(pm, &q_line) {
            if let Some(coord_elem) = tree.child(ls, &q_coords) {
                if let Some(t) = tree.text(coord_elem).filter(|s| !s.is_empty()) {
                    let coords = H::parse_coords(t);
                    if coords.len() >= 2 {
                        let sig: std::collections::BTreeSet<(i64, i64)> = coords
                            .into_iter()
                            .map(|(x, y)| {
                                (
                                    H::py_round(x * 1_000_000.0),
                                    H::py_round(y * 1_000_000.0),
                                )
                            })
                            .collect();
                        let key = (name, orig_line_color.unwrap_or_default(), sig);
                        if !line_seen.insert(key) {
                            is_duplicate = true;
                            dup_lines += 1;
                        }
                    }
                }
            }
        }

        if is_duplicate && tree.parent_of(pm).is_some() {
            H::drop_subtree(tree, pm);
        }
    }

    (dup_points, dup_lines)
}

/// `dedup_slack_hangers` (py:3976) — deduplikasi slack hanger berjarak <= 1 m
/// dengan prioritas mempertahankan hanger berkolokasi anchor, di LINE, ber-ikon target.
pub fn dedup_slack_hangers(tree: &mut Tree, ns: &str) -> usize {
    const DUP_TOL_M: f64 = 1.0;
    const COLOC_M: f64 = 1.0;

    let q_pm = H::q(ns, "Placemark");
    let q_point = H::q(ns, "Point");
    let q_folder = H::q(ns, "Folder");
    let q_coords = H::q(ns, "coordinates");
    let q_name = H::q(ns, "name");
    let style_idx = crate::passes::classify::StyleIdIndex::build(tree, tree.root);

    let folder_names = |tree: &Tree, pm: NodeId| -> Vec<String> {
        let mut out = Vec::new();
        for anc in tree.ancestors(pm) {
            if tree.tag(anc) == q_folder.as_str() {
                if let Some(fn_el) = tree.child(anc, &q_name) {
                    if let Some(t) = tree.text(fn_el).filter(|s| !s.is_empty()) {
                        out.push(t.trim().to_string());
                    }
                }
            }
        }
        out
    };

    let is_slack = |tree: &Tree, pm: NodeId| -> bool {
        let nm = tree
            .child(pm, &q_name)
            .and_then(|n| tree.text(n))
            .filter(|s| !s.is_empty())
            .map(|s| s.trim().to_lowercase())
            .unwrap_or_default();
        if nm.contains("slack") {
            return true;
        }
        folder_names(tree, pm)
            .into_iter()
            .any(|f| f.to_lowercase().contains("slack"))
    };

    let mut anchor_pts: Vec<(f64, f64)> = Vec::new();
    for a_pm in tree.findall_from(tree.root, &q_pm) {
        if tree.find_first_from(a_pm, &q_point).is_none() || is_slack(tree, a_pm) {
            continue;
        }
        let fs = folder_names(tree, a_pm);
        if !fs.iter().any(|f| {
            matches!(
                f.trim().to_uppercase().as_str(),
                "FAT" | "FDT" | "JOINT CLOSURE"
            )
        }) {
            continue;
        }
        // Samakan py:4026 yang membaca child langsung <coordinates> pada Placemark.
        let Some(ce) = tree.child(a_pm, &q_coords) else {
            continue;
        };
        let Some(ct) = tree.text(ce).filter(|s| !s.is_empty()) else {
            continue;
        };
        if let Some(&c0) = H::parse_coords(ct).first() {
            anchor_pts.push(c0);
        }
    }

    let anchor_of = |x: f64, y: f64| -> Option<usize> {
        let mut best: Option<usize> = None;
        let mut best_d: Option<f64> = None;
        for (idx, &(ax, ay)) in anchor_pts.iter().enumerate() {
            let d = (ax - x).hypot(ay - y) * 111000.0;
            if d <= COLOC_M && best_d.is_none_or(|b| d < b) {
                best = Some(idx);
                best_d = Some(d);
            }
        }
        best
    };

    let mut groups: Vec<((f64, f64), Vec<(NodeId, Option<usize>)>)> = Vec::new();
    for pm in tree.findall_from(tree.root, &q_pm) {
        let Some(pt) = tree.find_first_from(pm, &q_point) else {
            continue;
        };
        if !is_slack(tree, pm) {
            continue;
        }
        let Some(ce) = tree.child(pt, &q_coords) else {
            continue;
        };
        let Some(ct) = tree.text(ce).filter(|s| !s.is_empty()) else {
            continue;
        };
        let coords = H::parse_coords(ct);
        let Some(&(x, y)) = coords.first() else {
            continue;
        };
        let a_idx = anchor_of(x, y);
        let mut joined = false;
        for ((gx, gy), members) in &mut groups {
            let d = (*gx - x).hypot(*gy - y) * 111000.0;
            if d > DUP_TOL_M {
                continue;
            }
            let other = members[0].1;
            let same_anchor = a_idx.is_none() || other.is_none() || a_idx == other;
            if same_anchor || d < COLOC_M {
                members.push((pm, a_idx));
                joined = true;
                break;
            }
        }
        if !joined {
            groups.push(((x, y), vec![(pm, a_idx)]));
        }
    }

    let mut removed = 0usize;
    for (_, members) in groups {
        if members.len() < 2 {
            continue;
        }
        let mut ranked: Vec<((u8, u8, u8), NodeId)> = members
            .into_iter()
            .map(|(pm, anchor_idx)| {
                let names = folder_names(tree, pm);
                let in_line = names.iter().any(|f| line_prefix_re().is_match(f));
                let (_, icon) =
                    crate::passes::classify::resolve_original_style(tree, ns, pm, &style_idx);
                let icon_leaf = icon
                    .as_deref()
                    .unwrap_or("")
                    .rsplit('/')
                    .next()
                    .unwrap_or("");
                let key = (
                    if anchor_idx.is_some() { 0 } else { 1 },
                    if in_line { 0 } else { 1 },
                    if icon_leaf == "target.png" { 0 } else { 1 },
                );
                (key, pm)
            })
            .collect();
        ranked.sort_by_key(|&(k, _)| k);
        for &(_, pm) in &ranked[1..] {
            if tree.is_alive(pm) && tree.parent_of(pm).is_some() {
                H::drop_subtree(tree, pm);
                removed += 1;
            }
        }
    }
    removed
}

fn default_cable_label(tree: &Tree, pm: NodeId, ns: &str, paths: &[String]) -> (String, String) {
    static CABLE_KW_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static DIST_KW_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static SEC_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static CORE_VAL_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static DESC_CORE_A_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static DESC_CORE_B_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();

    let cable_kw_re =
        CABLE_KW_RE.get_or_init(|| regex::Regex::new(r"(?i)\b(?:CABLE|KABEL)\b").expect("static regex"));
    let dist_kw_re = DIST_KW_RE
        .get_or_init(|| regex::Regex::new(r"(?i)\b(?:DISTRIBUTION|DISTRIBUSI)\b").expect("static regex"));
    let sec_re = SEC_RE.get_or_init(|| regex::Regex::new(r"S(\d{1,2})").expect("static regex"));
    let core_val_re = CORE_VAL_RE.get_or_init(|| {
        regex::Regex::new(r"(?i)^(\d{1,3})\s*(?:C|CORE|CORES|F)?$").expect("static regex")
    });
    let desc_core_a_re = DESC_CORE_A_RE
        .get_or_init(|| regex::Regex::new(r"(?i)\b(\d{1,3})\s*(?:c|cores?|f)\b").expect("static regex"));
    let desc_core_b_re = DESC_CORE_B_RE.get_or_init(|| {
        regex::Regex::new(r"(?i)\bcore(?:\s+count)?\s*[:=]?\s+(\d{1,3})\b").expect("static regex")
    });

    let cable_paths: Vec<&str> = paths
        .iter()
        .map(String::as_str)
        .filter(|p| cable_kw_re.is_match(p))
        .collect();
    if cable_paths.is_empty() {
        return (String::new(), String::new());
    }
    let context = cable_paths.join(" / ");
    let mut base = if dist_kw_re.is_match(&context) {
        "DISTRIBUTION CABLE".to_string()
    } else {
        "CABLE".to_string()
    };
    let projects = H::extract_segment_codes(&context);
    if projects.len() == 1 {
        base.push(' ');
        base.push_str(&projects[0]);
    }
    let upper = context.to_uppercase();
    let mut sections: std::collections::HashSet<String> = std::collections::HashSet::new();
    for caps in sec_re.captures_iter(&upper) {
        let Some(m) = caps.get(0) else {
            continue;
        };
        let prev_ok = m.start() == 0
            || upper[..m.start()]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_whitespace() || matches!(c, '/' | '-'));
        let next_ok = m.end() == upper.len()
            || upper[m.end()..]
                .chars()
                .next()
                .is_some_and(|c| c.is_whitespace() || matches!(c, '/' | '-' | '('));
        if prev_ok && next_ok {
            if let Some(d) = caps.get(1) {
                sections.insert(d.as_str().to_string());
            }
        }
    }
    if sections.len() == 1 {
        if let Some(sec) = sections.iter().next() {
            base.push_str(" S");
            base.push_str(sec);
        }
    }
    let mut evidence = format!("Source cable folder: {}", cable_paths.join(" | "));
    let mut cores: std::collections::HashSet<u32> = std::collections::HashSet::new();
    let mut core_evidence: Vec<String> = Vec::new();
    for key in [
        "CORE",
        "Core",
        "core",
        "CORE_COUNT",
        "CoreCount",
        "CABLE_CORE",
        "CableCore",
    ] {
        for value in H::naming_values(tree, pm, ns, key) {
            if let Some(caps) = core_val_re.captures(&value) {
                if let Ok(c) = caps[1].parse::<u32>() {
                    cores.insert(c);
                    core_evidence.push(format!("{key}: {value}"));
                }
            }
        }
    }
    let description = H::placemark_description(tree, pm, ns);
    for caps in desc_core_a_re.captures_iter(&description) {
        if let Ok(c) = caps[1].parse::<u32>() {
            cores.insert(c);
            core_evidence.push(format!("description: {}", &caps[0]));
        }
    }
    for caps in desc_core_b_re.captures_iter(&description) {
        if let Ok(c) = caps[1].parse::<u32>() {
            cores.insert(c);
            core_evidence.push(format!("description: {}", &caps[0]));
        }
    }
    if cores.len() == 1 {
        if let Some(&c) = cores.iter().next() {
            if FTTH_CABLE_CORES_PY.contains(&c) {
                base.push_str(&format!(" {c}C"));
                evidence.push_str("; ");
                evidence.push_str(&core_evidence.join("; "));
            }
        }
    }
    (base, evidence)
}

/// `_default_geometry_source_paths` (py:7725) — rekam jejak folder sumber untuk
/// placemark bernaman `Untitled Polygon` / `Untitled Path` (opsional ditulis ke ExtendedData).
pub fn default_geometry_source_paths(
    tree: &mut Tree,
    ns: &str,
    persist: bool,
) -> HashMap<NodeId, Vec<String>> {
    let q_pm = H::q(ns, "Placemark");
    let q_folder = H::q(ns, "Folder");
    let q_ext = H::q(ns, "ExtendedData");
    let q_data = H::q(ns, "Data");
    let q_val = H::q(ns, "value");

    let mut paths: HashMap<NodeId, Vec<String>> = HashMap::new();
    for pm in tree.iter_tag(&q_pm) {
        let nm = H::placemark_name(tree, pm, ns)
            .unwrap_or("")
            .trim()
            .to_lowercase();
        if nm != "untitled polygon" && nm != "untitled path" {
            continue;
        }
        let mut saved = H::naming_values(tree, pm, ns, "NamingSourceFolderPath");
        if saved.is_empty() {
            saved = H::naming_values(tree, pm, ns, "OriginalFolderPath");
        }
        if saved.is_empty() {
            let parts: Vec<String> = tree
                .ancestors(pm)
                .into_iter()
                .rev()
                .filter(|&f| tree.tag(f) == q_folder.as_str())
                .map(|f| H::folder_name(tree, f, ns).to_string())
                .collect();
            let joined = parts.join(" / ");
            saved = vec![if joined.is_empty() {
                "(root)".to_string()
            } else {
                joined
            }];
        }
        if persist && H::naming_values(tree, pm, ns, "NamingSourceFolderPath").is_empty() {
            let ext = match tree.child(pm, &q_ext) {
                Some(e) => e,
                None => {
                    let e = tree.create(q_ext.clone());
                    tree.append_child(pm, e);
                    e
                }
            };
            for value in &saved {
                let data = tree.create(q_data.clone());
                tree.append_child(ext, data);
                tree.set(data, "name", "NamingSourceFolderPath");
                let val_el = tree.create(q_val.clone());
                tree.append_child(data, val_el);
                tree.set_text(val_el, Some(value.clone()));
            }
        }
        paths.insert(pm, saved);
    }
    paths
}

/// `name_default_geometries` (py:7748) — beri nama deterministik pada placemark
/// `Untitled Polygon` / `Untitled Path` dan tulis metadata provenance ke ExtendedData.
pub fn name_default_geometries(
    tree: &mut Tree,
    ns: &str,
    source_paths: &HashMap<NodeId, Vec<String>>,
) {
    static PARENS_TAIL_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static SEC_TOKEN_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static FAT_TOKEN_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static ORIG_IGNORE_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();

    let parens_tail_re =
        PARENS_TAIL_RE.get_or_init(|| regex::Regex::new(r"\s*\(\d+\)\s*$").expect("static regex"));
    let sec_token_re =
        SEC_TOKEN_RE.get_or_init(|| regex::Regex::new(r"(?i)^S\d{1,2}$").expect("static regex"));
    let fat_token_re =
        FAT_TOKEN_RE.get_or_init(|| regex::Regex::new(r"(?i)^A\d{2}$").expect("static regex"));
    let orig_ignore_re = ORIG_IGNORE_RE.get_or_init(|| {
        regex::Regex::new(r"(?i)^(?:(?:Untitled|New) (?:Polygon|Path|Placemark)|No Name)$")
            .expect("static regex")
    });

    let q_pm = H::q(ns, "Placemark");
    let q_name = H::q(ns, "name");
    let q_coords = H::q(ns, "coordinates");
    let q_ext = H::q(ns, "ExtendedData");
    let q_data = H::q(ns, "Data");
    let q_val = H::q(ns, "value");

    let mut used: std::collections::HashSet<String> = tree
        .iter_tag(&q_pm)
        .into_iter()
        .map(|p| H::placemark_name(tree, p, ns).unwrap_or("").trim().to_lowercase())
        .collect();

    let mut candidates: Vec<(NodeId, (Vec<String>, Vec<String>, String))> = Vec::new();
    for pm in tree.iter_tag(&q_pm) {
        let nm = H::placemark_name(tree, pm, ns)
            .unwrap_or("")
            .trim()
            .to_lowercase();
        if nm != "untitled polygon" && nm != "untitled path" {
            continue;
        }
        let mut sp = source_paths.get(&pm).cloned().unwrap_or_default();
        sp.sort();
        let coords_key: Vec<String> = tree
            .findall_from(pm, &q_coords)
            .into_iter()
            .map(|c| {
                tree.text(c)
                    .unwrap_or("")
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect();
        let id_key = tree.get(pm, "id").unwrap_or("").to_string();
        candidates.push((pm, (sp, coords_key, id_key)));
    }
    candidates.sort_by(|a, b| a.1.cmp(&b.1));

    let mut renamed = 0usize;
    for (pm, _) in candidates {
        let Some(name_id) = tree.child(pm, &q_name) else {
            continue;
        };
        let orig_name_raw = tree.text(name_id).unwrap_or("").to_string();
        let default = orig_name_raw.trim().to_lowercase();
        if default != "untitled polygon" && default != "untitled path" {
            continue;
        }
        let kind = if default == "untitled polygon" {
            "Polygon"
        } else {
            "LineString"
        };
        if tree.find_first_from(pm, &H::q(ns, kind)).is_none() {
            continue;
        }
        let has_other = ["Point", "LineString", "Polygon"]
            .into_iter()
            .filter(|&other| other != kind)
            .any(|other| tree.find_first_from(pm, &H::q(ns, other)).is_some());
        if has_other {
            continue;
        }
        let paths: &[String] = source_paths.get(&pm).map(Vec::as_slice).unwrap_or(&[]);
        let mut boundaries: std::collections::HashSet<String> = std::collections::HashSet::new();
        for path in paths {
            for part in path.split('/') {
                let up = part.trim().to_uppercase();
                if matches!(
                    up.as_str(),
                    "BOUNDARY CLUSTER" | "BOUNDARY FAT" | "BOUNDARY INFO"
                ) {
                    boundaries.insert(up);
                }
            }
        }
        let boundary = if boundaries.len() == 1 {
            boundaries.into_iter().next().unwrap_or_default()
        } else {
            String::new()
        };
        let mut base = if boundary.is_empty() {
            "POLYGON".to_string()
        } else {
            boundary.clone()
        };
        let mut evidence = if boundary.is_empty() {
            "Polygon geometry".to_string()
        } else {
            boundary
        };
        let mut associations: std::collections::HashSet<(String, String)> =
            std::collections::HashSet::new();
        for path in paths {
            let tokens: Vec<String> = path
                .split('/')
                .map(|part| parens_tail_re.replace(part.trim(), "").into_owned())
                .collect();
            for pair in tokens.windows(2) {
                if sec_token_re.is_match(&pair[0]) && fat_token_re.is_match(&pair[1]) {
                    associations.insert((pair[0].to_uppercase(), pair[1].to_uppercase()));
                }
            }
        }
        if kind == "Polygon" && associations.len() == 1 {
            if let Some((section, fat)) = associations.into_iter().next() {
                base = format!("BOUNDARY FAT {section} / {fat}");
                evidence = format!("Source folder: {}", paths.join(" | "));
            }
        }
        let originals: Vec<String> = H::naming_values(tree, pm, ns, "OriginalItemName")
            .into_iter()
            .filter(|v| !orig_ignore_re.is_match(v))
            .collect();
        if kind == "LineString" {
            let (b, e) = default_cable_label(tree, pm, ns, paths);
            base = b;
            evidence = e;
            if base.is_empty() && originals.len() != 1 {
                continue;
            }
        }
        let mut method = "generated-description";
        let mut new_name = if originals.len() == 1 {
            originals[0].clone()
        } else {
            String::new()
        };
        if !new_name.is_empty() && !used.contains(&new_name.to_lowercase()) {
            method = "source-name";
            evidence = format!("OriginalItemName: {new_name}");
        } else {
            if !new_name.is_empty() {
                base = new_name.clone();
                evidence = format!("OriginalItemName collision: {new_name}");
            }
            let mut index = 1usize;
            new_name = format!("{base} (generated {index:03})");
            while used.contains(&new_name.to_lowercase()) {
                index += 1;
                new_name = format!("{base} (generated {index:03})");
            }
        }
        let ext = match tree.child(pm, &q_ext) {
            Some(e) => e,
            None => {
                let e = tree.create(q_ext.clone());
                tree.append_child(pm, e);
                e
            }
        };
        for (key, value) in [
            ("NamingOriginalName", orig_name_raw.as_str()),
            ("NamingMethod", method),
            ("NamingEvidence", evidence.as_str()),
            ("NamingAssignedName", new_name.as_str()),
        ] {
            let data = tree.create(q_data.clone());
            tree.append_child(ext, data);
            tree.set(data, "name", key);
            let val_el = tree.create(q_val.clone());
            tree.append_child(data, val_el);
            tree.set_text(val_el, Some(value.to_string()));
        }
        tree.set_text(name_id, Some(new_name.clone()));
        used.insert(new_name.to_lowercase());
        renamed += 1;
    }
    let _ = renamed;
}
