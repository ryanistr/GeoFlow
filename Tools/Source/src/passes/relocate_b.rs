// Pass optimizer — port group relocate_b (rentang baris Python ~1573-7086).
// Stub awal; port oleh subagent. Jaga pub signature tetap cocok dgn optimize.rs.

use crate::helpers as H;
use crate::kml::model::{NodeId, Tree};
use crate::passes::classify;
use regex::Regex;
use std::collections::HashSet;
use std::sync::OnceLock;

/// `_line_index` (py:1497) — [(folder, coords, bbox)] untuk setiap LineString
/// di bawah folder LINE/FEEDER (-folder terdekat ke atas yang namanya
/// mengandung LINE/FEEDER).
pub fn line_index(tree: &Tree, ns: &str) -> Vec<(NodeId, Vec<(f64, f64)>, (f64, f64, f64, f64))> {
    let ls_tag = H::q(ns, "LineString");
    let coords_tag = H::q(ns, "coordinates");
    let folder_tag = H::q(ns, "Folder");
    let mut out = Vec::new();
    for ls in tree.findall_from(tree.root, &ls_tag) {
        let text = tree.child(ls, &coords_tag).and_then(|c| tree.text(c));
        let Some(text) = text else { continue };
        if text.trim().is_empty() {
            continue;
        }
        let coords = H::parse_coords(text);
        if coords.is_empty() {
            continue;
        }
        let mut line_folder = None;
        let mut cur = ls;
        while let Some(parent) = tree.parent_of(cur) {
            cur = parent;
            if tree.tag(cur) == folder_tag.as_str() {
                let f_name = H::folder_name(tree, cur, ns).to_uppercase();
                if f_name.contains("LINE") || f_name.contains("FEEDER") {
                    line_folder = Some(cur);
                    break;
                }
            }
        }
        if let Some(lf) = line_folder {
            let xs: Vec<f64> = coords.iter().map(|c| c.0).collect();
            let ys: Vec<f64> = coords.iter().map(|c| c.1).collect();
            let bbox = (
                xs.iter().copied().fold(f64::INFINITY, f64::min),
                ys.iter().copied().fold(f64::INFINITY, f64::min),
                xs.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                ys.iter().copied().fold(f64::NEG_INFINITY, f64::max),
            );
            out.push((lf, coords, bbox));
        }
    }
    out
}

/// `_bbox_gap` (py:1530) — batas bawah eksak jarak titik ke isi bbox.
fn bbox_gap(px: f64, py: f64, bbox: &(f64, f64, f64, f64)) -> f64 {
    let (minx, miny, maxx, maxy) = *bbox;
    let dx = if px < minx { minx - px } else if px > maxx { px - maxx } else { 0.0 };
    let dy = if py < miny { miny - py } else if py > maxy { py - maxy } else { 0.0 };
    if dx == 0.0 && dy == 0.0 {
        0.0
    } else {
        f64::hypot(dx, dy)
    }
}

/// `_nearest_line_folder` (py:1554) — folder LINE/FEEDER yang memiliki
/// segmen terdekat dengan (px, py). Minimum pertama menang saat seri.
pub fn nearest_line_folder(
    lines: &[(NodeId, Vec<(f64, f64)>, (f64, f64, f64, f64))],
    px: f64,
    py: f64,
) -> Option<NodeId> {
    let mut min_dist = f64::INFINITY;
    let mut best_folder = None;
    for (line_folder, coords, bbox) in lines {
        if best_folder.is_some() && bbox_gap(px, py, bbox) > min_dist {
            continue;
        }
        let mut x1 = coords[0].0;
        let mut y1 = coords[0].1;
        for i in 1..coords.len() {
            let (x2, y2) = coords[i];
            let d = H::dist_point_to_segment(px, py, x1, y1, x2, y2);
            if d < min_dist {
                min_dist = d;
                best_folder = Some(*line_folder);
            }
            x1 = x2;
            y1 = y2;
        }
    }
    best_folder
}

/// `relocate_spatial_poles` (py:1575) — tiap placemark pole dipindahkan ke
/// folder bertipe (classify_pole_target) di LINE group terdekat.
pub fn relocate_spatial_poles(tree: &mut Tree, ns: &str) {
    let lines = line_index(tree, ns);
    if lines.is_empty() {
        return;
    }
    let style_index = classify::StyleIdIndex::build(tree, tree.root);
    let pm_tag = H::q(ns, "Placemark");
    let point_tag = H::q(ns, "Point");
    let coords_tag = H::q(ns, "coordinates");
    let folder_tag = H::q(ns, "Folder");
    let name_tag = H::q(ns, "name");

    // kumpulkan job dulu (pohon immutable selama pemindahan)
    let mut jobs: Vec<(NodeId, String, NodeId)> = Vec::new();
    for p in tree.findall_from(tree.root, &pm_tag) {
        let Some(target_name) = classify::classify_pole_target(tree, ns, p, &style_index)
        else {
            continue;
        };
        let Some(pt) = tree.find_first_from(p, &point_tag) else {
            continue;
        };
        let Some(ct) = tree.child(pt, &coords_tag) else {
            continue;
        };
        let Some(text) = tree.text(ct) else {
            continue;
        };
        if text.trim().is_empty() {
            continue;
        }
        let pts = H::parse_coords(text);
        if pts.is_empty() {
            continue;
        }
        let Some(best) = nearest_line_folder(&lines, pts[0].0, pts[0].1) else {
            continue;
        };
        jobs.push((p, target_name, best));
    }

    for (p, target_name, best_folder) in jobs {
        if !tree.is_alive(p) {
            continue;
        }
        // cari subfolder direct-child dengan nama persis (upper)
        let mut target = None;
        for f in tree.children(best_folder) {
            if tree.tag(f) == folder_tag.as_str()
                && H::folder_name(tree, f, ns).to_uppercase() == target_name
            {
                target = Some(f);
                break;
            }
        }
        let target = match target {
            Some(t) => t,
            None => {
                let sub = tree.create(folder_tag.clone());
                tree.append_child(best_folder, sub);
                let nm = tree.create(name_tag.clone());
                tree.append_child(sub, nm);
                tree.set_text(nm, Some(target_name));
                sub
            }
        };
        tree.append_child(target, p);
    }
}

/// `segment_has_fat_lineage` (py:1613) — kode disebut dalam codename FAT
/// (`CODE-S##`) pada nama placemark/folder manapun.
fn segment_has_fat_lineage(tree: &Tree, ns: &str, code: &str) -> bool {
    let needle = code.trim().to_uppercase();
    if needle.is_empty() {
        return false;
    }
    let pat = format!("(?i){}-S\\d{{2}}", regex::escape(&needle));
    let Ok(re) = Regex::new(&pat) else {
        return false;
    };
    let name_tag = H::q(ns, "name");
    let mut ids = tree.findall_from(tree.root, &H::q(ns, "Placemark"));
    ids.extend(tree.findall_from(tree.root, &H::q(ns, "Folder")));
    for el in ids {
        if let Some(nt) = tree.child(el, &name_tag) {
            if let Some(t) = tree.text(nt) {
                if re.is_match(t) {
                    return true;
                }
            }
        }
    }
    false
}

fn fdt_code_tail_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"[A-Z]{3}-[A-Z0-9]{3}-[DF]\d{2}(?:$|\s)").unwrap())
}
fn fdt_code_num_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"[A-Z]{3}-[A-Z0-9]{3}-[DF]\d{2}\s+\d+").unwrap())
}
fn fdt_code_match_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^([A-Z]{3}-[A-Z0-9]{3}-[DF]\d{2})(?:$|\s)").unwrap())
}
fn fdt_wrap_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"FDT\b[^A-Z0-9]*\(?\s*([A-Z]{3}-[A-Z0-9]{3}-[DF]\d{2})").unwrap())
}

/// `relocate_existing_fdts` (py:1632) — FDT asing/ext dikumpulkan ke folder
/// FDT utama (putih); FDT utama dipastikan di folder FDT. Dipanggil 2x
/// (sebelum pass finish + setelah restyle utk re-assert warna ext).
/// Set pada PY iterasi acak; di sini urutan dokumen (kasus >1 item ekstrem
/// langka).
pub fn relocate_existing_fdts(tree: &mut Tree, ns: &str, segment_names: &[String]) {
    let folder_tag = H::q(ns, "Folder");
    let pm_tag = H::q(ns, "Placemark");
    let name_tag = H::q(ns, "name");

    // folder FDT utama (py:1637); buat di CLUSTER bila tidak ada
    let mut main_fdt = None;
    for f in tree.findall_from(tree.root, &folder_tag) {
        if H::folder_name(tree, f, ns).trim().to_uppercase() == "FDT" {
            main_fdt = Some(f);
            break;
        }
    }
    let main_fdt = match main_fdt {
        Some(m) => m,
        None => {
            let mut host = tree.root;
            for f in tree.findall_from(tree.root, &folder_tag) {
                if H::folder_name(tree, f, ns).trim().to_uppercase() == "CLUSTER" {
                    host = f;
                    break;
                }
            }
            let nf = tree.create(folder_tag.clone());
            tree.append_child(host, nf);
            let nm = tree.create(name_tag.clone());
            tree.append_child(nf, nm);
            tree.set_text(nm, Some("FDT".into()));
            nf
        }
    };

    // folder FDT ext/eksisting (py:1664) — placemark-nya → ext
    let mut ext_seen: HashSet<NodeId> = HashSet::new();
    let mut ext_list: Vec<NodeId> = Vec::new();
    let mut main_list: Vec<NodeId> = Vec::new();
    for f in tree.findall_from(tree.root, &folder_tag) {
        if f == main_fdt {
            continue;
        }
        let nm = H::folder_name(tree, f, ns).to_uppercase();
        if nm == "EXT FDT" {
            continue;
        }
        let hit = (nm.contains("FDT") && nm.contains("EXT"))
            || (nm.contains("FDT") && nm.contains("EXISTING"))
            || (nm.contains("EKSISTING") && nm.contains("FDT"));
        if !hit {
            continue;
        }
        for p in tree.findall_from(f, &pm_tag) {
            if ext_seen.insert(p) {
                ext_list.push(p);
            }
        }
    }

    // scan placemark sisanya (py:1673)
    for p in tree.findall_from(tree.root, &pm_tag) {
        if ext_seen.contains(&p) {
            continue;
        }
        let name = match tree.child(p, &name_tag) {
            Some(n) => tree.text(n).map(|t| t.to_uppercase()).unwrap_or_default(),
            None => String::new(),
        };
        let mut is_fdt = false;
        if name.contains("EKSISTING FDT")
            || name.contains("EXISTING FDT")
            || name.contains("EXT FDT")
            || name.contains("FDT EXISTING")
            || name.contains("FDT EKSISTING")
        {
            is_fdt = true;
        } else if fdt_code_tail_re().is_match(&name) {
            is_fdt = !classify::ext_pole_label_re().is_match(&name)
                && !name.contains("FAT")
                && !name.contains("JB")
                && !name.contains("POLE")
                && !fdt_code_num_re().is_match(&name)
                && !classify::fat_suffix_re().is_match(name.trim());
        } else if fdt_wrap_re().is_match(&name) {
            is_fdt = !classify::ext_pole_label_re().is_match(&name)
                && !name.contains("FAT")
                && !name.contains("JB")
                && !name.contains("POLE")
                && !classify::fat_suffix_re().is_match(name.trim());
        }
        if !is_fdt {
            continue;
        }
        if H::has_existing_context(tree, p, ns) {
            if ext_seen.insert(p) {
                ext_list.push(p);
            }
            continue;
        }
        // gerbang universe/lineage (py:1713): kode asing tanpa footprint
        // → ext, bukan FDT utama
        let mut code: Option<String> = fdt_code_match_re()
            .captures(&name)
            .map(|c| c.get(1).map(|m| m.as_str().to_string()))
            .unwrap_or(None);
        if code.is_none() {
            code = fdt_wrap_re()
                .captures(&name)
                .map(|c| c.get(1).map(|m| m.as_str().to_string()))
                .unwrap_or(None);
        }
        if let Some(code) = code {
            let in_universe = segment_names.iter().any(|c| c == &code);
            if !(in_universe || segment_has_fat_lineage(tree, ns, &code)) {
                if ext_seen.insert(p) {
                    ext_list.push(p);
                }
                continue;
            }
        }
        main_list.push(p);
    }

    // FDT utama ke folder FDT (py:1735) — hanya yang belum di sana
    for p in main_list {
        if !tree.is_alive(p) {
            continue;
        }
        if tree.parent_of(p) != Some(main_fdt) {
            tree.append_child(main_fdt, p);
        }
    }

    // flatten bucket EXT FDT di dalam folder FDT (py:1745)
    let ext_subs: Vec<NodeId> = tree
        .children(main_fdt)
        .into_iter()
        .filter(|c| {
            tree.tag(*c) == folder_tag.as_str()
                && H::folder_name(tree, *c, ns).trim().to_uppercase() == "EXT FDT"
        })
        .collect();
    for sub_f in ext_subs {
        let kids: Vec<NodeId> = tree.children(sub_f).into_iter().collect();
        for sub in kids {
            let is_pm = tree.tag(sub) == pm_tag.as_str();
            tree.append_child(main_fdt, sub);
            if is_pm {
                classify::mark_ext_fdt(tree, ns, sub);
            }
        }
        tree.remove(sub_f);
    }

    // ext placemark → folder FDT + putih (py:1761)
    if !ext_list.is_empty() {
        for p in ext_list {
            if !tree.is_alive(p) {
                continue;
            }
            tree.append_child(main_fdt, p);
            classify::mark_ext_fdt(tree, ns, p);
        }
    }
}

/// `relocate_big_jcs_to_subfeeder` (py:4092) — JC > 24 core di CLUSTER/JOINT CLOSURE
/// dipindahkan ke SUBFEEDER/JOINT CLOSURE (dibuat sejajar CLUSTER bila belum ada).
pub fn relocate_big_jcs_to_subfeeder(tree: &mut Tree, ns: &str) -> usize {
    const BIG_JC_CORE: u32 = 24;
    let folder_tag = H::q(ns, "Folder");
    let pm_tag = H::q(ns, "Placemark");
    let name_tag = H::q(ns, "name");

    let Some(cluster) = tree
        .findall(&folder_tag)
        .into_iter()
        .find(|&f| H::folder_name(tree, f, ns).to_uppercase() == "CLUSTER")
    else {
        return 0;
    };

    let subfeeder = match tree
        .findall(&folder_tag)
        .into_iter()
        .find(|&f| H::folder_name(tree, f, ns).to_uppercase() == "SUBFEEDER")
    {
        Some(sf) => sf,
        None => {
            let Some(parent_of_cluster) = tree.parent_of(cluster) else {
                return 0;
            };
            let sf = tree.create(folder_tag.clone());
            tree.append_child(parent_of_cluster, sf);
            let n = tree.create(name_tag.clone());
            tree.append_child(sf, n);
            tree.set_text(n, Some("SUBFEEDER".to_string()));
            sf
        }
    };

    let jc_folder = H::get_or_create_subfolder(tree, subfeeder, ns, "JOINT CLOSURE");

    static CORE_RE: OnceLock<Regex> = OnceLock::new();
    let core_re = CORE_RE.get_or_init(|| {
        Regex::new(r"(?i)(?:^|[^0-9A-Z])0*(288|144|96|72|48|36|24)(?:c|core)?\b")
            .expect("pola statis")
    });

    let mut moved = 0usize;
    for pm in tree.findall_from(cluster, &pm_tag) {
        let mut cur = tree.parent_of(pm);
        let mut in_jc = false;
        while let Some(c) = cur {
            if c == cluster {
                break;
            }
            if tree.tag(c) == folder_tag.as_str()
                && H::folder_name(tree, c, ns).to_uppercase() == "JOINT CLOSURE"
            {
                in_jc = true;
                break;
            }
            cur = tree.parent_of(c);
        }
        if !in_jc {
            continue;
        }
        let nm = tree
            .child(pm, &name_tag)
            .and_then(|n| tree.text(n))
            .map(str::trim)
            .unwrap_or("");
        let Some(caps) = core_re.captures(nm) else {
            continue;
        };
        let core: u32 = caps.get(1).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
        if core <= BIG_JC_CORE {
            continue;
        }
        tree.append_child(jc_folder, pm);
        moved += 1;
    }
    moved
}

/// Nama folder leluhur (strip+upper), dari paling dalam ke luar.
fn folders_up(tree: &Tree, el: NodeId, ns: &str) -> Vec<String> {
    let folder_tag = H::q(ns, "Folder");
    let mut out = Vec::new();
    let mut cur = tree.parent_of(el);
    while let Some(c) = cur {
        if tree.tag(c) == folder_tag.as_str() {
            out.push(H::folder_name(tree, c, ns).trim().to_uppercase());
        }
        cur = tree.parent_of(c);
    }
    out
}

fn pm_level(tree: &Tree, el: NodeId, ns: &str) -> String {
    for f in folders_up(tree, el, ns) {
        if f == "CLUSTER" || f == "SUBFEEDER" || f == "FEEDER" {
            return f;
        }
    }
    String::new()
}

/// `snap_stranded_slacks` (py:4222) — hanger terdampar di tengah rute
/// didekatkan ke koordinat anchor (FDT/FAT/JC) terdekat pada level yang
/// sama; yang sudah dalam toleransi 10 m atau lebih jauh dari 200 m tak
/// diubah.
pub fn snap_stranded_slacks(tree: &mut Tree, ns: &str) -> usize {
    const TOL_M: f64 = 10.0;
    const MAX_SNAP_M: f64 = 200.0;

    let pm_tag = H::q(ns, "Placemark");
    let point_tag = H::q(ns, "Point");
    let coords_tag = H::q(ns, "coordinates");
    let name_tag = H::q(ns, "name");

    let placemarks: Vec<NodeId> = tree.findall_from(tree.root, &pm_tag);

    let mut anchors: Vec<(NodeId, (f64, f64), String)> = Vec::new();
    for &pm in placemarks.iter() {
        if tree.find_first_from(pm, &point_tag).is_none() {
            continue;
        }
        if !folders_up(tree, pm, ns)
            .iter()
            .any(|f| f == "FAT" || f == "FDT" || f == "JOINT CLOSURE")
        {
            continue;
        }
        if let Some(c) = H::point_of(tree, pm, ns) {
            anchors.push((pm, c, pm_level(tree, pm, ns)));
        }
    }
    if anchors.is_empty() {
        return 0;
    }

    let mut snapped = 0usize;
    for &pm in placemarks.iter() {
        if !tree.is_alive(pm) {
            continue;
        }
        if tree.find_first_from(pm, &point_tag).is_none() {
            continue;
        }
        let nm = tree
            .child(pm, &name_tag)
            .and_then(|n| tree.text(n))
            .map(|t| t.trim().to_lowercase())
            .unwrap_or_default();
        let is_slack = nm.contains("slack")
            || folders_up(tree, pm, ns).iter().any(|f| f.contains("SLACK"));
        if !is_slack {
            continue;
        }
        let Some(c) = H::point_of(tree, pm, ns) else {
            continue;
        };
        let level = pm_level(tree, pm, ns);
        let mut pool: Vec<&(NodeId, (f64, f64), String)> = anchors
            .iter()
            .filter(|a| a.2 == level)
            .collect();
        if pool.is_empty() {
            pool = anchors.iter().collect();
        }
        let best = pool
            .iter()
            .min_by(|a, b| {
                let da = (a.1 .0 - c.0).hypot(a.1 .1 - c.1);
                let db = (b.1 .0 - c.0).hypot(b.1 .1 - c.1);
                da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
            })
            .copied();
        let Some((near_pm, near_c, _)) = best else {
            continue;
        };
        let d = (near_c.0 - c.0).hypot(near_c.1 - c.1) * 111000.0;
        if d <= TOL_M || d > MAX_SNAP_M {
            continue;
        }
        let Some(pt) = tree.find_first_from(pm, &point_tag) else {
            continue;
        };
        let Some(ce) = tree.child(pt, &coords_tag) else {
            continue;
        };
        let anchor_tok = (|| {
            let pt = tree.find_first_from(*near_pm, &point_tag)?;
            let ce = tree.child(pt, &coords_tag)?;
            tree.text(ce)
                .map(|t| t.trim().split_whitespace().next().unwrap_or_default().to_string())
        })()
        .unwrap_or_default();
        let new_text = if anchor_tok.is_empty() {
            format!("{},{},0", near_c.0, near_c.1)
        } else {
            anchor_tok
        };
        tree.set_text(ce, Some(new_text));
        snapped += 1;
    }
    snapped
}

/// `snap_cluster_slacks_to_anchor` (py:4626) — hanger CLUSTER diletakkan tepat
/// di anchor CLUSTER terdekat bila tak ambigu (anchor kedua ≥ 1 m) dan dalam
/// 500 m; skala meter pakai proyeksi equirectangular seperti validator.
pub fn snap_cluster_slacks_to_anchor(tree: &mut Tree, ns: &str) -> usize {
    const TOL_M: f64 = 1.0;
    const ANCHOR_TOL_M: f64 = 10.0;
    const MAX_SNAP_M: f64 = 500.0;

    let pm_tag = H::q(ns, "Placemark");
    let point_tag = H::q(ns, "Point");
    let coords_tag = H::q(ns, "coordinates");
    let name_tag = H::q(ns, "name");

    fn meters(a: (f64, f64), b: (f64, f64)) -> f64 {
        let dx = (b.0 - a.0) * 111320.0 * ((a.1 + b.1) / 2.0).to_radians().cos();
        let dy = (b.1 - a.1) * 110540.0;
        dx.hypot(dy)
    }

    let placemarks: Vec<NodeId> = tree.findall_from(tree.root, &pm_tag);

    let mut anchors: Vec<(NodeId, (f64, f64))> = Vec::new();
    for &pm in placemarks.iter() {
        if tree.find_first_from(pm, &point_tag).is_none() {
            continue;
        }
        if !folders_up(tree, pm, ns)
            .iter()
            .any(|f| f == "FAT" || f == "FDT" || f == "JOINT CLOSURE")
        {
            continue;
        }
        if pm_level(tree, pm, ns) != "CLUSTER" {
            continue;
        }
        if let Some(c) = H::point_of(tree, pm, ns) {
            anchors.push((pm, c));
        }
    }
    if anchors.is_empty() {
        return 0;
    }

    let mut snapped = 0usize;
    for &pm in placemarks.iter() {
        if !tree.is_alive(pm) {
            continue;
        }
        if tree.find_first_from(pm, &point_tag).is_none() {
            continue;
        }
        let nm = tree
            .child(pm, &name_tag)
            .and_then(|n| tree.text(n))
            .map(|t| t.trim().to_lowercase())
            .unwrap_or_default();
        let is_slack = nm.contains("slack")
            || folders_up(tree, pm, ns).iter().any(|f| f.contains("SLACK"));
        if !is_slack || pm_level(tree, pm, ns) != "CLUSTER" {
            continue;
        }
        let Some(c) = H::point_of(tree, pm, ns) else {
            continue;
        };

        let mut pool: Vec<(f64, NodeId, (f64, f64))> = anchors
            .iter()
            .map(|a| (meters(c, a.1), a.0, a.1))
            .collect();
        let near: Vec<(f64, NodeId, (f64, f64))> = pool
            .iter()
            .filter(|x| x.0 <= ANCHOR_TOL_M)
            .copied()
            .collect();
        if !near.is_empty() {
            pool = near;
        }
        pool.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let Some(&(best_d, best_pm, best_c)) = pool.first() else {
            continue;
        };
        if best_d <= TOL_M || best_d > MAX_SNAP_M {
            continue;
        }
        if let Some(second) = pool.get(1) {
            if meters(second.2, best_c) < 1.0 {
                continue;
            }
        }

        let token = (|| {
            let pt = tree.find_first_from(best_pm, &point_tag)?;
            let ce = tree.child(pt, &coords_tag)?;
            tree.text(ce)
                .map(|t| t.trim().split_whitespace().next().unwrap_or_default().to_string())
        })()
        .unwrap_or_default();

        let Some(pt) = tree.find_first_from(pm, &point_tag) else {
            continue;
        };
        let Some(ce) = tree.child(pt, &coords_tag) else {
            continue;
        };
        let new_text = if token.is_empty() {
            format!("{},{},0", best_c.0, best_c.1)
        } else {
            token
        };
        tree.set_text(ce, Some(new_text));
        snapped += 1;
    }
    snapped
}

/// `move_pole_marker_out_of_fdt_folder` (py:4787) — penanda pole (POLE+FDT) yang
/// menduplikasi FDT (< 1 m) dipindah ke folder pole LINE group terdekat.
pub fn move_pole_marker_out_of_fdt_folder(tree: &mut Tree, ns: &str) -> usize {
    let mut moved = 0usize;
    let folder_tag = H::q(ns, "Folder");
    let pm_tag = H::q(ns, "Placemark");
    let name_tag = H::q(ns, "name");

    static LINE_RE: OnceLock<Regex> = OnceLock::new();
    let line_re = LINE_RE.get_or_init(|| Regex::new(r"(?i)^LINE\s+[A-Z]").expect("pola statis"));

    let meters = |a: (f64, f64), b: (f64, f64)| -> f64 {
        let dx = (b.0 - a.0) * 111320.0 * ((a.1 + b.1) / 2.0).to_radians().cos();
        let dy = (b.1 - a.1) * 110540.0;
        dx.hypot(dy)
    };
    for fdt_folder in tree.iter_tag(&folder_tag) {
        if !tree.is_alive(fdt_folder) {
            continue;
        }
        let fu = H::folder_name(tree, fdt_folder, ns).to_uppercase();
        let is_fdt_folder = fu == "FDT" || fu == "EXT FDT";
        let is_jc_folder = fu == "JOINT CLOSURE" || fu == "EXISTING JOINT CLOSURE";
        if !is_fdt_folder && !is_jc_folder {
            continue;
        }
        let pms: Vec<NodeId> = tree
            .children(fdt_folder)
            .into_iter()
            .filter(|&c| tree.tag(c) == pm_tag.as_str())
            .collect();
        for pm in pms {
            if !tree.is_alive(pm) {
                continue;
            }
            let label = tree
                .child(pm, &name_tag)
                .and_then(|n| tree.text(n))
                .map(str::trim)
                .unwrap_or("");
            let lu = label.to_uppercase();
            let is_pole_marker = if is_fdt_folder {
                lu.contains("POLE")
            } else {
                lu.contains("-POLE")
                    || lu.contains("POLE-")
                    || lu.starts_with("NP [")
                    || lu.starts_with("NP-")
                    || lu.starts_with("NEW POLE")
            };
            if !is_pole_marker {
                continue;
            }
            let Some(p) = H::point_of(tree, pm, ns) else {
                continue;
            };

            let mut best: Option<(f64, NodeId)> = None;
            let mut empty_pole_folder: Option<NodeId> = None;
            let mut first_line_folder: Option<NodeId> = None;
            for line in tree.iter_tag(&folder_tag) {
                if !line_re.is_match(H::folder_name(tree, line, ns)) {
                    continue;
                }
                if first_line_folder.is_none() {
                    first_line_folder = Some(line);
                }
                for sub in tree.children(line) {
                    if tree.tag(sub) != folder_tag.as_str() {
                        continue;
                    }
                    if !H::folder_name(tree, sub, ns).to_uppercase().contains("POLE") {
                        continue;
                    }
                    if empty_pole_folder.is_none() {
                        empty_pole_folder = Some(sub);
                    }
                    let mut min_d: Option<f64> = None;
                    for x in tree.children(sub) {
                        if tree.tag(x) != pm_tag.as_str() {
                            continue;
                        }
                        let Some(q) = H::point_of(tree, x, ns) else {
                            continue;
                        };
                        let d = meters(p, q);
                        if min_d.map_or(true, |md| d < md) {
                            min_d = Some(d);
                        }
                    }
                    let Some(d) = min_d else {
                        continue;
                    };
                    if best.map_or(true, |(bd, _)| d < bd) {
                        best = Some((d, sub));
                    }
                }
            }

            let has_twin = tree.children(fdt_folder).into_iter().any(|other| {
                other != pm
                    && tree.tag(other) == pm_tag.as_str()
                    && H::point_of(tree, other, ns).is_some_and(|o| meters(p, o) < 1.0)
            });
            let fdt_has_other_real = is_fdt_folder
                && tree.children(fdt_folder).into_iter().any(|other| {
                    if other == pm || tree.tag(other) != pm_tag.as_str() {
                        return false;
                    }
                    let onm = tree
                        .child(other, &name_tag)
                        .and_then(|n| tree.text(n))
                        .map(|s| s.trim().to_uppercase())
                        .unwrap_or_default();
                    !onm.is_empty() && !onm.contains("POLE") && !onm.starts_with("NN")
                });
            let jc_explicit_pole = is_jc_folder
                && (lu.ends_with("-POLE")
                    || lu.starts_with("NP [")
                    || lu.starts_with("NEW POLE")
                    || lu.starts_with("NEW-POLE"));
            if !has_twin && !fdt_has_other_real && !jc_explicit_pole {
                continue;
            }
            let parent_level = tree.parent_of(fdt_folder);
            let parent_level_u = parent_level
                .map(|pf| H::folder_name(tree, pf, ns).trim().to_uppercase())
                .unwrap_or_default();
            let target_sub = if is_jc_folder && (parent_level_u == "FEEDER" || parent_level_u == "SUBFEEDER") {
                let pf = parent_level.unwrap();
                let existing_pole = tree.children(pf).into_iter().find(|&c| {
                    tree.tag(c) == folder_tag.as_str()
                        && H::folder_name(tree, c, ns).to_uppercase().contains("POLE")
                });
                existing_pole.unwrap_or_else(|| H::get_or_create_subfolder(tree, pf, ns, "NEW POLE 7-4"))
            } else if let Some((_, best_sub)) = best {
                best_sub
            } else if let Some(ep) = empty_pole_folder {
                ep
            } else if let Some(lf) = first_line_folder {
                H::get_or_create_subfolder(tree, lf, ns, "NEW POLE 7-4")
            } else {
                continue;
            };
            tree.append_child(target_sub, pm);
            moved += 1;
        }
    }
    moved
}

/// `move_feeder_fats_into_line` (py:4864) — FAT yang berada di FEEDER/ FAT
/// dipindah ke LINE group pemilik segmennya (hanya bila _route_typed = FAT).
pub fn move_feeder_fats_into_line(tree: &mut Tree, ns: &str) -> usize {
    let folder_tag = H::q(ns, "Folder");
    let pm_tag = H::q(ns, "Placemark");
    let name_tag = H::q(ns, "name");

    let mut cluster = None;
    for f in tree.findall_from(tree.root, &folder_tag) {
        if H::folder_name(tree, f, ns).trim().to_uppercase() == "CLUSTER" {
            cluster = Some(f);
            break;
        }
    }
    let Some(cluster) = cluster else {
        return 0;
    };
    let lsm = H::line_seg_map(tree, cluster, ns);
    if lsm.seg_to_line.is_empty() {
        return 0;
    }
    let mut feeder = None;
    for f in tree.findall_from(tree.root, &folder_tag) {
        if H::folder_name(tree, f, ns).trim().to_uppercase() == "FEEDER" {
            feeder = Some(f);
            break;
        }
    }
    let Some(feeder) = feeder else {
        return 0;
    };
    let mut fat_folder = None;
    for c in tree.children(feeder).into_iter() {
        if tree.tag(c) == folder_tag.as_str()
            && H::folder_name(tree, c, ns).trim().to_uppercase() == "FAT"
        {
            fat_folder = Some(c);
            break;
        }
    }
    let Some(fat_folder) = fat_folder else {
        return 0;
    };

    let idx = classify::StyleIdIndex::build(tree, tree.root);
    let mut jobs: Vec<(NodeId, NodeId)> = Vec::new();
    for pm in tree.findall_from(fat_folder, &pm_tag) {
        let Some(nt) = tree.child(pm, &name_tag) else {
            continue;
        };
        let Some(text) = tree.text(nt) else {
            continue;
        };
        let codes: Vec<String> = seg_mark_re()
            .captures_iter(text)
            .filter_map(|c| c.get(1).map(|m| m.as_str().to_string()))
            .collect();
        let mut target = None;
        for c in &codes {
            if let Some(l) = lsm.line_of(c) {
                target = Some(l);
                break;
            }
        }
        let Some(target) = target else {
            continue;
        };
        let name = H::us(text);
        if route_typed(tree, ns, pm, name, &idx).as_deref() != Some("FAT") {
            continue;
        }
        jobs.push((pm, target));
    }

    let mut moved = 0usize;
    for (pm, target) in jobs {
        if !tree.is_alive(pm) {
            continue;
        }
        let sub = H::get_or_create_subfolder(tree, target, ns, "FAT");
        tree.append_child(sub, pm);
        moved += 1;
    }
    moved
}

fn meters_eq(a: (f64, f64), b: (f64, f64)) -> f64 {
    let dx = (b.0 - a.0) * 111320.0 * ((a.1 + b.1) / 2.0).to_radians().cos();
    let dy = (b.1 - a.1) * 110540.0;
    dx.hypot(dy)
}

fn re_number() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^\d{1,4}$").unwrap())
}

fn re_line_letter() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)^LINE\s+([A-Z])(?:\s+FDT\s+(\d+))?$").unwrap())
}

fn re_slack_name() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)^(\d{1,4})(?:-SLACK.*)?$").unwrap())
}

/// `rescue_fdt_filed_homepass` (py:6285) — premi bernomor di folder FDT
/// (> 10 titik) dipindah ke HP COVER line pemiliknya; pasangan via slack
/// hanger bernomor sama, fallback FAT anchor terdekat.
pub fn rescue_fdt_filed_homepass(tree: &mut Tree, ns: &str) -> usize {
    const MAX_REAL_FDT: usize = 10;

    let folder_tag = H::q(ns, "Folder");
    let pm_tag = H::q(ns, "Placemark");
    let name_tag = H::q(ns, "name");

    let number_re = re_number();
    let line_re = re_line_letter();
    let slack_name_re = re_slack_name();

    // nama folder leluhur root→dalam, upper
    let folders_of = |tree: &Tree, el: NodeId| -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut cur = tree.parent_of(el);
        while let Some(c) = cur {
            if tree.tag(c) == folder_tag.as_str() {
                out.push(H::folder_name(tree, c, ns).trim().to_uppercase());
            }
            cur = tree.parent_of(c);
        }
        out.reverse();
        out
    };

    let Some(cluster) = tree
        .findall_from(tree.root, &folder_tag)
        .into_iter()
        .find(|f| H::folder_name(tree, *f, ns).trim().to_uppercase() == "CLUSTER")
    else {
        return 0;
    };

    // line groups langsung di bawah CLUSTER
    let mut line_folders: std::collections::BTreeMap<char, Vec<(NodeId, String)>> =
        std::collections::BTreeMap::new();
    for child in tree.children(cluster) {
        if tree.tag(child) != folder_tag.as_str() {
            continue;
        }
        let fu = H::folder_name(tree, child, ns).trim().to_uppercase();
        if let Some(c) = line_re.captures(&fu) {
            let letter = c
                .get(1)
                .map(|m| m.as_str().chars().next().unwrap_or('A'))
                .unwrap_or('A');
            let number = c.get(2).map(|m| m.as_str().to_string()).unwrap_or_else(|| "1".into());
            line_folders
                .entry(letter)
                .or_default()
                .push((child, format!("LINE {} FDT {}", letter, number)));
        }
    }
    if line_folders.is_empty() {
        return 0;
    }
    let has_letter = |l: char| line_folders.contains_key(&l);

    // slack hanger bernomor + FAT anchor
    let mut slack_by_number: std::collections::HashMap<String, Vec<((f64, f64), char)>> =
        std::collections::HashMap::new();
    let mut fat_anchors: Vec<((f64, f64), char)> = Vec::new();
    for pm in tree.findall_from(tree.root, &pm_tag) {
        let name = tree
            .child(pm, &name_tag)
            .and_then(|n| tree.text(n))
            .map(|t| t.trim().to_string())
            .unwrap_or_default();
        let Some(xy) = H::point_of(tree, pm, ns) else {
            continue;
        };
        if slack_name_re.is_match(&name) {
            let n = slack_name_re
                .captures(&name)
                .and_then(|c| c.get(1))
                .map(|m| m.as_str().to_string())
                .unwrap_or_default();
            for f in folders_of(tree, pm).into_iter().rev() {
                if let Some(c) = line_re.captures(&f) {
                    let l = c.get(1).map(|m| m.as_str().chars().next().unwrap_or('A')).unwrap_or('A');
                    if has_letter(l) {
                        slack_by_number.entry(n).or_default().push((xy, l));
                        break;
                    }
                }
            }
        } else if folders_of(tree, pm).last().map(|f| f.as_str()) == Some("FAT") {
            for f in folders_of(tree, pm).into_iter().rev() {
                if let Some(c) = line_re.captures(&f) {
                    let l = c.get(1).map(|m| m.as_str().chars().next().unwrap_or('A')).unwrap_or('A');
                    if has_letter(l) {
                        fat_anchors.push((xy, l));
                        break;
                    }
                }
            }
        }
    }
    if slack_by_number.is_empty() && fat_anchors.is_empty() {
        return 0;
    }

    let mut moved = 0usize;
    let fdt_folders: Vec<NodeId> = tree
        .findall_from(cluster, &folder_tag)
        .into_iter()
        .filter(|f| H::folder_name(tree, *f, ns).trim().to_uppercase() == "FDT")
        .collect();
    for fdt in fdt_folders {
        if !tree.is_alive(fdt) {
            continue;
        }
        // titik bernomor langsung di folder FDT
        let mut numbered: Vec<(NodeId, String)> = Vec::new();
        for child in tree.children(fdt) {
            if tree.tag(child) != pm_tag.as_str() {
                continue;
            }
            let name = tree
                .child(child, &name_tag)
                .and_then(|n| tree.text(n))
                .map(|t| t.trim().to_string())
                .unwrap_or_default();
            if number_re.is_match(&name) && tree.find_first_from(child, &H::q(ns, "Point")).is_some()
            {
                numbered.push((child, name));
            }
        }
        if numbered.len() <= MAX_REAL_FDT {
            continue;
        }
        for (pm, name) in numbered {
            if !tree.is_alive(pm) {
                continue;
            }
            let xy = H::point_of(tree, pm, ns);
            let mut letter: Option<char> = None;
            if let Some(cands) = slack_by_number.get(&name) {
                if let Some(xy) = xy {
                    if cands.len() > 1 {
                        letter = cands
                            .iter()
                            .min_by(|a, b| {
                                meters_eq(xy, a.0)
                                    .partial_cmp(&meters_eq(xy, b.0))
                                    .unwrap_or(std::cmp::Ordering::Equal)
                            })
                            .map(|c| c.1);
                    } else {
                        letter = cands.first().map(|c| c.1);
                    }
                } else {
                    letter = cands.first().map(|c| c.1);
                }
            } else if let Some(xy) = xy {
                letter = fat_anchors
                    .iter()
                    .min_by(|a, b| {
                        meters_eq(xy, a.0)
                            .partial_cmp(&meters_eq(xy, b.0))
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
                    .map(|c| c.1);
            }
            let Some(letter) = letter else {
                continue;
            };
            let Some(target_line) = line_folders.get(&letter).and_then(|v| v.first()).map(|x| x.0)
            else {
                continue;
            };
            let target = H::get_or_create_subfolder(tree, target_line, ns, "HP COVER");
            tree.append_child(target, pm);
            moved += 1;
        }
    }
    moved
}

/// `enforce_myrep_structure` (py:6578) — tegakkan tata letak kanonik MYREP:
/// wrapper > CLUSTER / FEEDER, urai wadah desain/ABD/OLT, rutekan ke FEEDER,
/// dan gabungkan folder kanonik duplikat di bawah CLUSTER.
pub fn enforce_myrep_structure(tree: &mut Tree, ns: &str) {
    let doc_tag = H::q(ns, "Document");
    let folder_tag = H::q(ns, "Folder");
    let name_tag = H::q(ns, "name");
    let pm_tag = H::q(ns, "Placemark");
    let doc = tree.find_first_from(tree.root, &doc_tag).unwrap_or(tree.root);

    // A. Lipat FDT / EXT FDT di tingkat Document ke wrapper CLUSTER.
    let top_folders: Vec<NodeId> = tree
        .children(doc)
        .into_iter()
        .filter(|&c| tree.tag(c) == folder_tag.as_str())
        .collect();
    if top_folders.len() > 1 {
        let mut wrapper = None;
        for &f in &top_folders {
            let mut names = vec![H::folder_name(tree, f, ns)];
            let desc = tree.findall_from(f, &folder_tag);
            for &x in &desc {
                names.push(H::folder_name(tree, x, ns));
            }
            let all_names = names.join(" ").to_uppercase();
            if all_names.contains("CLUSTER") || all_names.contains("FEEDER") {
                wrapper = Some(f);
                break;
            }
        }
        if let Some(wrapper) = wrapper {
            for f in top_folders {
                if f == wrapper {
                    continue;
                }
                let fu = H::folder_name(tree, f, ns).to_uppercase();
                if fu == "FDT" || fu == "EXT FDT" {
                    let cluster = H::get_or_create_subfolder(tree, wrapper, ns, "CLUSTER");
                    tree.append_child(cluster, f);
                }
            }
        }
    }

    let is_canonical = |s: &str| matches!(s, "BOUNDARY CLUSTER" | "FDT" | "EXT FDT");

    let is_protected = |tree: &Tree, cluster: NodeId, el: NodeId| -> bool {
        let mut cur = tree.parent_of(el);
        while let Some(c) = cur {
            if c == cluster {
                break;
            }
            if tree.tag(c) == folder_tag.as_str() {
                let nu = H::folder_name(tree, c, ns).to_uppercase();
                if is_canonical(&nu) || nu.starts_with("LINE ") {
                    return true;
                }
            }
            cur = tree.parent_of(c);
        }
        false
    };

    let is_attached = |tree: &Tree, cluster: NodeId, el: NodeId| -> bool {
        let mut cur = Some(el);
        while let Some(c) = cur {
            if c == cluster {
                return true;
            }
            cur = tree.parent_of(c);
        }
        false
    };

    let idx = classify::StyleIdIndex::build(tree, tree.root);

    for cluster in tree.iter_tag(&folder_tag) {
        if !tree.is_alive(cluster) || H::folder_name(tree, cluster, ns).to_uppercase() != "CLUSTER"
        {
            continue;
        }

        // B. Terdalam dulu agar kategori spesifik menang atas induk generik.
        for _ in 0..15 {
            let mut changed = false;
            let mut candidates: Vec<(usize, NodeId)> = tree
                .findall_from(cluster, &folder_tag)
                .into_iter()
                .map(|f| (tree.ancestors(f).len(), f))
                .collect();
            candidates.sort_by(|a, b| b.0.cmp(&a.0));

            for (_, child) in candidates {
                if !tree.is_alive(child)
                    || !is_attached(tree, cluster, child)
                    || is_protected(tree, cluster, child)
                {
                    continue;
                }
                let nl = H::folder_name(tree, child, ns).to_lowercase();
                if let Some(target_title) = H::route_target(&nl) {
                    let feeder = H::find_feeder_folder(tree, ns, doc);
                    let is_pole_target = target_title.starts_with("NEW POLE")
                        || target_title.starts_with("EXISTING POLE");
                    if feeder.is_some() || is_pole_target {
                        if is_pole_target {
                            let parent_target = feeder.unwrap_or(cluster);
                            let mut moved_any = false;
                            for p in tree.findall_from(child, &pm_tag) {
                                let Some(typed) =
                                    classify::classify_pole_target(tree, ns, p, &idx)
                                else {
                                    continue;
                                };
                                let sub =
                                    H::get_or_create_subfolder(tree, parent_target, ns, &typed);
                                if sub == child {
                                    continue;
                                }
                                tree.append_child(sub, p);
                                moved_any = true;
                            }
                            if !moved_any {
                                continue;
                            }
                            // Pertahankan container bila masih ada sisa tak terklasifikasi.
                            if tree.find_first_from(child, &pm_tag).is_some() {
                                continue;
                            }
                            H::drop_subtree(tree, child);
                            changed = true;
                            continue;
                        }
                        if let Some(feeder_id) = feeder {
                            let target =
                                H::get_or_create_subfolder(tree, feeder_id, ns, target_title);
                            if target == child {
                                continue;
                            }
                            for p in tree.findall_from(child, &pm_tag) {
                                tree.append_child(target, p);
                            }
                            H::drop_subtree(tree, child);
                            changed = true;
                            continue;
                        }
                    }
                }

                if nl.contains("design")
                    || nl == "abd"
                    || nl.contains("feeder")
                    || nl.contains("olt")
                {
                    let Some(par) = tree.parent_of(child) else {
                        continue;
                    };
                    let Some(mut ins_idx) = tree.children(par).iter().position(|&c| c == child)
                    else {
                        continue;
                    };
                    for sub in tree.children(child) {
                        if tree.tag(sub) == name_tag.as_str() {
                            continue;
                        }
                        tree.insert_child(par, ins_idx, sub);
                        ins_idx += 1;
                    }
                    H::drop_subtree(tree, child);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }

        // C. Gabungkan folder kanonik duplikat di bawah CLUSTER.
        let mut seen: std::collections::HashMap<String, NodeId> = std::collections::HashMap::new();
        for child in tree.children(cluster) {
            if tree.tag(child) != folder_tag.as_str() {
                continue;
            }
            let key = H::folder_name(tree, child, ns).to_uppercase();
            if is_canonical(&key) {
                if let Some(&first) = seen.get(&key) {
                    for p in tree.findall_from(child, &pm_tag) {
                        tree.append_child(first, p);
                    }
                    H::drop_subtree(tree, child);
                } else {
                    seen.insert(key, child);
                }
            }
        }
    }
}

/// `normalize_final_layout` (py:6741) — sapu tata letak akhir: pipihkan
/// CLUSTER bersarang, sejajarkan CLUSTER & FEEDER, urai POLE root, rename
/// singkatan JC, dan rapikan urutan subfolder FEEDER.
pub fn normalize_final_layout(tree: &mut Tree, ns: &str, doc: NodeId) {
    let folder_tag = H::q(ns, "Folder");
    let name_tag = H::q(ns, "name");
    let pm_tag = H::q(ns, "Placemark");

    // 1. Pipihkan CLUSTER > CLUSTER bersarang.
    for _ in 0..20 {
        let mut changed = false;
        for inner in tree.iter_tag(&folder_tag) {
            if !tree.is_alive(inner) || H::folder_name(tree, inner, ns).to_uppercase() != "CLUSTER"
            {
                continue;
            }
            let Some(par) = tree.parent_of(inner) else {
                continue;
            };
            if tree.tag(par) != folder_tag.as_str()
                || H::folder_name(tree, par, ns).to_uppercase() != "CLUSTER"
            {
                continue;
            }
            for sub in tree.children(inner) {
                if tree.tag(sub) == name_tag.as_str() {
                    continue;
                }
                tree.append_child(par, sub);
            }
            H::drop_subtree(tree, inner);
            changed = true;
        }
        if !changed {
            break;
        }
    }

    // 2. Angkat CLUSTER keluar dari FEEDER agar bersaudara.
    for cluster in tree.iter_tag(&folder_tag) {
        if !tree.is_alive(cluster) || H::folder_name(tree, cluster, ns).to_uppercase() != "CLUSTER"
        {
            continue;
        }
        let Some(par) = tree.parent_of(cluster) else {
            continue;
        };
        if tree.tag(par) != folder_tag.as_str()
            || H::folder_name(tree, par, ns).to_uppercase() != "FEEDER"
        {
            continue;
        }
        let grand = tree.parent_of(par).unwrap_or(tree.root);
        tree.append_child(grand, cluster);
    }

    // 3. Urai bucket 'POLE' di anak langsung root.
    let root_pole_folders: Vec<NodeId> = tree
        .children(tree.root)
        .into_iter()
        .filter(|&c| tree.tag(c) == folder_tag.as_str())
        .collect();
    if root_pole_folders
        .iter()
        .any(|&f| H::folder_name(tree, f, ns).to_uppercase() == "POLE")
    {
        let idx = classify::StyleIdIndex::build(tree, tree.root);
        for pole_root in root_pole_folders {
            if !tree.is_alive(pole_root)
                || H::folder_name(tree, pole_root, ns).to_uppercase() != "POLE"
            {
                continue;
            }
            let placemarks = tree.findall_from(pole_root, &pm_tag);
            if placemarks.is_empty() {
                continue;
            }
            let mut ancestor_names: Vec<String> = Vec::new();
            let mut cur_a = tree.parent_of(pole_root);
            while let Some(a) = cur_a {
                if tree.tag(a) == folder_tag.as_str() {
                    ancestor_names.push(H::folder_name(tree, a, ns).to_lowercase());
                }
                cur_a = tree.parent_of(a);
            }
            let pr_name = tree
                .child(pole_root, &name_tag)
                .and_then(|n| tree.text(n))
                .unwrap_or("")
                .to_string();
            for p in placemarks {
                let typed = match classify::classify_pole_target(tree, ns, p, &idx) {
                    Some(t) => t,
                    None => {
                        let is_np = ancestor_names
                            .iter()
                            .chain(std::iter::once(&pr_name))
                            .any(|x| {
                                x.contains("new pole") || x.split_whitespace().any(|w| w == "np")
                            });
                        if is_np {
                            "NEW POLE 7-4".to_string()
                        } else if ancestor_names.iter().any(|x| {
                            x.contains("ext")
                                || x.contains("exs")
                                || x.contains("eks")
                                || x.contains("existing")
                        }) {
                            "EXISTING POLE MTI 7-4".to_string()
                        } else {
                            "NEW POLE 7-4".to_string()
                        }
                    }
                };
                let mut holder = None;
                let mut cur_h = tree.parent_of(p);
                while let Some(h) = cur_h {
                    if tree.tag(h) == folder_tag.as_str() {
                        let fu = H::folder_name(tree, h, ns).to_uppercase();
                        if fu.starts_with("LINE ") || fu == "CLUSTER" || fu == "FEEDER" {
                            holder = Some(h);
                            break;
                        }
                    }
                    cur_h = tree.parent_of(h);
                }
                let holder = holder.unwrap_or(doc);
                let sub = H::get_or_create_subfolder(tree, holder, ns, &typed);
                tree.append_child(sub, p);
            }
            H::drop_subtree(tree, pole_root);
        }
    }

    // 4. Normalisasi singkatan folder JC.
    for folder in tree.findall(&folder_tag) {
        let nu = H::folder_name(tree, folder, ns).to_uppercase();
        if matches!(nu.as_str(), "JC" | "JC 24C" | "JOINT CLS") {
            if let Some(n) = tree.child(folder, &name_tag) {
                tree.set_text(n, Some("JOINT CLOSURE".to_string()));
            }
        }
    }

    // 5. Pindahkan folder feeder yang mengambang di root/wrapper ke FEEDER.
    let feeder = tree
        .iter_tag(&folder_tag)
        .into_iter()
        .find(|&f| H::folder_name(tree, f, ns).to_uppercase() == "FEEDER");
    if let Some(feeder) = feeder {
        let mut wrapper_level: std::collections::HashSet<NodeId> = std::collections::HashSet::new();
        wrapper_level.insert(doc);
        for f in tree.findall(&folder_tag) {
            let has_level = tree.children(f).into_iter().any(|c| {
                tree.tag(c) == folder_tag.as_str()
                    && matches!(
                        H::folder_name(tree, c, ns).to_uppercase().as_str(),
                        "CLUSTER" | "FEEDER"
                    )
            });
            if has_level {
                wrapper_level.insert(f);
            }
        }
        for f in tree.findall(&folder_tag) {
            if f == feeder {
                continue;
            }
            let Some(par) = tree.parent_of(f) else {
                continue;
            };
            if !wrapper_level.contains(&par) {
                continue;
            }
            let fu = H::folder_name(tree, f, ns).to_uppercase();
            if fu == "CLUSTER" || fu == "OLT" || fu.starts_with("BOUNDARY") {
                continue;
            }
            if matches!(
                fu.as_str(),
                "FAT"
                    | "CABLE"
                    | "JOINT CLOSURE"
                    | "JOINT CLS"
                    | "SLACK"
                    | "SLACK CABLE"
                    | "SLACK HANGER"
            ) || fu.starts_with("NEW POLE")
                || fu.starts_with("EXISTING POLE")
            {
                tree.insert_child(feeder, 0, f);
            }
        }

        const CANONICAL_ORDER: &[&str] = &[
            "FAT",
            "CABLE",
            "JOINT CLOSURE",
            "OLT",
            "NEW POLE",
            "EXISTING POLE",
            "SLACK",
        ];
        let mut children: Vec<NodeId> = tree
            .children(feeder)
            .into_iter()
            .filter(|&c| tree.tag(c) == folder_tag.as_str())
            .collect();
        children.sort_by_key(|&c| {
            let cu = H::folder_name(tree, c, ns).to_uppercase();
            CANONICAL_ORDER
                .iter()
                .position(|p| cu.starts_with(p))
                .unwrap_or(CANONICAL_ORDER.len())
        });
        for c in children {
            tree.append_child(feeder, c);
        }
    }
}

/// `_route_typed` (py:6941) — placemark → subfolder bertipe di LINE tujuan:
/// pole via classifier, cable/FAT/JB/slack by codename.
fn route_typed(
    tree: &Tree,
    ns: &str,
    p: NodeId,
    name: &str,
    idx: &classify::StyleIdIndex,
) -> Option<String> {
    if let Some(t) = classify::classify_pole_target(tree, ns, p, idx) {
        return Some(t);
    }
    let nl = name.to_lowercase();
    // Cable selalu DISTRIBUTION CABLE walau codename berakhir -C##
    if tree.find_first_from(p, &H::q(ns, "LineString")).is_some() {
        return Some("DISTRIBUTION CABLE".into());
    }
    if classify::fat_suffix_re().is_match(name)
        || classify::fat_vcode_re().is_match(name)
        || nl.contains("fat")
    {
        return Some("FAT".into());
    }
    if classify::is_jb_name(&nl) {
        return Some("JOINT CLOSURE".into());
    }
    if nl.contains("slack") || nl.contains("hanger") {
        return Some("SLACK".into());
    }
    None
}

fn seg_mark_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)(?:^|-)S(\d{2})(?:-|$)").unwrap())
}

/// `reconcile_line_placement` (py:6961) — routing NAME-based: placemark
/// bermarker S## dipindah ke LINE group pemilik segmen tersebut. Titik yang
/// tak ter-tipe (loose, mis. anchor FAT numerik) DITINGGALKAN — parkirlos
/// di LINE [FDT n] membuat engine membacanya sebagai FDT (fix FAT-as-FDT
/// 13 Nov 2026).
pub fn reconcile_line_placement(tree: &mut Tree, ns: &str) {
    let pm_tag = H::q(ns, "Placemark");
    let folder_tag = H::q(ns, "Folder");
    let name_tag = H::q(ns, "name");
    let poly_tag = H::q(ns, "Polygon");
    let idx = classify::StyleIdIndex::build(tree, tree.root);

    for cluster in tree.findall_from(tree.root, &folder_tag) {
        if H::folder_name(tree, cluster, ns).trim().to_uppercase() != "CLUSTER" {
            continue;
        }
        let lsm = H::line_seg_map(tree, cluster, ns);
        if lsm.seg_to_line.is_empty() {
            continue;
        }

        // kandidat: placemark non-polygon berkode S## di luar LINE pemilik
        let mut candidates: Vec<(NodeId, String, NodeId)> = Vec::new();
        for p in tree.findall_from(cluster, &pm_tag) {
            if tree.find_first_from(p, &poly_tag).is_some() {
                continue;
            }
            let Some(nt) = tree.child(p, &name_tag) else {
                continue;
            };
            let Some(text) = tree.text(nt) else {
                continue;
            };
            let codes: Vec<String> = seg_mark_re()
                .captures_iter(text)
                .filter_map(|c| c.get(1).map(|m| m.as_str().to_string()))
                .collect();
            if codes.is_empty() {
                continue;
            }
            // leluhur folder LINE * terdekat
            let mut cur_line = None;
            let mut cur = tree.parent_of(p);
            while let Some(a) = cur {
                if tree.tag(a) == folder_tag.as_str() {
                    if H::folder_name(tree, a, ns)
                        .trim()
                        .to_uppercase()
                        .starts_with("LINE ")
                    {
                        cur_line = Some(a);
                        break;
                    }
                }
                cur = tree.parent_of(a);
            }
            let mut target = None;
            for c in &codes {
                if let Some(l) = lsm.line_of(c) {
                    target = Some(l);
                    break;
                }
            }
            let Some(target) = target else {
                continue;
            };
            if cur_line == Some(target) {
                continue;
            }
            candidates.push((p, H::us(text).to_string(), target));
        }

        for (p, name, target_line) in candidates {
            if !tree.is_alive(p) {
                continue;
            }
            let Some(routed) = route_typed(tree, ns, p, &name, &idx) else {
                // loose: route_fdt_folder_fats yang menanganinya
                continue;
            };
            let sub = H::get_or_create_subfolder(tree, target_line, ns, &routed);
            tree.append_child(sub, p);
        }
    }
}

/// `prefix_segment_fats` (py:7048) — tambahkan prefiks kode proyek ke FAT/BOUNDARY
/// yang masih bernama bare `S##-...`.
pub fn prefix_segment_fats(tree: &mut Tree, ns: &str, segment_names: &[String]) {
    let Some(proj) = H::derive_project_code(tree, ns, segment_names) else {
        return;
    };
    if proj.is_empty() {
        return;
    }
    static SEG_RE: OnceLock<Regex> = OnceLock::new();
    let seg_re = SEG_RE.get_or_init(|| Regex::new(r"^S\d{2}-").expect("pola statis"));

    let pm_tag = H::q(ns, "Placemark");
    let name_tag = H::q(ns, "name");
    let prefix = format!("{proj}-");

    for p in tree.iter_tag(&pm_tag) {
        let Some(n) = tree.child(p, &name_tag) else {
            continue;
        };
        let Some(raw) = tree.text(n) else {
            continue;
        };
        if raw.is_empty() {
            continue;
        }
        let name = H::us(raw);
        if !seg_re.is_match(name) {
            continue;
        }
        if !(classify::fat_suffix_re().is_match(name) || classify::fat_vcode_re().is_match(name)) {
            continue;
        }
        if name.to_uppercase().starts_with(&prefix) {
            continue;
        }
        let updated = format!("{prefix}{name}");
        tree.set_text(n, Some(updated));
    }
}

/// `is_fttx_f_only` (py:7191) — true bila desain bertipe FTTX F-only tanpa
/// kode D## pada fdt_matches maupun elemen `<name>`.
pub fn is_fttx_f_only(tree: &Tree, ns: &str, fdt_matches: &[String]) -> bool {
    if fdt_matches.is_empty() {
        return true;
    }
    static FDT_RE: OnceLock<Regex> = OnceLock::new();
    let fdt_re =
        FDT_RE.get_or_init(|| Regex::new(r"^[A-Z]{3}-[A-Z0-9]{3}-D\d{2}").expect("pola statis"));
    if fdt_matches.iter().any(|m| fdt_re.is_match(m)) {
        return false;
    }
    static NAME_D_RE: OnceLock<Regex> = OnceLock::new();
    let name_d_re = NAME_D_RE
        .get_or_init(|| Regex::new(r"\b[A-Z]{3}-[A-Z0-9]{3}-D\d{2}\b").expect("pola statis"));
    let name_tag = H::q(ns, "name");
    for n in tree.iter_tag(&name_tag) {
        if tree
            .text(n)
            .is_some_and(|t| !t.is_empty() && name_d_re.is_match(t))
        {
            return false;
        }
    }
    true
}

/// `collapse_fttx_layout` (py:7208) — lipat scaffold CLUSTER menjadi satu
/// FEEDER root bertipe untuk desain FTTX/FTTB tersebar.
pub fn collapse_fttx_layout(tree: &mut Tree, ns: &str, doc: NodeId) {
    let folder_tag = H::q(ns, "Folder");
    let name_tag = H::q(ns, "name");
    let pm_tag = H::q(ns, "Placemark");
    let ls_tag = H::q(ns, "LineString");

    let title = |tree: &Tree, f: NodeId| -> String { H::folder_name(tree, f, ns).to_uppercase() };

    let mut top: Vec<NodeId> = tree
        .children(doc)
        .into_iter()
        .filter(|&c| tree.tag(c) == folder_tag.as_str())
        .collect();
    let mut cluster = top.iter().copied().find(|&f| title(tree, f) == "CLUSTER");
    if cluster.is_none() {
        for w in top.clone() {
            if title(tree, w) == "FEEDER" {
                continue;
            }
            let has_inner = tree
                .children(w)
                .into_iter()
                .any(|c| tree.tag(c) == folder_tag.as_str() && title(tree, c) == "CLUSTER");
            if !has_inner {
                continue;
            }
            for sub in tree.children(w) {
                if tree.tag(sub) == name_tag.as_str() {
                    continue;
                }
                tree.append_child(doc, sub);
            }
            H::drop_subtree(tree, w);
            top = tree
                .children(doc)
                .into_iter()
                .filter(|&c| tree.tag(c) == folder_tag.as_str())
                .collect();
            cluster = top.iter().copied().find(|&f| title(tree, f) == "CLUSTER");
            break;
        }
    }
    let Some(cluster) = cluster else {
        return;
    };

    // Biarkan FEEDER baru tetap detached sampai akhir agar doc.iter melewatinya, sama seperti PY.
    let feeder = match top.iter().copied().find(|&f| title(tree, f) == "FEEDER") {
        Some(f) => f,
        None => {
            let f = tree.create(folder_tag.clone());
            let nm = tree.create(name_tag.clone());
            tree.append_child(f, nm);
            tree.set_text(nm, Some("FEEDER".to_string()));
            f
        }
    };

    // A. Promosikan isi FEEDER bersarang di dalam CLUSTER ke FEEDER root.
    for sub in tree.children(cluster) {
        if tree.tag(sub) == folder_tag.as_str() && title(tree, sub) == "FEEDER" {
            for inner in tree.children(sub) {
                let t = tree.tag(inner);
                if t == folder_tag.as_str() || t == pm_tag.as_str() {
                    tree.append_child(feeder, inner);
                }
            }
        }
    }

    // B. Splicing wrapper LINE, lalu kuras semua bucket bertipe ke FEEDER.
    let bucket_typed = |u: &str| -> Option<String> {
        if u.starts_with("NEW POLE") || u.starts_with("EXISTING POLE") {
            return Some(u.to_string());
        }
        if u == "FAT" || u == "OLT" {
            return Some(u.to_string());
        }
        if u.starts_with("EXISTING JOINT") || u == "JOINT CLOSURE" || u == "JC" {
            return Some("JOINT CLOSURE".to_string());
        }
        if matches!(
            u,
            "CABLE" | "DISTRIBUTION CABLE" | "UNDERGROUND" | "FEEDER CABLE"
        ) {
            return Some("CABLE".to_string());
        }
        if u == "HH" {
            return Some("HANDHOLE".to_string());
        }
        if u == "FDT" || u == "EXT FDT" {
            return Some(u.to_string());
        }
        if u.strip_prefix('S')
            .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()))
        {
            return Some("FAT".to_string());
        }
        None
    };

    for sub in tree.children(cluster) {
        if tree.tag(sub) != folder_tag.as_str() || !title(tree, sub).starts_with("LINE") {
            continue;
        }
        let Some(mut idx) = tree.children(cluster).iter().position(|&c| c == sub) else {
            continue;
        };
        for inner in tree.children(sub) {
            if tree.tag(inner) == name_tag.as_str() {
                continue;
            }
            tree.insert_child(cluster, idx, inner);
            idx += 1;
        }
        H::drop_subtree(tree, sub);
    }

    for _ in 0..64 {
        let mut moved = false;
        for sub in tree.findall_from(cluster, &folder_tag) {
            let u = title(tree, sub);
            let Some(t) = bucket_typed(&u) else {
                continue;
            };
            let ident = u == t
                || u == "FDT"
                || u == "EXT FDT"
                || u.starts_with("NEW POLE")
                || u.starts_with("EXISTING POLE");
            let dest = if ident
                && (u == "FDT"
                    || u == "EXT FDT"
                    || u.starts_with("NEW POLE")
                    || u.starts_with("EXISTING POLE"))
            {
                feeder
            } else {
                H::get_or_create_subfolder(tree, feeder, ns, &t)
            };
            if tree.parent_of(sub) == Some(dest) {
                continue;
            }
            if ident {
                tree.append_child(dest, sub);
            } else {
                for inner in tree.children(sub) {
                    if tree.tag(inner) == name_tag.as_str() {
                        continue;
                    }
                    tree.append_child(dest, inner);
                }
                H::drop_subtree(tree, sub);
            }
            moved = true;
            break;
        }
        if !moved {
            break;
        }
    }

    // C. Semua kabel LineString di CLUSTER -> FEEDER > CABLE.
    let mut cable: Option<NodeId> = None;
    for p in tree.findall_from(cluster, &pm_tag) {
        if tree.find_first_from(p, &ls_tag).is_some() {
            let dest = match cable {
                Some(c) => c,
                None => {
                    let c = H::get_or_create_subfolder(tree, feeder, ns, "CABLE");
                    cable = Some(c);
                    c
                }
            };
            tree.append_child(dest, p);
        }
    }

    // D. Bucket HH / HANDHOLE di CLUSTER -> FEEDER > HANDHOLE.
    for sub in tree.findall_from(cluster, &folder_tag) {
        let t = title(tree, sub);
        if t == "HH" || t == "HANDHOLE" {
            let hh = H::get_or_create_subfolder(tree, feeder, ns, "HANDHOLE");
            for p in tree.children(sub) {
                if tree.tag(p) == pm_tag.as_str() {
                    tree.append_child(hh, p);
                }
            }
        }
    }

    // E. Titik sisa di CLUSTER -> JOINT CLOSURE / FAT / FEEDER root.
    let is_fat_name = |nm: &str| -> bool {
        let Some(i) = nm.rfind("-A") else {
            return false;
        };
        if i == 0 {
            return false;
        }
        let rest = &nm[i + 2..];
        !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit())
    };
    for p in tree.findall_from(cluster, &pm_tag) {
        if tree.find_first_from(p, &ls_tag).is_some() {
            continue;
        }
        let nm = tree
            .child(p, &name_tag)
            .and_then(|n| tree.text(n))
            .unwrap_or("")
            .trim()
            .to_uppercase();
        if nm.starts_with("JB") || nm.starts_with("JC") || nm.starts_with("JOINT") {
            let jc = H::get_or_create_subfolder(tree, feeder, ns, "JOINT CLOSURE");
            tree.append_child(jc, p);
        } else if is_fat_name(&nm) {
            let fat = H::get_or_create_subfolder(tree, feeder, ns, "FAT");
            tree.append_child(fat, p);
        } else {
            tree.append_child(feeder, p);
        }
    }

    // E2. JC di folder ASAL (REVIEW) -> FEEDER > JOINT CLOSURE.
    let mut doc_folders = Vec::new();
    if tree.tag(doc) == folder_tag.as_str() {
        doc_folders.push(doc);
    }
    doc_folders.extend(tree.findall_from(doc, &folder_tag));
    for rf in doc_folders {
        if !tree.is_alive(rf) || !title(tree, rf).starts_with("ASAL") {
            continue;
        }
        for p in tree.children(rf) {
            if tree.tag(p) != pm_tag.as_str() {
                continue;
            }
            let nm = tree
                .child(p, &name_tag)
                .and_then(|n| tree.text(n))
                .unwrap_or("")
                .trim()
                .to_uppercase();
            if nm.starts_with("JB") || nm.starts_with("JC") || nm.starts_with("JOINT") {
                let jc = H::get_or_create_subfolder(tree, feeder, ns, "JOINT CLOSURE");
                tree.append_child(jc, p);
            }
        }
    }

    // F. OLT / JOINT CLOSURE tingkat doc -> ke dalam FEEDER.
    for f in tree.children(doc) {
        if tree.tag(f) != folder_tag.as_str() {
            continue;
        }
        let t = title(tree, f);
        if t == "OLT" {
            let olt = H::get_or_create_subfolder(tree, feeder, ns, "OLT");
            for p in tree.children(f) {
                if tree.tag(p) == pm_tag.as_str() {
                    tree.append_child(olt, p);
                }
            }
        } else if t == "JOINT CLOSURE" || t == "EXISTING JOINT CLOSURE" {
            let jc = H::get_or_create_subfolder(tree, feeder, ns, "JOINT CLOSURE");
            for p in tree.children(f) {
                if tree.tag(p) == pm_tag.as_str() {
                    tree.append_child(jc, p);
                }
            }
        }
    }

    // G. Hapus folder kosong lain di root doc agar hanya FEEDER yang tersisa.
    for f in tree.children(doc) {
        if tree.tag(f) != folder_tag.as_str() || f == feeder {
            continue;
        }
        if tree.find_first_from(f, &pm_tag).is_some() {
            continue;
        }
        H::drop_subtree(tree, f);
    }

    tree.insert_child(doc, 0, feeder);
}
