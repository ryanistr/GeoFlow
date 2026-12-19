use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;

use crate::config::ATOM_NS;
use crate::xml_dom::XmlNode;

pub const L_CLUSTER: &str = "CLUSTER";
pub const L_FEEDER: &str = "FEEDER";
pub const L_SUBFEEDER: &str = "SUBFEEDER";
pub const L_REVIEW: &str = "REVIEW";

const FEEDER_LEAF: &[&str] = &[
    "olt",
    "cable feeder",
    "cable feeder 288",
    "cable feader",
    "existing cable feeder",
    "existing pole feeder",
    "existing slack cable feeder",
    "existing jb feeder",
    "existing jb",
    "new cable feeder",
    "new pole feeder",
    "new slack cable feeder",
    "new jb",
    "jb feeder",
    "jb branching feeder",
    "jb existing",
    "jb new",
    "slack cable feeder",
    "slack feeder(7)",
    "ku",
];

const REVIEW_LEAF_PART: &[&str] = &[
    "petikan",
    "reject",
    "ditolak",
    "asli",
    "customer",
    "route kabel",
    "crossing",
    "krossing",
    "tranching",
    "trenching",
    "review",
];

const FOLDER_CLUSTER_SEMANTIC: &[&str] = &[
    "pole",
    "boundary",
    "boundry",
    "housecount",
    "house count",
    "fat",
    "fdt",
    "slack",
    "cable",
    "duct",
    "distribution",
    "distribusi",
    "route",
    "feeder",
    "t-line",
    "tiang",
];

static RE_MULTI_SPACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());
static RE_SXX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"-S\d\d").unwrap());
static RE_DCODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"-D\d{2,3}").unwrap());
static RE_AXX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"-A\d\d").unwrap());
static RE_ONLY_SXX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^S\d\d$").unwrap());
static RE_LINE_NUM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bline[\s-]*\d").unwrap());
static RE_EXT_SLOT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b[a-z]\d\d \(ext\)").unwrap());

#[inline]
pub fn norm_str(nm: &str) -> String {
    RE_MULTI_SPACE
        .replace_all(&nm.trim().to_ascii_lowercase(), " ")
        .into_owned()
}

pub fn s2_leaf_level(name: &str) -> &'static str {
    let nm = norm_str(name);
    if nm == "pole feeder" {
        return L_CLUSTER;
    }
    if FEEDER_LEAF.contains(&nm.as_str()) {
        return L_FEEDER;
    }
    if nm.starts_with("sub feeder") || nm.contains("subfeeder") {
        return L_SUBFEEDER;
    }
    if nm.starts_with("fat petikan") {
        return L_CLUSTER;
    }
    if REVIEW_LEAF_PART.iter().any(|p| nm.contains(p)) || nm.starts_with("plan ") {
        return L_REVIEW;
    }
    L_CLUSTER
}

fn doc_level(name: &str) -> &'static str {
    let nm = norm_str(name);
    if RE_SXX.is_match(name) || nm == "untitled polygon" || nm == "untitled" {
        L_CLUSTER
    } else {
        L_REVIEW
    }
}

fn pm_review_level(name: &str) -> Option<&'static str> {
    if RE_SXX.is_match(name) || RE_DCODE.is_match(name) {
        return None;
    }
    let nm = norm_str(name);
    if nm.contains("route") || RE_LINE_REVIEW_NAME(&nm) {
        return Some(L_REVIEW);
    }
    None
}

#[allow(non_snake_case)]
fn RE_LINE_REVIEW_NAME(nm: &str) -> bool {
    RE_LINE_NUM.is_match(nm) || RE_EXT_SLOT.is_match(nm)
}

pub fn find_or_make_folder_idx(parent: &mut XmlNode, name: &str) -> usize {
    if let Some(pos) = parent
        .children
        .iter()
        .position(|c| c.local == "Folder" && c.folder_name() == name)
    {
        return pos;
    }
    let mut f = XmlNode::new("Folder");
    f.children.push(XmlNode::with_text("name", name));
    parent.children.push(f);
    parent.children.len() - 1
}

fn put_under(container: &mut XmlNode, names: &[String], item: XmlNode) {
    fn descend<'a>(mut cur: &'a mut XmlNode, names: &[String]) -> &'a mut XmlNode {
        for nm in names {
            let idx = find_or_make_folder_idx(cur, nm);
            cur = &mut cur.children[idx];
        }
        cur
    }
    let cur = descend(container, names);
    if item.local == "Folder" {
        let nm = item.child_text("name").unwrap_or("").to_string();
        let idx = find_or_make_folder_idx(cur, &nm);
        let tgt = &mut cur.children[idx];
        for lc in item.children {
            tgt.children.push(lc);
        }
    } else {
        cur.children.push(item);
    }
}

fn flatten_nested_documents(el: &mut XmlNode) {
    for ch in &mut el.children {
        if ch.local == "Folder" {
            flatten_nested_documents(ch);
        }
    }
    if el.local == "Folder" {
        let mut i = 0usize;
        while i < el.children.len() {
            if el.children[i].local == "Document" {
                let doc = el.children.remove(i);
                for (offset, k) in doc.children.into_iter().enumerate() {
                    el.children.insert(i + offset, k);
                }
            } else {
                i += 1;
            }
        }
    }
}

pub fn assign_pmidx(el: &mut XmlNode, counter: &mut usize) {
    for ch in &mut el.children {
        if ch.local == "Placemark" {
            ch.pmidx = Some(*counter);
            *counter += 1;
        }
        assign_pmidx(ch, counter);
    }
}

pub fn has_placemark(el: &XmlNode) -> bool {
    el.children
        .iter()
        .any(|c| c.local == "Placemark" || has_placemark(c))
}

pub fn prune_empty_folders(el: &mut XmlNode) {
    let mut i = 0usize;
    while i < el.children.len() {
        prune_empty_folders(&mut el.children[i]);
        if el.children[i].local == "Folder" && !has_placemark(&el.children[i]) {
            el.children.remove(i);
        } else {
            i += 1;
        }
    }
}

fn min_pmidx(el: &XmlNode) -> usize {
    let mut best = 1usize << 30;
    let mut stack = vec![el];
    while let Some(n) = stack.pop() {
        if n.local == "Placemark"
            && let Some(id) = n.pmidx
        {
            best = best.min(id);
        }
        for c in &n.children {
            stack.push(c);
        }
    }
    best
}

struct LevelBuckets {
    buckets: IndexMap<&'static str, XmlNode>,
}

impl LevelBuckets {
    fn new() -> Self {
        Self {
            buckets: IndexMap::new(),
        }
    }

    fn get_mut(&mut self, name: &'static str) -> &mut XmlNode {
        self.buckets.entry(name).or_insert_with(|| {
            let mut f = XmlNode::new("Folder");
            f.children.push(XmlNode::with_text("name", name));
            f
        })
    }
}

fn prune_folder(
    parent: &mut XmlNode,
    chain: &[String],
    split_pms: bool,
    levels: &mut LevelBuckets,
) {
    if split_pms {
        let mut i = 0usize;
        while i < parent.children.len() {
            if parent.children[i].local != "Placemark" {
                i += 1;
                continue;
            }
            let nm_pm = parent.children[i].child_text("name").unwrap_or("").to_string();
            let mut lvl: Option<&'static str> = None;
            let parent_norm = norm_str(parent.child_text("name").unwrap_or(""));
            if RE_ONLY_SXX.is_match(&nm_pm) && parent_norm == norm_str(&nm_pm) {
                lvl = Some(
                    if chain.iter().any(|c| norm_str(c).contains("distribusi")) {
                        L_CLUSTER
                    } else {
                        L_REVIEW
                    },
                );
            }
            if lvl.is_none() {
                lvl = pm_review_level(&nm_pm);
            }
            if lvl.is_none() {
                let nm2 = norm_str(&nm_pm);
                if RE_SXX.is_match(&nm_pm)
                    || RE_DCODE.is_match(&nm_pm)
                    || RE_AXX.is_match(&nm_pm)
                    || nm2.contains("slack")
                    || nm2.contains("pole")
                {
                    lvl = Some(L_CLUSTER);
                } else if nm2.contains("olt") {
                    lvl = Some(if chain.iter().any(|c| norm_str(c).contains("_ftn")) {
                        L_CLUSTER
                    } else {
                        L_FEEDER
                    });
                }
            }
            let resolved = lvl.unwrap_or_else(|| {
                if chain.iter().any(|c| {
                    let nc = norm_str(c);
                    FOLDER_CLUSTER_SEMANTIC.iter().any(|s| nc.contains(s))
                }) {
                    L_CLUSTER
                } else {
                    L_REVIEW
                }
            });
            if resolved == L_CLUSTER {
                i += 1;
                continue;
            }
            let pm = parent.children.remove(i);
            put_under(levels.get_mut(resolved), chain, pm);
        }
    }

    let mut i = 0usize;
    let mut orig_end = parent.children.len();
    while i < orig_end {
        if parent.children[i].local != "Folder" {
            i += 1;
            continue;
        }
        let nm = parent.children[i]
            .child_text("name")
            .unwrap_or("")
            .trim()
            .to_string();
        let low = norm_str(&nm);
        let mut next_chain = chain.to_vec();
        next_chain.push(nm.clone());

        if low == "olt" && chain.iter().any(|c| norm_str(c).contains("_ftn")) {
            prune_folder(&mut parent.children[i], &next_chain, split_pms, levels);
            i += 1;
            continue;
        }

        let lvl = s2_leaf_level(&nm);
        if low == "cluster" {
            let ch = parent.children.remove(i);
            orig_end -= 1;
            for mut sub in ch.children {
                if sub.local == "Folder" {
                    let nm_s = sub.child_text("name").unwrap_or("").trim().to_string();
                    let mut sub_chain = next_chain.clone();
                    sub_chain.push(nm_s);
                    prune_folder(&mut sub, &sub_chain, split_pms, levels);
                    parent.children.push(sub);
                }
            }
        } else if low == "feeder" {
            let ch = parent.children.remove(i);
            orig_end -= 1;
            let dest = levels.get_mut(L_FEEDER);
            for sub in ch.children {
                put_under(dest, chain, sub);
            }
        } else if lvl == L_CLUSTER {
            prune_folder(&mut parent.children[i], &next_chain, split_pms, levels);
            i += 1;
        } else {
            let ch = parent.children.remove(i);
            orig_end -= 1;
            put_under(levels.get_mut(lvl), chain, ch);
        }
    }
}

fn promote_bucket(
    target_bucket: &'static str,
    item: XmlNode,
    chain: &[String],
    levels: &mut LevelBuckets,
) {
    let split = target_bucket == L_CLUSTER;
    for ch in item.children {
        if ch.local == "Placemark" {
            levels.get_mut(target_bucket).children.push(ch);
        } else if ch.local == "Folder" {
            let nm_ch = ch.child_text("name").unwrap_or("").trim().to_string();
            let mut sub_chain = chain.to_vec();
            sub_chain.push(nm_ch);
            let mut f2 = ch;
            prune_folder(&mut f2, &sub_chain, split, levels);
            levels.get_mut(target_bucket).children.push(f2);
        }
    }
}

fn place_top(item: XmlNode, levels: &mut LevelBuckets) {
    if item.local != "Folder" {
        return;
    }
    let nm = item.child_text("name").unwrap_or("").trim().to_string();
    let low = norm_str(&nm);
    if low == "cluster" {
        promote_bucket(L_CLUSTER, item, &[], levels);
    } else if low == "feeder" {
        promote_bucket(L_FEEDER, item, &[], levels);
    } else if low == "sub feeder" || low == "subfeeder" {
        promote_bucket(L_SUBFEEDER, item, &[], levels);
    } else if low == "olt" {
        let mut oltf = {
            let bucket = levels.get_mut(L_FEEDER);
            let idx = find_or_make_folder_idx(bucket, &nm);
            // Temporarily handle child placemarks before re-attaching? Better: collect review items first.
            let _ = idx;
            Vec::new()
        };
        let mut review_items = Vec::new();
        for sub in item.children {
            if sub.local == "Placemark" {
                let sname = sub.child_text("name").unwrap_or("");
                if pm_review_level(sname) == Some(L_REVIEW) {
                    review_items.push(sub);
                } else {
                    oltf.push(sub);
                }
            } else if sub.local == "Folder" {
                oltf.push(sub);
            }
        }
        {
            let bucket = levels.get_mut(L_FEEDER);
            let idx = find_or_make_folder_idx(bucket, &nm);
            bucket.children[idx].children.extend(oltf);
        }
        if !review_items.is_empty() {
            let rev = levels.get_mut(L_REVIEW);
            let chain = vec![nm];
            for r in review_items {
                put_under(rev, &chain, r);
            }
        }
    } else {
        let lvl = s2_leaf_level(&nm);
        if matches!(lvl, L_FEEDER | L_REVIEW | L_SUBFEEDER) {
            levels.get_mut(lvl).children.push(item);
        } else {
            let mut f2 = item;
            let chain = vec![nm];
            prune_folder(&mut f2, &chain, true, levels);
            levels.get_mut(L_CLUSTER).children.push(f2);
        }
    }
}

pub fn build_s2(project_root: &XmlNode, project_name: &str) -> XmlNode {
    let mut work = project_root.clone();
    let Some(docel) = work.document_mut() else {
        return work;
    };
    flatten_nested_documents(docel);
    let mut pmidx = 0usize;
    assign_pmidx(docel, &mut pmidx);

    let mut out_root = XmlNode::new("kml");
    let mut d = XmlNode::new("Document");
    d.children.push(XmlNode::with_text("name", project_name));
    for styl in &docel.children {
        if styl.local == "Style" || styl.local == "StyleMap" {
            d.children.push(styl.clone());
        }
    }
    d.children.push(XmlNode::with_text("open", "1"));

    let top_folder_count = docel.children.iter().filter(|c| c.local == "Folder").count();
    let singletons = top_folder_count == 1;

    let mut levels = LevelBuckets::new();

    if singletons {
        let fld_idx = docel
            .children
            .iter()
            .position(|c| c.local == "Folder")
            .unwrap();
        let all_children = std::mem::take(&mut docel.children);
        let mut iter = all_children.into_iter().enumerate();

        let mut before_pms = Vec::new();
        let mut shell_opt: Option<XmlNode> = None;
        let mut after_pms = Vec::new();

        for (i, ch) in iter.by_ref() {
            if i < fld_idx {
                if ch.local == "Placemark" {
                    before_pms.push(ch);
                }
            } else if i == fld_idx {
                shell_opt = Some(ch);
            } else if ch.local == "Placemark" {
                after_pms.push(ch);
            }
        }

        for pm in before_pms {
            let nm = pm.child_text("name").unwrap_or("").to_string();
            put_under(levels.get_mut(doc_level(&nm)), &[], pm);
        }

        let mut shell = shell_opt.unwrap();
        let mut shell_kept = Vec::new();
        let mut items = Vec::new();
        for ch in shell.children.drain(..) {
            if ch.local == "Folder" {
                items.push(ch);
            } else {
                shell_kept.push(ch);
            }
        }
        shell.children = shell_kept;

        let pin_feeder = items
            .iter()
            .any(|t| t.child_text("name").is_some_and(|n| n == "FEEDER"));

        for item in items {
            place_top(item, &mut levels);
        }
        for pm in after_pms {
            let nm = pm.child_text("name").unwrap_or("").to_string();
            put_under(levels.get_mut(doc_level(&nm)), &[], pm);
        }

        let mut bucket_vec: Vec<(&'static str, XmlNode)> = levels.buckets.into_iter().collect();
        bucket_vec.sort_by_key(|(nm, node)| {
            let pin = if pin_feeder && *nm == L_FEEDER { 0u8 } else { 1u8 };
            (pin, min_pmidx(node))
        });
        for (_, b) in bucket_vec {
            shell.children.push(b);
        }
        d.children.push(shell);
    } else {
        let mut items = Vec::new();
        let mut doc_extra = Vec::new();
        for ch in docel.children.drain(..) {
            if ch.local == "Folder" {
                items.push(ch);
            } else if ch.local == "Placemark" {
                doc_extra.push(ch);
            }
        }
        let pin_feeder = items
            .iter()
            .any(|t| t.child_text("name").is_some_and(|n| n == "FEEDER"));
        for item in items {
            place_top(item, &mut levels);
        }
        for pm in doc_extra {
            let nm = pm.child_text("name").unwrap_or("").to_string();
            put_under(levels.get_mut(doc_level(&nm)), &[], pm);
        }

        let mut bucket_vec: Vec<(&'static str, XmlNode)> = levels.buckets.into_iter().collect();
        bucket_vec.sort_by_key(|(nm, node)| {
            let pin = if pin_feeder && *nm == L_FEEDER { 0u8 } else { 1u8 };
            (pin, min_pmidx(node))
        });
        for (_, b) in bucket_vec {
            d.children.push(b);
        }
    }

    let mut link = XmlNode::new("atom:link");
    link.attrs = vec![
        ("rel".into(), "app".into()),
        (
            "href".into(),
            "https://www.google.com/earth/about/versions/#earth-pro".into(),
        ),
        ("title".into(), "Google Earth Pro 7.3.7.1155".into()),
        ("xmlns:atom".into(), ATOM_NS.into()),
    ];
    d.children.push(link);
    prune_empty_folders(&mut d);
    out_root.children.push(d);
    out_root
}
