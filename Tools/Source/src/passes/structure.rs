// Pass optimizer — port dari optimize_process_kmz.py group "structure".

use crate::kml::model::{NodeId, Tree};
use crate::passes::{classify, style};
use regex::Regex;
use std::collections::{BTreeSet, HashMap};
use std::sync::OnceLock;

/// normalize_name_dashes (optimize_process_kmz.py:7046) — strip suffix
/// "-\w+" setelah kode FAT ([Aa]\d+), kecuali SLACK HANGER / geometri
/// yang sudah dinamai.
pub fn normalize_name_dashes(tree: &mut Tree, ns: &str) {
    use crate::helpers as H;
    static DASH_RE: OnceLock<Regex> = OnceLock::new();
    let re = DASH_RE.get_or_init(|| Regex::new(r"([Aa]\d+)-(\w+)$").expect("pola statis"));
    let pm_tag = H::q(ns, "Placemark");
    let fo_tag = H::q(ns, "Folder");
    let nm_tag = H::q(ns, "name");
    let st_tag = H::q(ns, "Style");
    let href_tag = H::q(ns, "href");
    let mut targets = tree.iter_tag(&pm_tag);
    targets.extend(tree.iter_tag(&fo_tag));
    // target telah diambil; simpan utk iterasi (borrow tree mutable nanti)
    for id in targets {
        let mut style_slack: Option<bool> = None;
        for ne in tree.children(id) {
            if tree.tag(ne) != nm_tag {
                continue;
            }
            let (raw_t, txt) = match tree.text(ne) {
                Some(t) if !t.trim().is_empty() => (t, H::us(t)),
                _ => continue,
            };
            if !re.is_match(txt) && txt == raw_t {
                continue;
            }
            let nm_up = raw_t.trim().to_uppercase();
            let name_slack = nm_up.contains("SLACK") || nm_up.contains("COIL");
            if name_slack {
                continue;
            }
            let replaced = re.replace_all(txt, "$1").into_owned();
            let is_style_slack = *style_slack.get_or_insert_with(|| {
                for st in tree.findall_from(id, &st_tag) {
                    for href in tree.findall_from(st, &href_tag) {
                        if let Some(h) = tree.text(href) {
                            if h.trim().to_lowercase().ends_with("target.png") {
                                return true;
                            }
                        }
                    }
                }
                false
            });
            if is_style_slack || H::has_preserved_geometry_name(tree, id, ns) {
                continue;
            }
            tree.set_text(ne, Some(replaced));
        }
    }
}

/// create_cluster_line_group (optimize_process_kmz.py:7462) — bangun
/// CLUSTER/LINE <X> bila CLUSTER tak punya anak LINE dan tepat satu segmen.
pub fn create_cluster_line_group(tree: &mut Tree, ns: &str) -> usize {
    use crate::helpers as H;
    use std::collections::HashSet;
    static FAT_SEG_RE: OnceLock<Regex> = OnceLock::new();
    static FEEDER_CODE_RE: OnceLock<Regex> = OnceLock::new();
    let fat_seg = FAT_SEG_RE.get_or_init(|| {
        Regex::new(r"^[A-Z]{3}-[A-Z0-9]{3}-[DF]\d{2}-S(\d{2})-").expect("pola statis")
    });
    let feeder_code =
        FEEDER_CODE_RE.get_or_init(|| Regex::new(r"^[A-Z]{3}-[A-Z0-9]{3}-F\d{2}").expect("pola statis"));
    let fo_tag = H::q(ns, "Folder");
    let pm_tag = H::q(ns, "Placemark");
    let nm_tag = H::q(ns, "name");
    let clusters: Vec<NodeId> = tree
        .findall(&fo_tag)
        .into_iter()
        .filter(|f| H::folder_name(tree, *f, ns).trim().to_uppercase() == "CLUSTER")
        .collect();
    let seg_order = ["A","B","C","D","E","F","G","H","I","J"];
    let mut created = 0usize;
    for cluster in clusters {
        let has_line = tree
            .children(cluster)
            .into_iter()
            .any(|c| H::folder_name(tree, c, ns).trim().to_uppercase().starts_with("LINE "));
        if has_line {
            continue;
        }
        // segs: himpunan kode segmen dari codename FAT
        let mut segs: HashSet<String> = HashSet::new();
        for p in tree.findall(&pm_tag) {
            let Some(t) = tree.child(p, &nm_tag).and_then(|ne| tree.text(ne)) else { continue };
            let up = H::us(t).to_uppercase();
            if let Some(m) = fat_seg.captures(&up) {
                segs.insert(m[1].to_string());
            }
        }
        if segs.len() != 1 {
            continue;
        }
        let seg = segs.iter().next().cloned().unwrap();
        let letter = match seg.trim().parse::<usize>().ok().and_then(|n| {
            if n >= 1 { seg_order.get(n - 1).copied() } else { None }
        }) {
            Some(l) => l,
            None => continue,
        };
        let line = tree.create(&fo_tag);
        tree.append_child(cluster, line);
        let ln = tree.create(&nm_tag);
        tree.append_child(line, ln);
        tree.set_text(ln, Some(format!("LINE {letter}")));
        created += 1;

        // pindahkan placemark FAT ke subfolder FAT line group
        let fat_tag = H::q(ns, "Folder");
        for p in tree.findall(&pm_tag) {
            let Some(t) = tree.child(p, &nm_tag).and_then(|ne| tree.text(ne)) else { continue };
            let up = H::us(t).to_uppercase();
            let m = match fat_seg.captures(&up) { Some(m) => m, None => continue };
            if m[1] != seg {
                continue;
            }
            let sub = H::get_or_create_subfolder(tree, line, ns, "FAT");
            tree.append_child(sub, p);
        }
        // material CLUSTER dari bucket ASAL -> line group (kecuali F##)
        let buckets: Vec<NodeId> = tree.findall(&fat_tag);
        for bucket in buckets {
            let bname = H::folder_name(tree, bucket, ns);
            if !bname.trim().to_uppercase().starts_with("ASAL") {
                continue;
            }
            if bname.contains(" / ") {
                continue;
            }
            let material = match bname.split('\u{2014}').last() { Some(m) => m.trim().to_string(), None => continue };
            if material.is_empty() {
                continue;
            }
            let mu = material.to_uppercase();
            let pms: Vec<NodeId> = tree.findall_from(bucket, &pm_tag);
            for p in pms {
                let n = tree.child(p, &nm_tag).and_then(|ne| tree.text(ne));
                let pname = match n { Some(t) => H::us(t).to_uppercase(), None => String::new() };
                if feeder_code.is_match(&pname) {
                    continue;
                }
                let target = if mu == "FDT" {
                    H::get_or_create_subfolder(tree, cluster, ns, "FDT")
                } else if mu == "CABLE DISTRIBUSI" {
                    H::get_or_create_subfolder(tree, line, ns, "DISTRIBUTION CABLE")
                } else {
                    H::get_or_create_subfolder(tree, line, ns, &material)
                };
                tree.append_child(target, p);
            }
        }
    }
    created
}

/// _asal_single_material (optimize_process_kmz.py:574) — material terakhir
/// yg dikenali dlm nama ASAL, case-insensitive.
fn asal_single_material(text: &str) -> Option<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"\s+[\u{2014}-]\s*|\s+\u{2014}\s+").expect("pola statis"));
    let mut last: Option<String> = None;
    for part in re.split(text) {
        let up = part.trim().to_uppercase();
        if up.is_empty() {
            continue;
        }
        if matches!(up.as_str(), "FDT" | "HANDHOLE" | "OLT" | "POP") {
            last = Some(up);
        }
    }
    last
}

fn asal_material_target(material: &str) -> Option<(&'static str, &'static str)> {
    match material {
        "FDT" => Some(("CLUSTER", "FDT")),
        "HANDHOLE" => Some(("CLUSTER", "HANDHOLE")),
        "OLT" => Some(("FEEDER", "OLT")),
        "POP" => Some(("FEEDER", "OLT")),
        _ => None,
    }
}

fn asal_named(tree: &Tree, el: NodeId, _ns: &str, nm_tag: &str) -> bool {
    tree.child(el, nm_tag)
        .and_then(|ne| tree.text(ne))
        .map_or(false, |t| t.trim().to_uppercase().starts_with("ASAL"))
}

fn under_asal(tree: &Tree, el: NodeId, ns: &str, nm_tag: &str, fo_tag: &str) -> bool {
    let mut cur = tree.parent_of(el);
    while let Some(p) = cur {
        if tree.tag(p) == fo_tag && asal_named(tree, p, ns, nm_tag) {
            return true;
        }
        cur = tree.parent_of(p);
    }
    false
}

/// unflatten_asal_folders (optimize_process_kmz.py:587) — folder "ASAL ..."
/// dengan path dlm nama di-build ulang jadi CLUSTER/.../MATERIAL.
pub fn unflatten_asal_folders(tree: &mut Tree, ns: &str, doc: NodeId, segment_names: &[String]) {
    use crate::helpers as H;
    let fo_tag = H::q(ns, "Folder");
    let pm_tag = H::q(ns, "Placemark");
    let nm_tag = H::q(ns, "name");

    let mut target_parent = doc;
    if !segment_names.is_empty() {
        'tp: for f in tree.findall(&fo_tag) {
            if asal_named(tree, f, ns, &nm_tag) || under_asal(tree, f, ns, &nm_tag, &fo_tag) {
                continue;
            }
            if let Some(t) = tree.child(f, &nm_tag).and_then(|ne| tree.text(ne)) {
                let up = t.to_uppercase();
                if segment_names.iter().any(|seg| up.contains(&seg.to_uppercase())) {
                    target_parent = f;
                    break 'tp;
                }
            }
        }
    }

    let mut cluster_root: Option<NodeId> = None;
    for f in tree.findall(&fo_tag) {
        if asal_named(tree, f, ns, &nm_tag) || under_asal(tree, f, ns, &nm_tag, &fo_tag) {
            continue;
        }
        if let Some(t) = tree.child(f, &nm_tag).and_then(|ne| tree.text(ne)) {
            if t.trim().to_uppercase() == "CLUSTER" {
                cluster_root = Some(f);
                break;
            }
        }
    }

    let mut asal_folders: Vec<NodeId> = Vec::new();
    for f in tree.findall(&fo_tag) {
        if let Some(t) = tree.child(f, &nm_tag).and_then(|ne| tree.text(ne)) {
            let t = t.trim();
            if !t.to_uppercase().starts_with("ASAL") {
                continue;
            }
            if t.contains(" / ") {
                asal_folders.push(f);
            } else if asal_single_material(t).is_some() {
                asal_folders.push(f);
            }
        }
    }
    if asal_folders.is_empty() {
        return;
    }

    if cluster_root.is_none() {
        let cr = tree.create(&fo_tag);
        tree.append_child(target_parent, cr);
        let cn = tree.create(&nm_tag);
        tree.append_child(cr, cn);
        tree.set_text(cn, Some("CLUSTER".to_string()));
        cluster_root = Some(cr);
    }
    let cluster_root = cluster_root.unwrap();

    for f in asal_folders {
        let raw = tree
            .child(f, &nm_tag)
            .and_then(|ne| tree.text(ne))
            .map(|t| t.trim().to_string())
            .unwrap_or_default();
        let parts: Vec<String> = raw.split(" / ").map(|x| x.trim().to_string()).collect();

        let mut current_folder = cluster_root;
        let single = asal_single_material(&raw);
        if let Some(mat) = single {
            let (level_name, material) = asal_material_target(&mat).unwrap();
            // cari holder level
            let mut holder: Option<NodeId> = None;
            for cand in tree.findall(&fo_tag) {
                if H::folder_name(tree, cand, ns).trim().to_uppercase() == level_name {
                    holder = Some(cand);
                    break;
                }
            }
            let holder = match holder {
                Some(h) => h,
                None => {
                    let h = tree.create(&fo_tag);
                    tree.append_child(target_parent, h);
                    let hn = tree.create(&nm_tag);
                    tree.append_child(h, hn);
                    tree.set_text(hn, Some(level_name.to_string()));
                    h
                }
            };
            let mut dest: Option<NodeId> = None;
            for cand in tree.children(holder) {
                if H::folder_name(tree, cand, ns).trim().to_uppercase() == material {
                    dest = Some(cand);
                    break;
                }
            }
            let dest = match dest {
                Some(d) => d,
                None => {
                    let d = tree.create(&fo_tag);
                    tree.append_child(holder, d);
                    let dn = tree.create(&nm_tag);
                    tree.append_child(d, dn);
                    tree.set_text(dn, Some(material.to_string()));
                    d
                }
            };
            let pms: Vec<NodeId> = tree.findall_from(f, &pm_tag);
            for p in pms {
                tree.append_child(dest, p);
            }
            continue;
        }
        // "ASAL — LINE A" pertahankan level LINE
        static LINE_RE: OnceLock<Regex> = OnceLock::new();
        let line_re = LINE_RE.get_or_init(|| Regex::new(r"LINE\s+([A-Z])\b").expect("pola statis"));
        if let Some(m) = line_re.captures(&parts[0]) {
            let line_name = format!("LINE {} FDT 1", &m[1].to_uppercase());
            let mut matched: Option<NodeId> = None;
            for sub in tree.children(current_folder) {
                if let Some(t) = tree.child(sub, &nm_tag).and_then(|ne| tree.text(ne)) {
                    if t.trim().to_uppercase() == line_name {
                        matched = Some(sub);
                        break;
                    }
                }
            }
            let mk = match matched {
                Some(x) => x,
                None => {
                    let x = tree.create(&fo_tag);
                    tree.append_child(current_folder, x);
                    let nn = tree.create(&nm_tag);
                    tree.append_child(x, nn);
                    tree.set_text(nn, Some(line_name.clone()));
                    x
                }
            };
            current_folder = mk;
        }
        for part in &parts[1..] {
            let up = part.to_uppercase();
            let mut matched: Option<NodeId> = None;
            for sub in tree.children(current_folder) {
                if let Some(t) = tree.child(sub, &nm_tag).and_then(|ne| tree.text(ne)) {
                    if t.trim().to_uppercase() == up {
                        matched = Some(sub);
                        break;
                    }
                }
            }
            let mk = match matched {
                Some(x) => x,
                None => {
                    let x = tree.create(&fo_tag);
                    tree.append_child(current_folder, x);
                    let nn = tree.create(&nm_tag);
                    tree.append_child(x, nn);
                    tree.set_text(nn, Some(part.clone()));
                    x
                }
            };
            current_folder = mk;
        }
        let pms: Vec<NodeId> = tree.findall_from(f, &pm_tag);
        for p in pms {
            tree.append_child(current_folder, p);
        }
        // holds_dest: cluster_root ada di bawah f? f dihapus hanya bila tidak.
        let mut holds_dest = false;
        let mut cur = tree.parent_of(cluster_root);
        while let Some(c) = cur {
            if c == f {
                holds_dest = true;
                break;
            }
            cur = tree.parent_of(c);
        }
        if !holds_dest {
            tree.detach(f);
            tree.remove(f);
        }
    }
}

/// route_single_line_cables (optimize_process_kmz.py:4305) — kabel 12C/24C
/// CLUSTER dgn satu segmen pindah ke LINE group tunggalnya.
pub fn route_single_line_cables(tree: &mut Tree, ns: &str) -> usize {
    use crate::helpers as H;
    use std::collections::HashSet;
    let fo_tag = H::q(ns, "Folder");
    let pm_tag = H::q(ns, "Placemark");
    let nm_tag = H::q(ns, "name");
    static LINE_RE: OnceLock<Regex> = OnceLock::new();
    static SEG_MARK_RE: OnceLock<Regex> = OnceLock::new();
    static FEEDER_CODE_RE: OnceLock<Regex> = OnceLock::new();
    static CORE12_RE: OnceLock<Regex> = OnceLock::new();
    let line_re = LINE_RE
        .get_or_init(|| Regex::new(r"(?i)^LINE [A-Z](?: FDT \d+)?$").expect("pola statis"));
    let seg_mark =
        SEG_MARK_RE.get_or_init(|| Regex::new(r"(?i)(?:^|-)S(\d{2})(?:-|$)").expect("pola statis"));
    let feeder_code =
        FEEDER_CODE_RE.get_or_init(|| Regex::new(r"^[A-Z]{3}-[A-Z0-9]{3}-F\d{2}").expect("pola statis"));
    let core12 =
        CORE12_RE.get_or_init(|| Regex::new(r"(?:^|[\s-])(12|24)C(?:$|[\s-])").expect("pola statis"));

    let mut moved = 0usize;
    let clusters: Vec<NodeId> = tree
        .iter_tag(&fo_tag)
        .into_iter()
        .filter(|f| H::folder_name(tree, *f, ns).trim().to_uppercase() == "CLUSTER")
        .collect();
    for cluster in clusters {
        let lines: Vec<NodeId> = tree
            .children(cluster)
            .into_iter()
            .filter(|f| line_re.is_match(&H::folder_name(tree, *f, ns)))
            .collect();
        if lines.len() != 1 {
            continue;
        }
        let line0 = lines[0];
        let mut codes: HashSet<String> = HashSet::new();
        for pm in tree.findall_from(line0, &pm_tag) {
            let name = tree
                .child(pm, &nm_tag)
                .and_then(|ne| tree.text(ne))
                .unwrap_or("")
                .to_uppercase();
            for m in seg_mark.captures_iter(&name) {
                codes.insert(m[1].to_string());
            }
        }
        if codes.len() != 1 {
            continue;
        }
        let code = codes.iter().next().cloned().unwrap();
        for material in tree.children(cluster) {
            let mu = H::folder_name(tree, material, ns).trim().to_uppercase();
            if mu != "CABLE" && mu != "DISTRIBUTION CABLE" {
                continue;
            }
            let pms: Vec<NodeId> = tree.findall_from(material, &pm_tag);
            for pm in pms {
                let name = tree
                    .child(pm, &nm_tag)
                    .and_then(|ne| tree.text(ne))
                    .unwrap_or("")
                    .to_uppercase();
                let mut own: HashSet<String> = HashSet::new();
                for m in seg_mark.captures_iter(&name) {
                    own.insert(m[1].to_string());
                }
                let has_ls = tree.child(pm, &H::q(ns, "LineString")).is_some();
                if !has_ls
                    || feeder_code.is_match(&name)
                    || (!own.is_empty() && own.iter().any(|c| c != &code))
                    || !core12.is_match(&name)
                {
                    continue;
                }
                let target = H::get_or_create_subfolder(tree, line0, ns, "DISTRIBUTION CABLE");
                tree.append_child(target, pm);
                moved += 1;
            }
        }
    }
    moved
}

pub fn rename_raw_distribution_cables(tree: &mut Tree, ns: &str, segment_names: &[String]) -> usize {
    use crate::helpers as H;
    // Source designs label distribution cables with raw material names
    // ("24F", "12F C01"). The validator expects FDT-<core>C-S<nn>-AE-<len>M,
    // so derive the real name from the cable's LINE group and geometry, then
    // keep it under CLUSTER / LINE X FDT 1 / DISTRIBUTION CABLE.
    let fdt = match H::derive_project_code(tree, ns, segment_names) {
        Some(f) => f,
        None => return 0,
    };
    let fo_tag = H::q(ns, "Folder");
    let pm_tag = H::q(ns, "Placemark");
    let ls_tag = H::q(ns, "LineString");
    let nm_tag = H::q(ns, "name");

    let cluster = tree
        .findall(&fo_tag)
        .into_iter()
        .find(|f| H::folder_name(tree, *f, ns).trim().to_uppercase() == "CLUSTER");
    let cluster = match cluster {
        Some(c) => c,
        None => return 0,
    };
    let lsm = H::line_seg_map(tree, cluster, ns);

    static RAW_RE: OnceLock<Regex> = OnceLock::new();
    static LINE_RE: OnceLock<Regex> = OnceLock::new();
    let raw_re =
        RAW_RE.get_or_init(|| Regex::new(r"(?i)^(\d{1,3})\s*F(?:\s+C(\d{1,2}))?$").expect("pola statis"));
    let line_re = LINE_RE.get_or_init(|| Regex::new(r"(?i)LINE\s+([A-Z])\b").expect("pola statis"));
    let cores: [u32; 8] = [12, 24, 36, 48, 72, 96, 144, 288];

    let pms = tree.findall(&pm_tag);
    let mut renamed = 0usize;
    for p in pms {
        // hanya placemark LineString
        let ls = match tree.findall_from(p, &ls_tag).into_iter().next() {
            Some(l) => l,
            None => continue,
        };
        let name_e = tree.child(p, &nm_tag);
        let raw = match name_e.and_then(|n| tree.text(n)) {
            Some(t) => H::us(t).to_string(),
            None => String::new(),
        };
        let caps = raw_re.captures(raw.trim());
        if caps.is_none() {
            continue;
        }
        let caps = caps.unwrap();
        if H::has_preserved_geometry_name(tree, p, ns) {
            continue;
        }
        let core: u32 = match caps.get(1).and_then(|m| m.as_str().parse().ok()) {
            Some(c) => c,
            None => continue,
        };
        if !cores.contains(&core) {
            continue;
        }
        let suffix = match caps.get(2).and_then(|m| m.as_str().parse::<u32>().ok()) {
            Some(n) => format!("-C{:02}", n),
            None => String::new(),
        };

        // _line_folder_of: ancestor Folder pertama bernama "LINE ..."
        let mut line_f: Option<NodeId> = None;
        let mut cur = tree.parent_of(p);
        while let Some(c) = cur {
            if tree.tag(c) == fo_tag
                && H::folder_name(tree, c, ns).trim().to_uppercase().starts_with("LINE ")
            {
                line_f = Some(c);
                break;
            }
            cur = tree.parent_of(c);
        }
        let line_f = match line_f {
            Some(l) => l,
            None => {
                // tak ada ancestor LINE -> cari dari OriginalFolderPath
                let ofp = H::get_original_folder_path(tree, p, ns);
                let ml = ofp
                    .as_deref()
                    .and_then(|s| line_re.captures(s))
                    .and_then(|c| c.get(1).map(|m| m.as_str().to_string()));
                let letter = match ml {
                    None => continue,
                    Some(l) => l.to_uppercase(),
                };
                let line_name = format!("LINE {} FDT 1", letter);
                let mut found: Option<NodeId> = None;
                for sub in tree.children(cluster) {
                    if tree.tag(sub) != fo_tag {
                        continue;
                    }
                    if H::folder_name(tree, sub, ns).trim().to_uppercase() == line_name {
                        found = Some(sub);
                        break;
                    }
                }
                match found {
                    Some(f) => f,
                    None => {
                        let nf = tree.create(fo_tag.clone());
                        tree.append_child(cluster, nf);
                        let nn = tree.create(nm_tag.clone());
                        tree.append_child(nf, nn);
                        tree.set_text(nn, Some(line_name));
                        nf
                    }
                }
            }
        };

        // seg dari peta data-driven, else huruf LINE folder
        let seg = match lsm.seg_of(line_f).map(|s| s.to_string()) {
            Some(s) => s,
            None => {
                let nm = H::folder_name(tree, line_f, ns);
                static LETTER_RE: OnceLock<Regex> = OnceLock::new();
                let letter = LETTER_RE
                    .get_or_init(|| Regex::new(r"(?i)^LINE\s+([A-Z])").expect("pola statis"))
                    .captures(nm)
                    .and_then(|c| c.get(1).map(|m| m.as_str().to_uppercase()))
                    .unwrap_or_else(|| "A".to_string());
                if let Some(pos) = H::SEG_LINE_ORDER.iter().position(|&l| l == letter) {
                    format!("{:02}", pos + 1)
                } else {
                    "01".to_string()
                }
            }
        };

        let pts = H::coords_of(tree, ls, ns);
        let length = if pts.len() > 1 {
            H::py_round(H::line_length_m(&pts))
        } else {
            0
        };
        if length == 0 {
            continue;
        }
        let new_name = format!("{}-{}C-S{}-AE-{}M{}", fdt, core, seg, length, suffix);
        if let Some(ne) = tree.child(p, &nm_tag) {
            tree.set_text(ne, Some(new_name));
        }

        let dist = H::get_or_create_subfolder(tree, line_f, ns, "DISTRIBUTION CABLE");
        // append_child melepas p dari parent lamanya (Tree::remove akan
        // menghapus node-nya; pola ET move = langsung append).
        tree.append_child(dist, p);
        renamed += 1;
    }
    renamed
}

pub fn name_unnamed_hp_cover(tree: &mut Tree, ns: &str) -> usize {
    use crate::helpers as H;
    // A homepass point is recognisable by its preset signature —
    // homegardenbusiness icon, green ff00ff00 — whatever the name says.
    // Source designs ship them as "Untitled Placemark"; a dedicated team
    // names them later, so stamp a uniform HP COVER label now. Items whose
    // name is already real (NN-xxx etc.) are kept untouched.
    const HP_ICON: &str = "homegardenbusiness.png";
    const HP_COLOR: &str = "ff00ff00";
    let q_pm = H::q(ns, "Placemark");
    let q_name = H::q(ns, "name");
    let q_point = H::q(ns, "Point");
    let q_style = H::q(ns, "Style");
    let q_is = H::q(ns, "IconStyle");
    let q_color = H::q(ns, "color");
    let q_icon = H::q(ns, "Icon");
    let q_href = H::q(ns, "href");

    let pms = tree.findall(&q_pm);
    let mut renamed = 0usize;
    for pm in pms {
        if tree.findall_from(pm, &q_point).is_empty() {
            continue;
        }
        let n = tree.child(pm, &q_name);
        let nm = match n.and_then(|ne| tree.text(ne)) {
            Some(t) => t.trim().to_string(),
            None => String::new(),
        };
        let lower = nm.to_lowercase();
        if !nm.is_empty()
            && !lower.starts_with("untitled")
            && lower != "no name"
            && lower != "placemark"
        {
            continue;
        }
        // _inline_icon_style: pm > Style > IconStyle > (color, Icon/href)
        let (color, icon) = {
            let mut out: (Option<String>, Option<String>) = (None, None);
            if let Some(st) = tree.child(pm, &q_style) {
                if let Some(is_) = tree.child(st, &q_is) {
                    if let Some(c) = tree.child(is_, &q_color) {
                        out.0 = tree.text(c).map(|t| t.to_string());
                    }
                    if let Some(icon) = tree.child(is_, &q_icon) {
                        if let Some(h) = tree.child(icon, &q_href) {
                            out.1 = tree.text(h).map(|t| t.to_string());
                        }
                    }
                }
            }
            out
        };
        let leaf = icon
            .as_deref()
            .map(|s| s.rsplit('/').next().unwrap_or("").to_string())
            .unwrap_or_default();
        let col_ok = color
            .as_deref()
            .map(|c| c.trim().to_lowercase() == HP_COLOR)
            .unwrap_or(false);
        let in_hp_folder = {
            let mut cur = tree.parent_of(pm);
            let mut found = false;
            while let Some(p) = cur {
                if tree.tag(p) == &format!("{{{ns}}}Folder") {
                    if let Some(cname) = tree.child(p, &format!("{{{ns}}}name")) {
                        if let Some(t) = tree.text(cname) {
                            let tu = t.trim().to_ascii_uppercase();
                            if tu.contains("HP COVER") || tu.contains("HOMEPASS") {
                                found = true;
                                break;
                            }
                        }
                    }
                }
                cur = tree.parent_of(p);
            }
            found
        };
        if !in_hp_folder && (leaf != HP_ICON || !col_ok) {
            continue;
        }
        if in_hp_folder && (leaf != HP_ICON || !col_ok) {
            crate::passes::style::apply_style(tree, pm, ns, "HOMEPASS COVER", None);
        }
        match n {
            Some(ne) => tree.set_text(ne, Some("HP COVER".to_string())),
            None => {
                let nn = tree.create(q_name.clone());
                tree.append_child(pm, nn);
                tree.set_text(nn, Some("HP COVER".to_string()));
            }
        }
        renamed += 1;
    }
    renamed
}

pub fn rename_coilan_to_slack(tree: &mut Tree, ns: &str) -> usize {
    use crate::helpers as H;
    // "Coilan"/"Coil" labels are slack hang points wearing a grey pole style.
    // Rename them to SLACK and apply the SLACK preset so icon/colour/scale
    // match the standard (target.png, ff0000ff, 0.8).
    static COIL_RE: OnceLock<Regex> = OnceLock::new();
    let coil_re = COIL_RE.get_or_init(|| Regex::new(r"(?i)\bcoil(?:an|er|ing)?s?\b").expect("pola statis"));
    let q_pm = H::q(ns, "Placemark");
    let q_name = H::q(ns, "name");
    let q_point = H::q(ns, "Point");
    let pms = tree.findall(&q_pm);
    let mut renamed = 0usize;
    for pm in pms {
        let n = tree.child(pm, &q_name);
        let nm = match n.and_then(|ne| tree.text(ne)) {
            Some(t) => t.trim().to_string(),
            None => String::new(),
        };
        if nm.is_empty() || !coil_re.is_match(&nm) {
            continue;
        }
        if n.is_some() {
            tree.set_text(n.unwrap(), Some("SLACK".to_string()));
        }
        if !tree.findall_from(pm, &q_point).is_empty() {
            crate::passes::style::apply_style(tree, pm, ns, "SLACK CABLE", None);
        }
        renamed += 1;
    }
    renamed
}

pub fn fttb_has_structural_folder(tree: &Tree, ns: &str) -> bool {
    // PY:3555 — true bila ada folder bernama CLUSTER/FEEDER/FDT.
    use crate::helpers as H;
    let fo_tag = H::q(ns, "Folder");
    for f in tree.findall(&fo_tag) {
        let nm = H::folder_name(tree, f, ns).trim().to_uppercase();
        if nm == "CLUSTER" || nm == "FEEDER" || nm == "FDT" {
            return true;
        }
    }
    false
}

fn fttb_has_line(tree: &Tree, ns: &str) -> bool {
    use crate::helpers as H;
    let pm_tag = H::q(ns, "Placemark");
    let ls_tag = H::q(ns, "LineString");
    for pm in tree.iter_tag(&pm_tag) {
        if tree.find_first_from(pm, &ls_tag).is_some() {
            return true;
        }
    }
    false
}

fn line_core_from_color(color_lower: &str) -> u32 {
    match color_lower {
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

fn near_segments<'a>(
    segments: &'a [((f64, f64), (f64, f64))],
    px: f64,
    py: f64,
    tol: f64,
) -> impl Iterator<Item = ((f64, f64), (f64, f64))> + 'a {
    segments.iter().copied().filter(move |&((x1, y1), (x2, y2))| {
        let min_x = if x1 < x2 { x1 } else { x2 };
        let max_x = if x1 > x2 { x1 } else { x2 };
        let min_y = if y1 < y2 { y1 } else { y2 };
        let max_y = if y1 > y2 { y1 } else { y2 };
        !(px < min_x - tol || px > max_x + tol || py < min_y - tol || py > max_y + tol)
    })
}

fn fttb_has_olt(tree: &Tree, ns: &str, style_idx: &classify::StyleIdIndex) -> bool {
    use crate::helpers as H;
    let q_pm = H::q(ns, "Placemark");
    let q_point = H::q(ns, "Point");
    for pm in tree.iter_tag(&q_pm) {
        if tree.find_first_from(pm, &q_point).is_some()
            && H::is_olt_node(tree, pm, ns, style_idx)
        {
            return true;
        }
    }
    false
}

pub fn structure_fttb_files(tree: &mut Tree, ns: &str) {
    use crate::helpers as H;
    if fttb_has_structural_folder(tree, ns) || !fttb_has_line(tree, ns) {
        return;
    }
    let style_idx = classify::StyleIdIndex::build(tree, tree.root);
    if !fttb_has_olt(tree, ns, &style_idx) {
        return;
    }

    let doc = tree
        .find_first_from(tree.root, &H::q(ns, "Document"))
        .unwrap_or(tree.root);
    let fo_tag = H::q(ns, "Folder");
    let nm_tag = H::q(ns, "name");
    let pm_tag = H::q(ns, "Placemark");
    let ls_tag = H::q(ns, "LineString");

    let feeder = tree.create(fo_tag.as_str());
    tree.append_child(doc, feeder);
    let fn_el = tree.create(nm_tag.as_str());
    tree.append_child(feeder, fn_el);
    tree.set_text(fn_el, Some("FEEDER".to_string()));

    let mut sub_map: HashMap<&'static str, NodeId> = HashMap::new();
    for p in tree.iter_tag(&pm_tag) {
        let pn_el = tree.child(p, &nm_tag);
        let raw_name = pn_el.and_then(|n| tree.text(n)).map(str::to_string);
        let name_lower = raw_name
            .as_deref()
            .filter(|t| !t.is_empty())
            .map(|t| H::us(t).to_lowercase())
            .unwrap_or_default();

        let title: &'static str = if tree.find_first_from(p, &ls_tag).is_some() {
            "CABLE"
        } else if H::is_olt_node(tree, p, ns, &style_idx) {
            "OLT"
        } else if classify::is_jb_name(&name_lower) {
            "JOINT CLOSURE"
        } else if classify::fat_suffix_re().is_match(&name_lower)
            || classify::fat_vcode_re().is_match(&name_lower)
            || name_lower.contains("fat")
        {
            if let (Some(ne), Some(txt)) = (pn_el, raw_name.as_deref()) {
                if !txt.is_empty() {
                    tree.set_text(ne, Some(H::fix_fat_vcode_name(txt)));
                }
            }
            "FAT"
        } else {
            continue;
        };

        let target_dir = if let Some(&id) = sub_map.get(title) {
            id
        } else {
            let s = tree.create(fo_tag.as_str());
            tree.append_child(feeder, s);
            let sn = tree.create(nm_tag.as_str());
            tree.append_child(s, sn);
            tree.set_text(sn, Some(title.to_string()));
            sub_map.insert(title, s);
            s
        };
        tree.append_child(target_dir, p);
    }
}

pub fn rename_fttx_folders(tree: &mut Tree, ns: &str) {
    use crate::helpers as H;
    static TIANG_RE: OnceLock<Regex> = OnceLock::new();
    let tiang_re = TIANG_RE.get_or_init(|| Regex::new(r"^TIANG\s+(\d+)$").expect("pola statis"));

    let fo_tag = H::q(ns, "Folder");
    let nm_tag = H::q(ns, "name");
    let folders = tree.findall(&fo_tag);

    let feeder_folder = folders.iter().copied().find(|&f| {
        tree.child(f, &nm_tag)
            .and_then(|n| tree.text(n))
            .is_some_and(|t| !t.is_empty() && t.trim().eq_ignore_ascii_case("FEEDER"))
    });

    for f in folders {
        let Some(n_el) = tree.child(f, &nm_tag) else {
            continue;
        };
        let Some(raw) = tree.text(n_el).map(str::to_string) else {
            continue;
        };
        if raw.is_empty() {
            continue;
        }
        let text = raw.trim().to_uppercase();
        let mut new_text = raw.trim().to_string();

        if let Some(m) = tiang_re.captures(&text) {
            new_text = format!("NEW POLE {}-4", &m[1]);
        } else if text == "POLE NEW" {
            new_text = "NEW POLE".to_string();
        } else if text == "POLE EX" || text == "POLE EKS" {
            new_text = "EXISTING POLE".to_string();
        } else if matches!(
            text.as_str(),
            "TELKOM" | "TLKM" | "LINKNET" | "LINGNET" | "BIZNET" | "INDIHOME"
        ) {
            new_text = "EXISTING POLE PARTNER".to_string();
        } else if text == "PLN" {
            new_text = "EXISTING POLE PLN 9-4".to_string();
        } else if text == "HH" {
            new_text = "HANDHOLE".to_string();
        } else if text == "JB" {
            new_text = "JOINT CLOSURE".to_string();
        } else if matches!(text.as_str(), "SLEK CABLE" | "SLACK" | "SLACK CABLE") {
            new_text = "SLACK CABLE".to_string();
        } else if text == "HDPE" {
            new_text = "SUB DUCT 40/34".to_string();
            if let Some(ff) = feeder_folder {
                // Guard against creating an ancestor cycle if FEEDER sits inside HDPE.
                if ff != f && !tree.ancestors(ff).contains(&f) {
                    tree.append_child(ff, f);
                }
            }
        }
        tree.set_text(n_el, Some(new_text));
    }
}

pub fn dissolve_generic_pole_folders(tree: &mut Tree, ns: &str) {
    use crate::helpers as H;
    let doc = tree
        .find_first_from(tree.root, &H::q(ns, "Document"))
        .unwrap_or(tree.root);
    let feeder = H::find_feeder_folder(tree, ns, doc);
    let fo_tag = H::q(ns, "Folder");
    let pm_tag = H::q(ns, "Placemark");

    let mut changed = true;
    let mut rounds = 0usize;
    while changed && rounds < 15 {
        changed = false;
        rounds += 1;
        for cluster in tree.iter_tag(&fo_tag) {
            if !tree.is_alive(cluster) {
                continue;
            }
            if H::folder_name(tree, cluster, ns).to_uppercase() != "CLUSTER" {
                continue;
            }
            let parent_target = feeder.unwrap_or(cluster);
            for child in tree.findall_from(cluster, &fo_tag) {
                if !tree.is_alive(child) {
                    continue;
                }
                let Some(target_title) =
                    H::route_target(&H::folder_name(tree, child, ns).to_lowercase())
                else {
                    continue;
                };
                if !target_title.starts_with("NEW POLE")
                    && !target_title.starts_with("EXISTING POLE")
                {
                    continue;
                }
                let style_idx = classify::StyleIdIndex::build(tree, tree.root);
                let mut moved_any = false;
                for p in tree.findall_from(child, &pm_tag) {
                    if !tree.is_alive(p) {
                        continue;
                    }
                    let Some(typed) = classify::classify_pole_target(tree, ns, p, &style_idx)
                    else {
                        continue;
                    };
                    let sub = H::get_or_create_subfolder(tree, parent_target, ns, &typed);
                    if sub == child {
                        continue;
                    }
                    tree.append_child(sub, p);
                    moved_any = true;
                }
                if !moved_any {
                    continue;
                }
                // Keep container if any descendant resisted classification.
                if tree.find_first_from(child, &pm_tag).is_some() {
                    continue;
                }
                if child == parent_target || tree.ancestors(parent_target).contains(&child) {
                    continue;
                }
                H::drop_subtree(tree, child);
                changed = true;
            }
        }
    }
}

pub fn clean_empty_review_folders(tree: &mut Tree, ns: &str) {
    use crate::helpers as H;
    let q_folder = H::q(ns, "Folder");
    let q_pm = H::q(ns, "Placemark");
    for &(title, need_pole_word) in &[
        ("POLE", true),
        ("REVIEW_UNCLASSIFIED", false),
        ("REVIEW", false),
    ] {
        for folder in tree.findall(&q_folder) {
            if !tree.is_alive(folder) {
                continue;
            }
            let name = H::folder_name(tree, folder, ns).to_uppercase();
            if need_pole_word {
                if !name.contains("POLE") && !name.contains("TIANG") && !name.contains("PLOE") {
                    continue;
                }
            } else if name != title {
                continue;
            }
            if tree.find_first_from(folder, &q_pm).is_none() {
                H::drop_subtree(tree, folder);
            }
        }
    }
}

pub fn size_fttb_jbs(tree: &mut Tree, ns: &str) {
    use crate::helpers as H;
    let q_pm = H::q(ns, "Placemark");
    let q_ls = H::q(ns, "LineString");
    let q_style = H::q(ns, "Style");
    let q_lstyle = H::q(ns, "LineStyle");
    let q_color = H::q(ns, "color");
    let q_coords = H::q(ns, "coordinates");
    let q_point = H::q(ns, "Point");
    let q_name = H::q(ns, "name");

    type Seg = ((f64, f64), (f64, f64));
    let mut lines_data: Vec<(u32, Vec<Seg>)> = Vec::new();
    let pms = tree.findall(&q_pm);

    for &p in &pms {
        let Some(ls) = tree.find_first_from(p, &q_ls) else {
            continue;
        };
        let mut core_size: u32 = 0;
        if let Some(st) = tree.find_first_from(p, &q_style) {
            if let Some(ls_style) = tree.find_first_from(st, &q_lstyle) {
                if let Some(color) = tree.child(ls_style, &q_color) {
                    if let Some(ct) = tree.text(color) {
                        if !ct.is_empty() {
                            core_size = line_core_from_color(&ct.to_lowercase());
                        }
                    }
                }
            }
        }
        if core_size > 0 {
            if let Some(coords) = tree.child(ls, &q_coords) {
                if let Some(ct) = tree.text(coords) {
                    if !ct.is_empty() {
                        let parsed = H::parse_coords(ct);
                        let segments: Vec<Seg> = parsed.windows(2).map(|w| (w[0], w[1])).collect();
                        if !segments.is_empty() {
                            lines_data.push((core_size, segments));
                        }
                    }
                }
            }
        }
    }

    for p in pms {
        let Some(point) = tree.find_first_from(p, &q_point) else {
            continue;
        };
        let Some(pn_el) = tree.child(p, &q_name) else {
            continue;
        };
        let Some(pn_text) = tree.text(pn_el) else {
            continue;
        };
        if pn_text.is_empty() {
            continue;
        }
        let name_lower = H::us(pn_text).to_lowercase();
        if !classify::is_jb_name(&name_lower) {
            continue;
        }
        if H::kw_hit(&name_lower, classify::EXISTING_KW)
            || H::kw_hit(&H::placemark_description(tree, p, ns), classify::EXISTING_KW)
        {
            continue;
        }
        let Some(coords) = tree.child(point, &q_coords) else {
            continue;
        };
        let Some(ct) = tree.text(coords) else {
            continue;
        };
        if ct.is_empty() {
            continue;
        }
        let pt = H::parse_coords(ct);
        let Some(&(px, py)) = pt.first() else {
            continue;
        };
        let mut max_core: u32 = 0;
        for (core_size, segments) in &lines_data {
            if *core_size <= max_core {
                continue;
            }
            for ((x1, y1), (x2, y2)) in near_segments(segments, px, py, 0.0002) {
                if H::dist_point_to_segment(px, py, x1, y1, x2, y2) < 0.0002 {
                    max_core = *core_size;
                    break;
                }
            }
        }
        if max_core > 0 {
            style::apply_style(
                tree,
                p,
                ns,
                &format!("JOINT CLOSURE {max_core} CORE"),
                Some("http://maps.google.com/mapfiles/kml/shapes/forbidden.png"),
            );
        }
    }
}

pub fn detect_content_segments(tree: &Tree, ns: &str) -> Vec<String> {
    use crate::helpers as H;
    const MULTI_MIN_SEGMENT_PLACEMARKS: usize = 4;
    let pm_tag = H::q(ns, "Placemark");
    let fo_tag = H::q(ns, "Folder");
    let nm_tag = H::q(ns, "name");
    let mut counts: HashMap<String, usize> = HashMap::new();

    for tag in [&pm_tag, &fo_tag] {
        for el in tree.iter_tag(tag) {
            if let Some(t) = tree.child(el, &nm_tag).and_then(|n| tree.text(n)) {
                if !t.is_empty() {
                    for code in H::extract_segment_codes(t) {
                        *counts.entry(code).or_insert(0) += 1;
                    }
                }
            }
        }
    }

    let keep: BTreeSet<String> = counts
        .into_iter()
        .filter_map(|(c, cnt)| (cnt >= MULTI_MIN_SEGMENT_PLACEMARKS).then_some(c))
        .collect();
    if keep.len() < 2 {
        return Vec::new();
    }
    keep.into_iter().collect()
}
