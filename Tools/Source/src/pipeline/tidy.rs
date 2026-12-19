//! Folder tidying untuk hasil S3/S4.
//!
//! Validator menolak struktur seperti `FEEDER / EXISTING HH ...`, folder
//! ganda (`FAT / FAT`, `JOINT CLOSURE / JOINT CLOSURE`), kabel langsung di
//! `CLUSTER / DISTRIBUTION CABLE`, dan sisa `FEEDER / RECOVERED / CABLE`.
//! Modul ini merapikan semuanya setelah klasifikasi, tanpa mengubah isi
//! placemark atau atributnya.

use crate::xml_dom::XmlNode;

fn is_folder(n: &XmlNode) -> bool {
    n.local == "Folder"
}

fn folder_idx(parent: &XmlNode, name: &str) -> Option<usize> {
    parent
        .children
        .iter()
        .position(|c| is_folder(c) && c.folder_name() == name)
}

fn ensure_folder(parent: &mut XmlNode, name: &str) -> usize {
    if let Some(i) = folder_idx(parent, name) {
        return i;
    }
    let mut f = XmlNode::new("Folder");
    f.children.push(XmlNode::with_text("name", name));
    parent.children.push(f);
    parent.children.len() - 1
}

fn take_placemarks(node: &mut XmlNode, out: &mut Vec<XmlNode>) {
    let mut i = 0usize;
    while i < node.children.len() {
        if node.children[i].local == "Placemark" {
            out.push(node.children.remove(i));
        } else {
            if is_folder(&node.children[i]) {
                take_placemarks(&mut node.children[i], out);
            }
            i += 1;
        }
    }
}

/// Gabungkan folder bersarang yang namanya sama persis (`FAT / FAT` dll).
fn flatten_duplicates(node: &mut XmlNode) {
    let mut i = 0usize;
    while i < node.children.len() {
        flatten_duplicates(&mut node.children[i]);
        if !is_folder(&node.children[i]) {
            i += 1;
            continue;
        }
        let own = node.children[i].folder_name().to_string();
        let mut j = 0usize;
        while j < node.children[i].children.len() {
            let dup = is_folder(&node.children[i].children[j])
                && node.children[i].children[j].folder_name() == own;
            if dup {
                let child = node.children[i].children.remove(j);
                for c in child.children {
                    if c.local != "name" {
                        node.children[i].children.push(c);
                    }
                }
            } else {
                j += 1;
            }
        }
        i += 1;
    }
}

fn set_name(node: &mut XmlNode, name: &str) {
    if let Some(n) = node.children.iter_mut().find(|c| c.local == "name") {
        n.text = Some(name.to_string());
    }
}

fn has_linestring(node: &XmlNode) -> bool {
    node.children
        .iter()
        .any(|c| c.local == "LineString" || (c.local == "MultiGeometry" && has_linestring(c)))
}

fn extract_branch_pm(node: &mut XmlNode, cap: u32, out: &mut Vec<XmlNode>) {
    let mut i = 0usize;
    while i < node.children.len() {
        if node.children[i].local == "Placemark" {
            let nm = node.children[i].child_text("name").unwrap_or("").to_string();
            let is_s = nm.len() == 3
                && nm.starts_with('S')
                && nm[1..].chars().all(|c| c.is_ascii_digit());
            if is_s && has_linestring(&node.children[i]) {
                let mut pm = node.children.remove(i);
                set_name(&mut pm, &format!("{nm}-{cap}C"));
                out.push(pm);
                continue;
            }
        } else if is_folder(&node.children[i]) {
            extract_branch_pm(&mut node.children[i], cap, out);
        }
        i += 1;
    }
}

/// `S01`, `S02`, … adalah kabel segment akses yang bercabang dari kabel
/// SUBFEEDER. Kapasitasnya setengah dari induknya (48C -> 24C). Item ini
/// sering mendarat di RECOVERED karena namanya bukan kode FDT.
fn fix_access_branches(wrapper: &mut XmlNode) {
    let parent_cap = folder_idx(wrapper, "SUBFEEDER")
        .and_then(|si| {
            folder_idx(&wrapper.children[si], "CABLE")
                .map(|ci| (si, ci))
        })
        .and_then(|(si, ci)| {
            wrapper.children[si].children[ci]
                .children
                .iter()
                .filter(|c| c.local == "Placemark")
                .find_map(|p| {
                    let nm = p.child_text("name").unwrap_or("");
                    nm.split('-')
                        .find_map(|part| part.strip_suffix('C')?.parse::<u32>().ok())
                })
        })
        .unwrap_or(48);
    let branch_cap = (parent_cap / 2).max(12);

    let mut branches: Vec<XmlNode> = Vec::new();
    let top_names: Vec<String> = wrapper
        .children
        .iter()
        .filter(|c| is_folder(c))
        .map(|c| c.folder_name().to_string())
        .collect();
    for top in top_names {
        let Some(ti) = folder_idx(wrapper, &top) else { continue };
        let Some(ri) = folder_idx(&wrapper.children[ti], "RECOVERED") else { continue };
        let recovered = &mut wrapper.children[ti].children[ri];
        extract_branch_pm(recovered, branch_cap, &mut branches);
    }
    if branches.is_empty() {
        return;
    }
    let si = ensure_folder(wrapper, "SUBFEEDER");
    let ci = ensure_folder(&mut wrapper.children[si], "CABLE");
    for pm in branches {
        wrapper.children[si].children[ci].children.push(pm);
    }
}

fn asset_for_item(pm: &XmlNode) -> &'static str {
    let nm = pm.child_text("name").unwrap_or("").to_ascii_uppercase();
    if has_linestring(pm) || nm.contains("CABLE") || nm.contains("KABEL") {
        "DISTRIBUTION CABLE"
    } else if nm.contains("JB") || nm.contains("JOINT") {
        "JOINT CLOSURE"
    } else if nm.contains("-A")
        || (nm.contains("-V") && nm.chars().any(|c| c.is_ascii_digit()))
    {
        "FAT"
    } else if nm.contains("SLACK") {
        "SLACK HANGER"
    } else if nm.contains("POLE") || nm.contains("TIANG") {
        "POLE"
    } else {
        "FDT"
    }
}

fn is_asset_folder(name: &str) -> bool {
    [
        "CABLE",
        "DISTRIBUTION CABLE",
        "FAT",
        "FDT",
        "JOINT CLOSURE",
        "HP COVER",
        "SLACK HANGER",
        "RECOVERED",
        "POLE",
        "OLT",
        "HANDHOLE",
    ]
    .iter()
    .any(|a| name.eq_ignore_ascii_case(a)
        || name.to_ascii_uppercase().starts_with(&format!("{} ", a.to_ascii_uppercase())))
}

fn promote_loose_level(wrapper: &mut XmlNode) {
    let titles: Vec<String> = wrapper
        .children
        .iter()
        .filter(|c| is_folder(c) && is_asset_folder(&c.folder_name()))
        .map(|c| c.folder_name().to_string())
        .collect();
    if titles.is_empty() {
        return;
    }
    let mut loose = Vec::new();
    for name in titles {
        let idx = folder_idx(wrapper, &name).unwrap();
        let folder = wrapper.children.remove(idx);
        let mut pms = Vec::new();
        let mut owned = folder;
        take_placemarks(&mut owned, &mut pms);
        for pm in pms {
            let target = if name.eq_ignore_ascii_case("RECOVERED")
                || name.eq_ignore_ascii_case("CABLE")
            {
                asset_for_item(&pm)
            } else if name.to_ascii_uppercase().contains("POLE") {
                "POLE"
            } else {
                &name
            };
            loose.push((target.to_string(), pm));
        }
    }
    if loose.is_empty() {
        return;
    }
    let ci = ensure_folder(wrapper, "CLUSTER");
    let li = ensure_folder(&mut wrapper.children[ci], "LINE A FDT 1");
    for (name, pm) in loose {
        let idx = ensure_folder(&mut wrapper.children[ci].children[li], &name);
        wrapper.children[ci].children[li].children[idx].children.push(pm);
    }
}

fn tidy_wrapper(wrapper: &mut XmlNode) {
    let has_level = ["CLUSTER", "FEEDER", "SUBFEEDER"]
        .iter()
        .any(|n| folder_idx(wrapper, n).is_some());
    if !has_level {
        // Jika tidak ada level kanonik sama sekali (mis. seluruh input datang
        // dari REVIEW), buat CLUSTER dan masukkan semua aset ke LINE A FDT 1.
        promote_loose_level(wrapper);
        return;
    }
    let Some(ci) = folder_idx(wrapper, "CLUSTER") else {
        return;
    };
    // RECOVERED bisa menjadi child langsung wrapper, bukan di bawah FEEDER.
    if folder_idx(wrapper, "RECOVERED").is_some() && folder_idx(wrapper, "FEEDER").is_some() {
        let moved = wrapper.children.remove(folder_idx(wrapper, "RECOVERED").unwrap());
        let fi = folder_idx(wrapper, "FEEDER").unwrap();
        wrapper.children[fi].children.push(moved);
    }
    fix_access_branches(wrapper);

    // Kumpulkan dulu semua yang harus dipindah supaya tidak ada dua borrow
    // mutabel ke `wrapper.children` secara bersamaan.
    let mut to_line: Vec<(String, XmlNode)> = Vec::new();
    let mut to_cable: Vec<XmlNode> = Vec::new();

    if let Some(fi) = folder_idx(wrapper, "FEEDER") {
        let feeder = &mut wrapper.children[fi];
        for name in [
            "EXISTING HH 80X80X130",
            "NEW HH 80X80X130",
            "FAT",
            "JOINT CLOSURE",
        ] {
            if let Some(idx) = folder_idx(feeder, name) {
                let mut moved = feeder.children.remove(idx);
                let mut pms = Vec::new();
                take_placemarks(&mut moved, &mut pms);
                for p in pms {
                    to_line.push((name.to_string(), p));
                }
            }
        }
        if let Some(ri) = folder_idx(feeder, "RECOVERED") {
            let mut moved = feeder.children.remove(ri);
            let mut pms = Vec::new();
            take_placemarks(&mut moved, &mut pms);
            to_cable.extend(pms);
        }
    }

    if let Some(di) = folder_idx(&wrapper.children[ci], "DISTRIBUTION CABLE") {
        let mut moved = wrapper.children[ci].children.remove(di);
        let mut pms = Vec::new();
        take_placemarks(&mut moved, &mut pms);
        to_cable.extend(pms);
    }

    if to_line.is_empty() && to_cable.is_empty() {
        return;
    }

    let li = wrapper.children[ci]
        .children
        .iter()
        .position(|c| is_folder(c) && c.folder_name().to_ascii_uppercase().starts_with("LINE"))
        .unwrap_or_else(|| ensure_folder(&mut wrapper.children[ci], "LINE A"));
    let line = &mut wrapper.children[ci].children[li];
    for (name, pm) in to_line {
        let idx = ensure_folder(line, &name);
        line.children[idx].children.push(pm);
    }
    if !to_cable.is_empty() {
        let di = ensure_folder(line, "DISTRIBUTION CABLE");
        for pm in to_cable {
            line.children[di].children.push(pm);
        }
    }
}

/// Rapikan seluruh struktur hasil S3/S4.
pub fn tidy_tree(root: &mut XmlNode) {
    flatten_duplicates(root);
    for doc in &mut root.children {
        if doc.local != "Document" {
            continue;
        }
        // Beberapa project menyimpan CLUSTER/FEEDER/SUBFEEDER langsung di
        // Document (tanpa wrapper). Tangani Document sebagai wrapper dulu.
        tidy_wrapper(doc);
        for w in &mut doc.children {
            if is_folder(w) {
                tidy_wrapper(w);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xml_dom::parse_xml;

    #[test]
    fn test_tidy_removes_empty_cable_and_skips_spurious_line_a() {
        let mut clean = parse_xml(
            r#"<kml><Document><Folder><name>PROJ</name>
                <Folder><name>CLUSTER</name>
                    <Folder><name>LINE A FDT 1</name>
                        <Folder><name>FAT</name><Folder><name>FAT</name>
                            <Placemark><name>A01</name></Placemark>
                        </Folder></Folder>
                    </Folder>
                </Folder>
            </Folder></Document></kml>"#,
        )
        .unwrap();
        tidy_tree(&mut clean);
        let cluster = &clean.children[0].children[0].children[1];
        assert!(folder_idx(cluster, "LINE A").is_none());
        let line = &cluster.children[1];
        let fat = &line.children[1];
        assert!(folder_idx(fat, "FAT").is_none());

        let mut loose = parse_xml(
            r#"<kml><Document><Folder><name>PROJ</name>
                <Folder><name>CLUSTER</name>
                    <Folder><name>LINE A FDT 1</name></Folder>
                    <Folder><name>DISTRIBUTION CABLE</name>
                        <Placemark><name>C01</name></Placemark>
                    </Folder>
                </Folder>
            </Folder></Document></kml>"#,
        )
        .unwrap();
        tidy_tree(&mut loose);
        let cluster2 = &loose.children[0].children[0].children[1];
        assert!(folder_idx(cluster2, "DISTRIBUTION CABLE").is_none());
        assert!(folder_idx(cluster2, "LINE A").is_none());
        let line2 = &cluster2.children[1];
        assert!(folder_idx(line2, "DISTRIBUTION CABLE").is_some());
    }
}
