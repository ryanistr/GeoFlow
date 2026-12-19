// Pass optimizer — port dari optimize_process_kmz.py group "normalize".
// Stub awal; port oleh subagent. Jaga pub signature tetap cocok dgn optimize.rs.

use crate::helpers as H;
use crate::kml::model::{NodeId, Tree};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// `drop_unreferenced_styles` (py:4935) — buang Style/StyleMap yang tak
/// dicapai styleUrl PLACEMARK (rantai StyleMap→Pair→styleUrl diikutkan).
/// Elemen tanpa id juga dibuang (PY: `None in keep` adalah False).
pub fn drop_unreferenced_styles(tree: &mut Tree, ns: &str) -> usize {
    drop_unreferenced_styles_impl(tree, ns, true)
}

/// Buang Style/StyleMap ber-`id` yang tak dicapai `<styleUrl>` mana pun,
/// tanpa menyentuh inline `<Style>` tak ber-`id` yang masih dibaca pass relokasi.
pub fn drop_unreferenced_id_styles(tree: &mut Tree, ns: &str) -> usize {
    drop_unreferenced_styles_impl(tree, ns, false)
}

fn drop_unreferenced_styles_impl(tree: &mut Tree, ns: &str, drop_no_id: bool) -> usize {
    let root_id = tree.root;
    let q_style = H::q(ns, "Style");
    let q_map = H::q(ns, "StyleMap");
    let q_url = H::q(ns, "styleUrl");
    let q_pair = H::q(ns, "Pair");
    let q_pm = H::q(ns, "Placemark");

    let mut style_els: Vec<NodeId> = Vec::new();
    let mut map_els: Vec<NodeId> = Vec::new();
    let mut styles: HashMap<String, NodeId> = HashMap::new();
    let mut maps: HashMap<String, NodeId> = HashMap::new();
    for el in tree.descendants(root_id) {
        let t = tree.tag(el);
        if t == q_style.as_str() {
            style_els.push(el);
            if let Some(sid) = tree.get(el, "id") {
                styles.entry(sid.to_string()).or_insert(el);
            }
        } else if t == q_map.as_str() {
            map_els.push(el);
            if let Some(mid) = tree.get(el, "id") {
                maps.entry(mid.to_string()).or_insert(el);
            }
        }
    }

    let ref_id = |t: Option<&str>| -> String {
        let t = t.unwrap_or("").trim();
        if let Some(rest) = t.strip_prefix('#') {
            rest.trim().to_string()
        } else {
            String::new()
        }
    };

    let mut queue: Vec<String> = Vec::new();
    for pm in tree.findall_from(root_id, &q_pm) {
        for &url in &tree[pm].children {
            if tree.tag(url) != q_url.as_str() {
                continue;
            }
            let rid = ref_id(tree.text(url));
            if !rid.is_empty() {
                queue.push(rid);
            }
        }
    }

    let mut keep_styles: HashSet<String> = HashSet::new();
    let mut keep_maps: HashSet<String> = HashSet::new();
    let mut seen: HashSet<String> = HashSet::new();
    while let Some(rid) = queue.pop() {
        if !seen.insert(rid.clone()) {
            continue;
        }
        if let Some(&style_el) = styles.get(&rid) {
            keep_styles.insert(rid);
            let _ = style_el;
            continue;
        }
        if let Some(&smap) = maps.get(&rid) {
            keep_maps.insert(rid);
            for pair in tree.findall_from(smap, &q_pair) {
                for style in tree.findall_from(pair, &q_style) {
                    if let Some(sid) = tree.get(style, "id") {
                        keep_styles.insert(sid.to_string());
                    }
                }
                for url in tree.findall_from(pair, &q_url) {
                    let nxt = ref_id(tree.text(url));
                    if !nxt.is_empty() {
                        queue.push(nxt);
                    }
                }
            }
        }
    }

    let mut removed = 0usize;
    let mut to_remove: Vec<NodeId> = Vec::with_capacity(style_els.len() + map_els.len());
    for (els, keep) in [(&style_els, &keep_styles), (&map_els, &keep_maps)] {
        for &el in els {
            let keep_it = match tree.get(el, "id") {
                Some(i) => keep.contains(i),
                None => !drop_no_id,
            };
            if keep_it {
                continue;
            }
            if tree.parent_of(el).is_some() {
                to_remove.push(el);
                removed += 1;
            }
        }
    }
    tree.remove_batch(&to_remove);
    removed
}

pub fn drop_named_asset_twins(tree: &mut Tree, ns: &str) -> usize {
    use crate::kml::model::NodeId;
    use std::sync::OnceLock;

    fn asset_class(label: &str) -> &'static str {
        static RE_OLT: OnceLock<Regex> = OnceLock::new();
        static RE_FDT: OnceLock<Regex> = OnceLock::new();
        static RE_FAT: OnceLock<Regex> = OnceLock::new();
        static RE_JC: OnceLock<Regex> = OnceLock::new();
        static RE_POLE: OnceLock<Regex> = OnceLock::new();
        static RE_HH: OnceLock<Regex> = OnceLock::new();
        static RE_CUST: OnceLock<Regex> = OnceLock::new();

        let upper = label.to_uppercase();
        if RE_OLT
            .get_or_init(|| Regex::new(r"\bPOP\b|\bOLT\b").expect("pola statis"))
            .is_match(&upper)
        {
            return "OLT";
        }
        if RE_FDT
            .get_or_init(|| Regex::new(r"\bFDT\b").expect("pola statis"))
            .is_match(&upper)
        {
            return "FDT";
        }
        if RE_FAT
            .get_or_init(|| Regex::new(r"\bFAT\b|\bOTB\b").expect("pola statis"))
            .is_match(&upper)
        {
            return "FAT";
        }
        if RE_JC
            .get_or_init(|| Regex::new(r"\bJB\d*\b|\bJOINT\b").expect("pola statis"))
            .is_match(&upper)
        {
            return "JOINT CLOSURE";
        }
        if RE_POLE
            .get_or_init(|| Regex::new(r"\bPOLE\b|\bTIANG\b").expect("pola statis"))
            .is_match(&upper)
        {
            return "POLE";
        }
        if RE_HH
            .get_or_init(|| Regex::new(r"\bHH\b|\bHANDHOLE\b").expect("pola statis"))
            .is_match(&upper)
        {
            return "HANDHOLE";
        }
        if RE_CUST
            .get_or_init(|| Regex::new(r"\bHP\b|HOMEPASS|HOUSE COUNT").expect("pola statis"))
            .is_match(&upper)
        {
            return "CUSTOMER";
        }
        ""
    }

    fn site_of(label: &str) -> String {
        static RE_WORDS: OnceLock<Regex> = OnceLock::new();
        static RE_NON_ALNUM: OnceLock<Regex> = OnceLock::new();

        let mut upper = label.to_uppercase();
        for word in [
            "MTI", "EMR", "PLN", "TELKOM", "PARTNER", "LINKNET", "BIZNET", "INDIHOME",
        ] {
            upper = upper.replace(word, " ");
        }
        let re_words = RE_WORDS.get_or_init(|| {
            Regex::new(
                r"\bPOP\b|\bOLT\b|\bFDT\b|\bFAT\b|\bOTB\b|\bJB\d*\b|\bJOINT\b|\bPOLE\b|\bTIANG\b|\bHH\b|\bHANDHOLE\b|\bHP\b|HOMEPASS|HOUSE COUNT",
            )
            .expect("pola statis")
        });
        let stripped = re_words.replace_all(&upper, " ");
        let re_non_alnum =
            RE_NON_ALNUM.get_or_init(|| Regex::new(r"[^A-Z0-9]+").expect("pola statis"));
        re_non_alnum.replace_all(&stripped, "").into_owned()
    }

    struct PointEntry {
        pm: NodeId,
        xy: (f64, f64),
        cls: &'static str,
        label: String,
        label_upper: String,
        site: String,
    }

    let pm_tag = H::q(ns, "Placemark");
    let mut points: Vec<PointEntry> = Vec::new();
    for pm in tree.iter_tag(&pm_tag) {
        let label = H::placemark_name(tree, pm, ns)
            .unwrap_or("")
            .trim()
            .to_string();
        let Some(xy) = H::point_of(tree, pm, ns) else {
            continue;
        };
        let cls = asset_class(&label);
        if cls.is_empty() {
            continue;
        }
        let label_upper = label.to_uppercase();
        let site = site_of(&label);
        points.push(PointEntry {
            pm,
            xy,
            cls,
            label,
            label_upper,
            site,
        });
    }

    let mut removed = 0usize;
    for index in 0..points.len() {
        let pm = points[index].pm;
        if !tree.is_alive(pm) {
            continue;
        }
        for other_index in 0..points.len() {
            if other_index == index {
                continue;
            }
            let this = &points[index];
            let other = &points[other_index];
            if other.cls != this.cls || other.site != this.site || other.site.is_empty() {
                continue;
            }
            if norm_port::near_m(this.xy, other.xy) >= 1.0 {
                continue;
            }
            // Keep class-prefixed label; reproduces Python's asymmetric tie-break.
            let keep_other = other.label_upper.starts_with(this.cls);
            let keep_this = this.label_upper.starts_with(this.cls);
            let mut drop_this = keep_other && !keep_this;
            if !drop_this && keep_this && !keep_other {
                drop_this = this.label > other.label;
            }
            if !drop_this || tree.parent_of(pm).is_none() {
                continue;
            }
            H::drop_subtree(tree, pm);
            removed += 1;
            break;
        }
    }
    removed
}

/// `flatten_material_folders` (py:5675) — angkat material CLUSTER yang
/// terlalu dalam ke LINE group-nya. Bentuk per-rumah (`HP COVER/B04`),
/// material dobel, atau salinan LINE di dalam material dilipat rata.
/// JOINT CLOSURE hanya diangkat bila tak ada item di target dalam radius
/// duplikat (1 m).
pub fn flatten_material_folders(tree: &mut Tree, ns: &str) -> usize {
    use std::sync::OnceLock;
    fn line_re() -> &'static regex::Regex {
        static R: OnceLock<regex::Regex> = OnceLock::new();
        R.get_or_init(|| regex::Regex::new(r"(?i)^LINE\s+[A-Z](?:\s+FDT\s+\d+)?$").unwrap())
    }

    let root_id = tree.root;
    let q_pm = H::q(ns, "Placemark");
    let q_folder = H::q(ns, "Folder");
    let dup_radius_m = 1.0f64;

    // job pra-ambil agar pohon bisa diubah saat pemindahan
    struct Job {
        pm: NodeId,
        target_parent: NodeId,
    }
    let mut jobs: Vec<Job> = Vec::new();

    'pm: for pm in tree.findall_from(root_id, &q_pm) {
        let chain: Vec<NodeId> = tree
            .ancestors(pm)
            .into_iter()
            .filter(|a| tree.tag(*a) == q_folder.as_str())
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let names: Vec<String> = chain
            .iter()
            .map(|&f| H::folder_name(tree, f, ns).to_uppercase())
            .collect();
        let Some(cluster_index) = names.iter().position(|n| n == "CLUSTER") else {
            continue;
        };
        let mut line_index = None;
        for index in cluster_index + 1..names.len() {
            if line_re().is_match(&names[index]) {
                line_index = Some(index);
                break;
            }
        }
        let Some(line_index) = line_index else {
            continue;
        };
        let material_index = line_index + 1;
        if material_index >= names.len() {
            continue;
        }
        let material = names[material_index].clone();
        if line_re().is_match(&material) {
            continue;
        }
        let rest = &names[material_index + 1..];
        if rest.is_empty() {
            continue;
        }
        let mut broken = rest[0] == material || line_re().is_match(&rest[0]);
        if !broken && material == "HP COVER" {
            broken = true;
        }
        let joint_shape = !broken && material == "JOINT CLOSURE";
        if !broken && !joint_shape {
            continue;
        }
        let line_folder = chain[line_index];
        let material_parent = match tree.parent_of(pm) {
            Some(p) => p,
            None => continue,
        };
        // target = folder material langsung di bawah LINE (buat bila tak ada)
        let mut target = None;
        for c in tree.children(line_folder) {
            if tree.tag(c) == q_folder.as_str()
                && H::folder_name(tree, c, ns).eq_ignore_ascii_case(&material)
            {
                target = Some(c);
                break;
            }
        }
        let target = match target {
            Some(t) => t,
            None => {
                let sub = tree.create(q_folder.clone());
                tree.append_child(line_folder, sub);
                let nm = tree.create(H::q(ns, "name"));
                tree.append_child(sub, nm);
                tree.set_text(nm, Some(material.clone()));
                sub
            }
        };
        if material_parent == target {
            continue;
        }
        if !broken && material == "JOINT CLOSURE" {
            let xy = match H::point_of(tree, pm, ns) {
                Some(xy) => xy,
                None => {
                    jobs.push(Job { pm, target_parent: target });
                    continue;
                }
            };
            let mut clash = false;
            for other in tree.findall_from(target, &q_pm) {
                if other == pm {
                    continue;
                }
                if let Some(oxy) = H::point_of(tree, other, ns) {
                    if H::haversine_m(xy, oxy) < dup_radius_m {
                        clash = true;
                        break;
                    }
                }
            }
            if clash {
                continue 'pm;
            }
        }
        jobs.push(Job { pm, target_parent: target });
    }

    let mut moved = 0usize;
    for job in jobs {
        // pastikan target masih ada (pass tak menghapus folder; aman)
        if !tree.is_alive(job.pm) {
            continue;
        }
        let parent = match tree.parent_of(job.pm) {
            Some(p) => p,
            None => continue,
        };
        if parent == job.target_parent {
            continue;
        }
        tree.append_child(job.target_parent, job.pm);
        moved += 1;
    }
    moved
}

pub fn drop_unnamed_twins(tree: &mut Tree, ns: &str) -> usize {
    use crate::kml::model::NodeId;

    let pm_tag = H::q(ns, "Placemark");
    let mut named: Vec<((f64, f64), &'static str)> = Vec::new();
    let mut unnamed: Vec<(NodeId, (f64, f64), &'static str)> = Vec::new();

    for pm in tree.iter_tag(&pm_tag) {
        let label = H::placemark_name(tree, pm, ns).unwrap_or("").trim();
        let Some(xy) = H::point_of(tree, pm, ns) else {
            continue;
        };
        let leaf_upper = norm_port::nearest_folder_upper(tree, pm, ns);
        let cls = norm_port::classify_asset(label, &leaf_upper, true);
        if cls.is_empty() {
            continue;
        }
        if label.is_empty() {
            unnamed.push((pm, xy, cls));
        } else {
            named.push((xy, cls));
        }
    }

    let mut removed = 0usize;
    for (pm, xy, cls) in unnamed {
        if !named
            .iter()
            .any(|&(other, other_cls)| norm_port::near_m(xy, other) < 1.0 && other_cls == cls)
        {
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

pub fn home_line_groups_from_fat(tree: &mut Tree, ns: &str) -> usize {
    use crate::kml::model::NodeId;
    use std::collections::{BTreeSet, HashMap};
    use std::sync::OnceLock;

    fn seg_of(label: &str) -> Option<usize> {
        static FAT_SEG_RE: OnceLock<Regex> = OnceLock::new();
        static SEG_FALLBACK_RE: OnceLock<Regex> = OnceLock::new();

        let upper = H::us(label).to_uppercase();
        let fat_seg = FAT_SEG_RE.get_or_init(|| {
            Regex::new(r"^[A-Z]{3}-[A-Z0-9]{3}-[DF]\d{2}-S(\d{2})-").expect("pola statis")
        });
        if let Some(c) = fat_seg.captures(&upper) {
            return c.get(1).and_then(|m| m.as_str().parse::<usize>().ok());
        }
        let fallback = SEG_FALLBACK_RE
            .get_or_init(|| Regex::new(r"-S(\d{1,2})(?:-|$)").expect("pola statis"));
        fallback
            .captures(&upper)
            .and_then(|c| c.get(1))
            .and_then(|m| m.as_str().parse::<usize>().ok())
    }

    fn is_housepass_point(label: &str) -> bool {
        static HP_RE: OnceLock<Regex> = OnceLock::new();
        HP_RE
            .get_or_init(|| Regex::new(r"(?i)^(?:\d{1,4}|NN)$").expect("pola statis"))
            .is_match(label)
    }

    let pm_tag = H::q(ns, "Placemark");
    let fo_tag = H::q(ns, "Folder");

    let mut fat_anchors: Vec<(NodeId, (f64, f64), &'static str)> = Vec::new();
    for pm in tree.iter_tag(&pm_tag) {
        let label = H::placemark_name(tree, pm, ns).unwrap_or("").trim();
        if !fat_anchor_re().is_match(label) {
            continue;
        }
        let Some(seg) = seg_of(label) else {
            continue;
        };
        if seg < 1 || seg > H::SEG_LINE_ORDER.len() {
            continue;
        }
        let Some(xy) = H::point_of(tree, pm, ns) else {
            continue;
        };
        fat_anchors.push((pm, xy, H::SEG_LINE_ORDER[seg - 1]));
    }
    if fat_anchors.is_empty() {
        return 0;
    }

    let Some(cluster) = tree
        .iter_tag(&fo_tag)
        .into_iter()
        .find(|&f| H::folder_name(tree, f, ns).to_uppercase() == "CLUSTER")
    else {
        return 0;
    };
    let has_line = tree.children(cluster).into_iter().any(|c| {
        tree.tag(c) == fo_tag.as_str()
            && H::folder_name(tree, c, ns).to_uppercase().starts_with("LINE ")
    });
    if has_line {
        return 0;
    }

    let letters: BTreeSet<&'static str> = fat_anchors.iter().map(|a| a.2).collect();
    let mut line_of: HashMap<&'static str, NodeId> = HashMap::new();
    for letter in letters {
        let folder =
            H::get_or_create_subfolder(tree, cluster, ns, &format!("LINE {letter} FDT 1"));
        line_of.insert(letter, folder);
    }

    for &(pm, _xy, letter) in &fat_anchors {
        let Some(&lf) = line_of.get(letter) else {
            continue;
        };
        let dest = H::get_or_create_subfolder(tree, lf, ns, "FAT");
        if tree.parent_of(pm).is_none() {
            continue;
        }
        tree.append_child(dest, pm);
    }

    let mut moved = 0usize;
    for pm in tree.iter_tag(&pm_tag) {
        let label = H::placemark_name(tree, pm, ns).unwrap_or("").trim();
        if !is_housepass_point(label) {
            continue;
        }
        let in_olt = norm_port::ancestor_folder_names_upper(tree, pm, ns)
            .iter()
            .any(|f| f == "OLT");
        if !in_olt {
            continue;
        }
        let Some(xy) = H::point_of(tree, pm, ns) else {
            continue;
        };
        let mut best_letter = fat_anchors[0].2;
        let mut best_d = norm_port::near_m(xy, fat_anchors[0].1);
        for &(_, axy, letter) in &fat_anchors[1..] {
            let d = norm_port::near_m(xy, axy);
            if d < best_d {
                best_d = d;
                best_letter = letter;
            }
        }
        let Some(&lf) = line_of.get(best_letter) else {
            continue;
        };
        let dest = H::get_or_create_subfolder(tree, lf, ns, "HP COVER");
        if tree.parent_of(pm).is_none() {
            continue;
        }
        tree.append_child(dest, pm);
        moved += 1;
    }
    moved
}

pub fn drop_placeholder_twins(tree: &mut Tree, ns: &str) -> usize {
    use crate::kml::model::NodeId;
    use std::sync::OnceLock;

    static PLACEHOLDER_RE: OnceLock<Regex> = OnceLock::new();
    static DESIGN_TAIL_RE: OnceLock<Regex> = OnceLock::new();
    static CLOSURE_TAIL_RE: OnceLock<Regex> = OnceLock::new();

    let placeholder_re = PLACEHOLDER_RE
        .get_or_init(|| Regex::new(r"(?i)(?:^|[-_])XXX(?:[-_]|\d|$)").expect("pola statis"));
    let design_tail_re = DESIGN_TAIL_RE
        .get_or_init(|| Regex::new(r"(?i)-(S\d{1,2}(?:-A\d{1,3})?)$").expect("pola statis"));
    let closure_tail_re = CLOSURE_TAIL_RE
        .get_or_init(|| Regex::new(r"(?i)(S\d{1,2}-JB\d+)$").expect("pola statis"));

    struct Entry {
        pm: Option<NodeId>,
        xy: (f64, f64),
        cls: &'static str,
        label_chars: usize,
        tail: String,
        closure: String,
        placeholder: bool,
    }

    let pm_tag = H::q(ns, "Placemark");
    let mut items: Vec<Entry> = Vec::new();
    for pm in tree.iter_tag(&pm_tag) {
        let label = H::placemark_name(tree, pm, ns).unwrap_or("").trim();
        if label.is_empty() {
            continue;
        }
        let Some(xy) = H::point_of(tree, pm, ns) else {
            continue;
        };
        let leaf_upper = norm_port::nearest_folder_upper(tree, pm, ns);
        let cls = norm_port::classify_asset(label, &leaf_upper, false);
        if cls.is_empty() {
            continue;
        }
        let tail = design_tail_re
            .captures(label)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().to_uppercase())
            .unwrap_or_default();
        let closure = closure_tail_re
            .captures(label)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().to_uppercase())
            .unwrap_or_default();
        items.push(Entry {
            pm: Some(pm),
            xy,
            cls,
            label_chars: label.chars().count(),
            tail,
            closure,
            placeholder: placeholder_re.is_match(label),
        });
    }

    let mut removed = 0usize;
    for i in 0..items.len() {
        if !items[i].placeholder || items[i].tail.is_empty() {
            continue;
        }
        let Some(pm) = items[i].pm else {
            continue;
        };
        for j in 0..items.len() {
            if i == j || items[j].placeholder {
                continue;
            }
            if items[j].cls != items[i].cls || items[j].tail != items[i].tail {
                continue;
            }
            if norm_port::near_m(items[i].xy, items[j].xy) >= 1.0 {
                continue;
            }
            if tree.is_alive(pm) && tree.parent_of(pm).is_some() {
                H::drop_subtree(tree, pm);
                items[i].pm = None;
                removed += 1;
            }
            break;
        }
    }

    for i in 0..items.len() {
        if items[i].pm.is_none() || items[i].closure.is_empty() {
            continue;
        }
        for j in 0..items.len() {
            if i == j || items[j].pm.is_none() {
                continue;
            }
            if items[j].cls != items[i].cls || items[j].closure != items[i].closure {
                continue;
            }
            if norm_port::near_m(items[i].xy, items[j].xy) >= 1.0 {
                continue;
            }
            let drop_idx = if items[i].placeholder && !items[j].placeholder {
                i
            } else if items[j].placeholder && !items[i].placeholder {
                j
            } else if items[i].label_chars < items[j].label_chars {
                i
            } else {
                continue;
            };
            if let Some(pm) = items[drop_idx].pm {
                if tree.is_alive(pm) && tree.parent_of(pm).is_some() {
                    H::drop_subtree(tree, pm);
                    items[drop_idx].pm = None;
                    removed += 1;
                }
            }
            break;
        }
    }
    removed
}

pub fn flatten_hp_uncover_nest(tree: &mut Tree, ns: &str) -> usize {
    const COVER: &str = "HP COVER";
    const UNCOVER: &str = "HP UNCOVER";

    let fo_tag = H::q(ns, "Folder");
    let pm_tag = H::q(ns, "Placemark");
    let mut moved = 0usize;

    for pm in tree.iter_tag(&pm_tag) {
        let chain = norm_port::ancestor_folders(tree, pm, ns);
        let names: Vec<String> = chain
            .iter()
            .map(|&f| H::folder_name(tree, f, ns).to_uppercase())
            .collect();
        let Some(cluster_index) = names.iter().position(|n| n == "CLUSTER") else {
            continue;
        };
        if !names.iter().any(|n| n == COVER) || !names.iter().any(|n| n == UNCOVER) {
            continue;
        }
        let Some(line_index) =
            (cluster_index + 1..names.len()).find(|&i| line_label_re().is_match(&names[i]))
        else {
            continue;
        };
        let material_index = line_index + 1;
        if material_index >= names.len() || names[material_index] != UNCOVER {
            continue;
        }
        if names.len() != material_index + 2 || names[material_index + 1] != COVER {
            continue;
        }
        let line_folder = chain[line_index];
        let Some(target) = tree.children(line_folder).into_iter().find(|&c| {
            tree.tag(c) == fo_tag.as_str()
                && H::folder_name(tree, c, ns).to_uppercase() == UNCOVER
        }) else {
            continue;
        };
        let Some(parent) = tree.parent_of(pm) else {
            continue;
        };
        if parent == target {
            continue;
        }
        tree.append_child(target, pm);
        moved += 1;
    }
    moved
}

/// `assign_fat_anchors_to_line` (py:5985) — anchor FAT (`-S##-A##`) diletakkan
/// di LINE group segmennya; LINE group dibuat (`LINE X FDT 1`) bila belum
/// ada. Anchor yang sudah di dalam LINE group dibiarkan.
fn line_label_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)^LINE\s+([A-Z])(?:\s+FDT\s+(\d+))?$").unwrap())
}
fn fat_anchor_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)\bS\d{1,3}\s*-\s*A\d{1,3}\b").unwrap())
}
fn seg_of_label(label_upper: &str) -> Option<u32> {
    static R: OnceLock<Regex> = OnceLock::new();
    let re = R.get_or_init(|| Regex::new(r"-S(\d{1,2})(?:-|$)").unwrap());
    re.captures(label_upper)
        .and_then(|c| c.get(1).and_then(|m| m.as_str().parse::<u32>().ok()))
}

pub fn assign_fat_anchors_to_line(tree: &mut Tree, ns: &str) -> usize {
    let folder_tag = H::q(ns, "Folder");
    let name_tag = H::q(ns, "name");
    let pm_tag = H::q(ns, "Placemark");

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

    // LINE group per huruf (anak langsung CLUSTER)
    let mut line_of: Vec<(String, NodeId)> = Vec::new();
    for c in tree.children(cluster).into_iter() {
        if tree.tag(c) != folder_tag.as_str() {
            continue;
        }
        let nm = H::folder_name(tree, c, ns).trim().to_uppercase();
        if let Some(m) = line_label_re().captures(&nm) {
            if let Some(letter) = m.get(1).map(|x| x.as_str().to_uppercase()) {
                if !line_of.iter().any(|(l, _)| *l == letter) {
                    line_of.push((letter, c));
                }
            }
        }
    }

    // kandidat: anchor FAT yang belum berada di dalam folder LINE manapun
    let mut candidates: Vec<(NodeId, String)> = Vec::new();
    for pm in tree.findall_from(tree.root, &pm_tag) {
        let label = match tree.child(pm, &name_tag) {
            Some(n) => tree.text(n).map(|t| t.trim().to_string()).unwrap_or_default(),
            None => continue,
        };
        if label.is_empty() || !fat_anchor_re().is_match(&label) {
            continue;
        }
        let Some(seg) = seg_of_label(&label.to_uppercase()) else {
            continue;
        };
        if seg < 1 || seg > H::SEG_LINE_ORDER.len() as u32 {
            continue;
        }
        let letter = H::SEG_LINE_ORDER[(seg - 1) as usize].to_uppercase();
        // sudah di dalam LINE group? biarkan (nomor FDT-nya berlaku)
        let mut in_line = false;
        for anc in tree.ancestors(pm) {
            if tree.tag(anc) == folder_tag.as_str()
                && line_label_re()
                    .is_match(&H::folder_name(tree, anc, ns).trim().to_uppercase())
            {
                in_line = true;
                break;
            }
        }
        if in_line {
            continue;
        }
        candidates.push((pm, letter));
    }

    let mut moved = 0usize;
    for (pm, letter) in candidates {
        if !tree.is_alive(pm) {
            continue;
        }
        // line folder untuk huruf (buat `LINE X FDT 1` bila tak ada)
        let mut line_folder = line_of.iter().find(|(l, _)| *l == letter).map(|(_, f)| *f);
        if line_folder.is_none() {
            let title = format!("LINE {letter} FDT 1");
            let nf = tree.create(folder_tag.clone());
            tree.append_child(cluster, nf);
            let nm = tree.create(name_tag.clone());
            tree.append_child(nf, nm);
            tree.set_text(nm, Some(title));
            line_of.push((letter, nf));
            line_folder = Some(nf);
        }
        let line_folder = line_folder.unwrap();
        // dest FAT di dalam LINE (create bila tak ada)
        let mut dest = None;
        for c in tree.children(line_folder).into_iter() {
            if tree.tag(c) == folder_tag.as_str()
                && H::folder_name(tree, c, ns).eq_ignore_ascii_case("FAT")
            {
                dest = Some(c);
                break;
            }
        }
        let dest = match dest {
            Some(d) => d,
            None => {
                let nf = tree.create(folder_tag.clone());
                tree.append_child(line_folder, nf);
                let nm = tree.create(name_tag.clone());
                tree.append_child(nf, nm);
                tree.set_text(nm, Some("FAT".into()));
                nf
            }
        };
        if tree.parent_of(pm) == Some(dest) {
            continue;
        }
        tree.append_child(dest, pm);
        moved += 1;
    }
    moved
}

/// `route_fdt_folder_fats` (py:6086) — anchor FAT yang parkir di bucket
/// FDT/EXT FDT, atau loose langsung di bawah LINE folder, dipindah ke
/// `LINE X [FDT n]/FAT`. Marker (HC)/(Tn) dibiarkan (premis terhitung).
fn seg_idx_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    // padanan `(?<![A-Z0-9])` tanpa lookbehind: alternatif konsumsi
    R.get_or_init(|| Regex::new(r"(?:^|[^A-Z0-9])S(\d{1,2})[-\s]+(\d{1,4})\s*$").unwrap())
}
fn hc_tube_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\((?:HC|T#?\d*)\)").unwrap())
}

/// ensure(parent, name) — folder anak case-insensitive, dibuat bila tak ada.
fn ensure_subfolder(tree: &mut Tree, parent: NodeId, ns: &str, title: &str) -> NodeId {
    H::get_or_create_subfolder(tree, parent, ns, title)
}

pub fn route_fdt_folder_fats(tree: &mut Tree, ns: &str) -> usize {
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

    // LINE group per huruf (anak langsung CLUSTER)
    let mut line_groups: Vec<(String, Vec<NodeId>)> = Vec::new();
    for c in tree.children(cluster).into_iter() {
        if tree.tag(c) != folder_tag.as_str() {
            continue;
        }
        let nm = H::folder_name(tree, c, ns).trim().to_uppercase();
        if let Some(m) = line_label_re().captures(&nm) {
            if let Some(letter) = m.get(1).map(|x| x.as_str().to_uppercase()) {
                if let Some(slot) = line_groups.iter_mut().find(|(l, _)| *l == letter) {
                    slot.1.push(c);
                } else {
                    line_groups.push((letter, vec![c]));
                }
            }
        }
    }

    fn pick_line(tree: &Tree, ns: &str, line_groups: &[(String, Vec<NodeId>)], letter: &str) -> Option<NodeId> {
        let folder_tag = H::q(ns, "Folder");
        let Some(group) = line_groups.iter().find(|(l, _)| l == letter) else {
            return None;
        };
        // group yang sudah punya subfolder FAT menang
        for cand in &group.1 {
            for sub in tree.children(*cand).into_iter() {
                if tree.tag(sub) == folder_tag.as_str()
                    && H::folder_name(tree, sub, ns).trim().to_uppercase() == "FAT"
                {
                    return Some(*cand);
                }
            }
        }
        group.1.first().copied()
    }

    // sweep 1: anchor di bucket FDT / EXT FDT (py:6149)
    let mut jobs: Vec<(NodeId, String)> = Vec::new();
    for fdt in tree.findall_from(tree.root, &folder_tag) {
        let nm = H::folder_name(tree, fdt, ns).trim().to_uppercase();
        if nm != "FDT" && nm != "EXT FDT" {
            continue;
        }
        for pm in tree.children(fdt).into_iter() {
            if tree.tag(pm) != pm_tag.as_str() {
                continue;
            }
            let label = match tree.child(pm, &name_tag) {
                Some(n) => tree.text(n).map(|t| t.trim().to_string()).unwrap_or_default(),
                None => continue,
            };
            let Some(seg) = seg_idx_re()
                .captures(&H::us(&label).to_uppercase())
                .and_then(|c| c.get(1).and_then(|m| m.as_str().parse::<u32>().ok()))
            else {
                continue;
            };
            if seg < 1 || seg > H::SEG_LINE_ORDER.len() as u32 {
                continue;
            }
            let letter = H::SEG_LINE_ORDER[(seg - 1) as usize].to_uppercase();
            jobs.push((pm, letter));
        }
    }

    let mut moved = 0usize;
    for (pm, letter) in jobs {
        if !tree.is_alive(pm) {
            continue;
        }
        let line_folder = match pick_line(tree, ns, &line_groups, &letter) {
            Some(l) => l,
            None => {
                let title = format!("LINE {letter} FDT 1");
                let nf = ensure_subfolder(tree, cluster, ns, &title);
                if let Some(slot) = line_groups.iter_mut().find(|(l, _)| *l == letter) {
                    slot.1.push(nf);
                } else {
                    line_groups.push((letter, vec![nf]));
                }
                nf
            }
        };
        let dest = ensure_subfolder(tree, line_folder, ns, "FAT");
        if tree.parent_of(pm) == Some(dest) {
            continue;
        }
        tree.append_child(dest, pm);
        moved += 1;
    }

    // sweep 2: anchor loose langsung di bawah LINE folder (py:6177)
    let mut jobs2: Vec<(NodeId, NodeId, String)> = Vec::new();
    let flat: Vec<NodeId> = line_groups.iter().flat_map(|(_, g)| g.iter().copied()).collect();
    for line_folder in flat {
        for pm in tree.children(line_folder).into_iter() {
            if tree.tag(pm) != pm_tag.as_str() {
                continue;
            }
            let label = match tree.child(pm, &name_tag) {
                Some(n) => tree.text(n).map(|t| t.trim().to_string()).unwrap_or_default(),
                None => continue,
            };
            let upper = label.to_uppercase();
            let Some(seg) = seg_idx_re()
                .captures(&H::us(&upper))
                .and_then(|c| c.get(1).and_then(|m| m.as_str().parse::<u32>().ok()))
            else {
                continue;
            };
            if hc_tube_re().is_match(&upper) {
                continue;
            }
            if seg < 1 || seg > H::SEG_LINE_ORDER.len() as u32 {
                continue;
            }
            let letter = H::SEG_LINE_ORDER[(seg - 1) as usize].to_uppercase();
            jobs2.push((pm, line_folder, letter));
        }
    }
    for (pm, line_folder, letter) in jobs2 {
        if !tree.is_alive(pm) {
            continue;
        }
        let cand = pick_line(tree, ns, &line_groups, &letter).unwrap_or(line_folder);
        let dest = ensure_subfolder(tree, cand, ns, "FAT");
        if tree.parent_of(pm) == Some(dest) {
            continue;
        }
        tree.append_child(dest, pm);
        moved += 1;
    }
    moved
}

pub fn normalize_pole_type_folder(tree: &mut Tree, ns: &str) -> usize {
    use crate::kml::model::NodeId;
    use std::sync::OnceLock;

    const STANDARD: &[&str] = &["7-4", "9-4", "7-3", "7-2.5"];

    fn pole_re() -> &'static Regex {
        static R: OnceLock<Regex> = OnceLock::new();
        R.get_or_init(|| {
            Regex::new(r"(?i)^(NEW POLE|EXISTING POLE (?:MTI|EMR|PLN|PARTNER))\s+(.+)$")
                .expect("pola statis")
        })
    }

    fn context_of(tree: &Tree, folder: NodeId, ns: &str, pm_tag: &str) -> String {
        let mut parts = vec![H::folder_name(tree, folder, ns).to_string()];
        for pm in tree.findall_from(folder, pm_tag) {
            if let Some(t) = H::placemark_name(tree, pm, ns) {
                if !t.is_empty() {
                    parts.push(t.to_string());
                }
            }
        }
        parts.join(" ").to_uppercase()
    }

    fn has_standard_token(ctx: &str, tok: &str) -> bool {
        let bytes = ctx.as_bytes();
        for (start, _) in ctx.match_indices(tok) {
            let prev_ok = start == 0 || !bytes[start - 1].is_ascii_digit();
            let end = start + tok.len();
            let next_ok = end == bytes.len() || !bytes[end].is_ascii_digit();
            if prev_ok && next_ok {
                return true;
            }
        }
        false
    }

    let fo_tag = H::q(ns, "Folder");
    let pm_tag = H::q(ns, "Placemark");
    let nm_tag = H::q(ns, "name");
    let mut renamed = 0usize;

    for folder in tree.iter_tag(&fo_tag) {
        let name = H::folder_name(tree, folder, ns).to_string();
        let Some(cap) = pole_re().captures(&name) else {
            continue;
        };
        let (Some(m_family), Some(m_type)) = (cap.get(1), cap.get(2)) else {
            continue;
        };
        let family = m_family.as_str();
        let pole_type = m_type.as_str().trim();
        if STANDARD.contains(&pole_type.to_uppercase().as_str()) {
            continue;
        }
        let ctx = context_of(tree, folder, ns, &pm_tag);
        let found = STANDARD
            .iter()
            .copied()
            .find(|&std_tok| has_standard_token(&ctx, std_tok));
        let new_type = found.unwrap_or("7-4");
        let new_name = format!("{family} {new_type}");
        if new_name == name {
            continue;
        }
        let Some(fn_node) = tree.child(folder, &nm_tag) else {
            continue;
        };
        tree.set_text(fn_node, Some(new_name));
        renamed += 1;
    }
    renamed
}

pub fn flatten_level_material_folders(tree: &mut Tree, ns: &str) -> usize {
    let pm_tag = H::q(ns, "Placemark");
    let mut moved = 0usize;
    for pm in tree.iter_tag(&pm_tag) {
        let chain = norm_port::ancestor_folders(tree, pm, ns);
        if chain.len() < 3 {
            continue;
        }
        let names: Vec<String> = chain
            .iter()
            .map(|&f| H::folder_name(tree, f, ns).to_uppercase())
            .collect();
        let Some(level_index) = names
            .iter()
            .rposition(|n| n == "FEEDER" || n == "SUBFEEDER")
        else {
            continue;
        };
        let material_index = level_index + 1;
        if material_index >= chain.len() {
            continue;
        }
        let material = chain[material_index];
        if names[material_index] == "BOUNDARY INFO" {
            continue;
        }
        if material_index + 1 >= names.len() {
            continue;
        }
        let Some(parent) = tree.parent_of(pm) else {
            continue;
        };
        if parent == material {
            continue;
        }
        tree.append_child(material, pm);
        moved += 1;
    }
    moved
}

pub fn rescue_review_homepass(tree: &mut Tree, ns: &str) -> usize {
    use crate::kml::model::NodeId;
    use std::collections::HashMap;
    use std::sync::OnceLock;

    fn is_homepass(tree: &Tree, pm: NodeId, ns: &str, name: &str, folders: &[String]) -> bool {
        static HOUSE_NAME_RE: OnceLock<Regex> = OnceLock::new();
        static HOUSE_FOLDER_RE: OnceLock<Regex> = OnceLock::new();

        let house_name_re = HOUSE_NAME_RE.get_or_init(|| {
            Regex::new(r"(?i)^\d{1,4}$|^NN(?:-\[\d+:Point\])?$").expect("pola statis")
        });
        if house_name_re.is_match(name) {
            return true;
        }
        let house_folder_re = HOUSE_FOLDER_RE.get_or_init(|| {
            Regex::new(r"(?i)HP\s*COVER|HOMEPASS|HOUSE\s*COUNT").expect("pola statis")
        });
        if folders.iter().any(|f| house_folder_re.is_match(f)) {
            return true;
        }
        let style_tag = H::q(ns, "Style");
        let href_tag = H::q(ns, "href");
        for st in std::iter::once(pm).chain(tree.descendants(pm)) {
            if tree.tag(st) != style_tag.as_str() {
                continue;
            }
            for hr in std::iter::once(st).chain(tree.descendants(st)) {
                if tree.tag(hr) == href_tag.as_str()
                    && tree
                        .text(hr)
                        .unwrap_or("")
                        .trim()
                        .to_lowercase()
                        .ends_with("homegardenbusiness.png")
                {
                    return true;
                }
            }
        }
        false
    }

    let fo_tag = H::q(ns, "Folder");
    let pm_tag = H::q(ns, "Placemark");

    let Some(cluster) = tree
        .iter_tag(&fo_tag)
        .into_iter()
        .find(|&f| H::folder_name(tree, f, ns).to_uppercase() == "CLUSTER")
    else {
        return 0;
    };

    let mut line_folders: HashMap<String, NodeId> = HashMap::new();
    for child in tree.children(cluster) {
        if tree.tag(child) != fo_tag.as_str() {
            continue;
        }
        let upper = H::folder_name(tree, child, ns).to_uppercase();
        if let Some(cap) = line_label_re().captures(&upper) {
            if let Some(letter) = cap.get(1) {
                line_folders.entry(letter.as_str().to_string()).or_insert(child);
            }
        }
    }
    if line_folders.is_empty() {
        return 0;
    }

    let mut fat_anchors: Vec<((f64, f64), String)> = Vec::new();
    for pm in tree.iter_tag(&pm_tag) {
        let folders = norm_port::ancestor_folder_names_upper(tree, pm, ns);
        let leaf = folders.last().map(String::as_str).unwrap_or("");
        if leaf != "FAT" {
            continue;
        }
        let Some(xy) = H::point_of(tree, pm, ns) else {
            continue;
        };
        for folder in folders.iter().rev() {
            let upper = folder.to_uppercase();
            if let Some(cap) = line_label_re().captures(&upper) {
                if let Some(letter) = cap.get(1) {
                    let key = letter.as_str();
                    if line_folders.contains_key(key) {
                        fat_anchors.push((xy, key.to_string()));
                        break;
                    }
                }
            }
        }
    }
    if fat_anchors.is_empty() {
        return 0;
    }

    let mut moved = 0usize;
    for pm in tree.iter_tag(&pm_tag) {
        let folders = norm_port::ancestor_folder_names_upper(tree, pm, ns);
        let name = H::placemark_name(tree, pm, ns).unwrap_or("").trim();
        if !is_homepass(tree, pm, ns, name, &folders) {
            continue;
        }
        let leaf = folders.last().map(String::as_str).unwrap_or("");
        let in_review = folders.iter().any(|f| f == "REVIEW");
        let hp_at_cluster_root = leaf == "HP COVER"
            && folders.iter().any(|f| f == "CLUSTER")
            && !folders.join(" ").contains("LINE");
        if !(in_review || hp_at_cluster_root) {
            continue;
        }
        let Some(xy) = H::point_of(tree, pm, ns) else {
            continue;
        };
        let mut best_idx = 0usize;
        let mut best_d = norm_port::near_m(xy, fat_anchors[0].0);
        for (idx, anchor) in fat_anchors.iter().enumerate().skip(1) {
            let d = norm_port::near_m(xy, anchor.0);
            if d < best_d {
                best_d = d;
                best_idx = idx;
            }
        }
        let Some(&line_folder) = line_folders.get(&fat_anchors[best_idx].1) else {
            continue;
        };
        let target = H::get_or_create_subfolder(tree, line_folder, ns, "HP COVER");
        if tree.parent_of(pm).is_none() {
            continue;
        }
        tree.append_child(target, pm);
        moved += 1;
    }
    moved
}

pub fn fix_misplaced_cables(tree: &mut Tree, ns: &str) -> usize {
    use crate::kml::model::NodeId;
    use std::sync::OnceLock;

    fn core_of(name: &str) -> Option<u32> {
        static CORE_RE: OnceLock<Regex> = OnceLock::new();
        CORE_RE
            .get_or_init(|| Regex::new(r"-(\d{2,3})C(?:-|$)").expect("pola statis"))
            .captures(name)
            .and_then(|c| c.get(1))
            .and_then(|m| m.as_str().parse::<u32>().ok())
    }

    fn segment_of(name: &str) -> Option<&str> {
        static SEG_RE: OnceLock<Regex> = OnceLock::new();
        SEG_RE
            .get_or_init(|| Regex::new(r"-S(\d{2})-").expect("pola statis"))
            .captures(name)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str())
    }

    fn feeder_cable_folder(tree: &mut Tree, ns: &str, cluster: NodeId, fo_tag: &str) -> NodeId {
        let feeder = tree
            .findall(fo_tag)
            .into_iter()
            .find(|&f| H::folder_name(tree, f, ns).to_uppercase() == "FEEDER")
            .unwrap_or_else(|| {
                let par = tree.parent_of(cluster).unwrap_or(tree.root);
                H::get_or_create_subfolder(tree, par, ns, "FEEDER")
            });
        H::get_or_create_subfolder(tree, feeder, ns, "CABLE")
    }

    let fo_tag = H::q(ns, "Folder");
    let pm_tag = H::q(ns, "Placemark");
    let ls_tag = H::q(ns, "LineString");

    let Some(cluster) = tree
        .findall(&fo_tag)
        .into_iter()
        .find(|&f| H::folder_name(tree, f, ns).to_uppercase() == "CLUSTER")
    else {
        return 0;
    };

    let lsm = H::line_seg_map(tree, cluster, ns);
    let mut moved = 0usize;

    for pm in tree.iter_tag(&pm_tag) {
        if tree.find_first_from(pm, &ls_tag).is_none() {
            continue;
        }
        let names = norm_port::ancestor_folder_names_upper(tree, pm, ns);
        let nm = H::placemark_name(tree, pm, ns).unwrap_or("").trim();
        let core = core_of(nm);
        let seg_line = if core.is_some_and(|c| c <= 24) && !lsm.seg_to_line.is_empty() {
            segment_of(nm).and_then(|seg| lsm.line_of(seg))
        } else {
            None
        };

        let target = if names.iter().any(|n| n == "FDT") {
            Some(match seg_line {
                Some(line) => H::get_or_create_subfolder(tree, line, ns, "DISTRIBUTION CABLE"),
                None => feeder_cable_folder(tree, ns, cluster, &fo_tag),
            })
        } else if names.iter().any(|n| n == "FEEDER") && core.is_some_and(|c| c <= 24) {
            seg_line.map(|line| H::get_or_create_subfolder(tree, line, ns, "DISTRIBUTION CABLE"))
        } else {
            None
        };

        let Some(target) = target else {
            continue;
        };
        tree.append_child(target, pm);
        moved += 1;
    }
    moved
}

mod norm_port {
    use crate::helpers as H;
    use crate::kml::model::{NodeId, Tree};
    use regex::Regex;
    use std::sync::OnceLock;

    pub(super) fn near_m(a: (f64, f64), b: (f64, f64)) -> f64 {
        let dx = (b.0 - a.0) * 111_320.0 * ((a.1 + b.1) / 2.0).to_radians().cos();
        let dy = (b.1 - a.1) * 110_540.0;
        dx.hypot(dy)
    }

    pub(super) fn ancestor_folders(tree: &Tree, pm: NodeId, ns: &str) -> Vec<NodeId> {
        let fo_tag = H::q(ns, "Folder");
        let mut chain: Vec<NodeId> = tree
            .ancestors(pm)
            .into_iter()
            .filter(|&a| tree.tag(a) == fo_tag.as_str())
            .collect();
        chain.reverse();
        chain
    }

    pub(super) fn ancestor_folder_names_upper(tree: &Tree, pm: NodeId, ns: &str) -> Vec<String> {
        ancestor_folders(tree, pm, ns)
            .into_iter()
            .map(|f| H::folder_name(tree, f, ns).to_uppercase())
            .collect()
    }

    pub(super) fn nearest_folder_upper(tree: &Tree, pm: NodeId, ns: &str) -> String {
        let fo_tag = H::q(ns, "Folder");
        tree.ancestors(pm)
            .into_iter()
            .find(|&a| tree.tag(a) == fo_tag.as_str())
            .map(|f| H::folder_name(tree, f, ns).to_uppercase())
            .unwrap_or_default()
    }

    pub(super) fn classify_asset(
        label: &str,
        leaf_upper: &str,
        include_utility: bool,
    ) -> &'static str {
        static RE_HP: OnceLock<Regex> = OnceLock::new();
        static RE_OLT: OnceLock<Regex> = OnceLock::new();
        static RE_FDT: OnceLock<Regex> = OnceLock::new();
        static RE_FAT: OnceLock<Regex> = OnceLock::new();
        static RE_JC: OnceLock<Regex> = OnceLock::new();
        static RE_POLE: OnceLock<Regex> = OnceLock::new();
        static RE_HH: OnceLock<Regex> = OnceLock::new();

        let re_hp = RE_HP.get_or_init(|| Regex::new(r"\bHP\b").expect("pola statis"));
        let re_olt = RE_OLT.get_or_init(|| Regex::new(r"\bOLT\b|\bPOP\b").expect("pola statis"));
        let re_fdt = RE_FDT.get_or_init(|| Regex::new(r"\bFDT\b").expect("pola statis"));
        let re_fat = RE_FAT.get_or_init(|| Regex::new(r"\bFAT\b|\bOTB\b").expect("pola statis"));
        let re_jc = RE_JC.get_or_init(|| Regex::new(r"\bJB\d*\b|\bJOINT\b").expect("pola statis"));
        let re_pole =
            RE_POLE.get_or_init(|| Regex::new(r"\bPOLE\b|\bTIANG\b").expect("pola statis"));
        let re_hh = RE_HH.get_or_init(|| Regex::new(r"\bHH\b|\bHANDHOLE\b").expect("pola statis"));

        let upper = label.to_uppercase();
        if leaf_upper == "HP COVER" || upper.contains("HOMEPASS") || re_hp.is_match(&upper) {
            return "CUSTOMER";
        }
        if leaf_upper == "OLT" || re_olt.is_match(&upper) {
            return "OLT";
        }
        if leaf_upper == "FDT" || re_fdt.is_match(&upper) {
            return "FDT";
        }
        if leaf_upper == "FAT" || re_fat.is_match(&upper) {
            return "FAT";
        }
        if leaf_upper == "JOINT CLOSURE" || re_jc.is_match(&upper) {
            return "JOINT CLOSURE";
        }
        if leaf_upper.contains("POLE") || leaf_upper.contains("TIANG") || re_pole.is_match(&upper)
        {
            return "POLE";
        }
        if leaf_upper.contains("HANDHOLE") || re_hh.is_match(&upper) {
            return "HANDHOLE";
        }
        if include_utility && (leaf_upper.contains("SUBDUCT") || leaf_upper.contains("SEWER")) {
            return "UTILITY";
        }
        ""
    }
}
