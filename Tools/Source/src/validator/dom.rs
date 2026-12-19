use crate::kml::model::{NodeId, Tree};
use std::collections::HashMap;

const EARTH_R_M: f64 = 6_371_000.0;

#[inline]
pub fn local_name(tag: &str) -> &str {
    match tag.rsplit_once('}') {
        Some((_, l)) => l,
        None => tag,
    }
}

#[inline]
pub fn child(tree: &Tree, el: NodeId, local: &str) -> Option<NodeId> {
    let node = tree.nodes.get(el)?.as_ref()?;
    for &c in &node.children {
        if let Some(ce) = tree.nodes.get(c).and_then(|n| n.as_ref()) {
            if local_name(&ce.tag) == local {
                return Some(c);
            }
        }
    }
    None
}

pub fn children(tree: &Tree, el: NodeId, local: &str) -> Vec<NodeId> {
    let mut out = Vec::new();
    let Some(node) = tree.nodes.get(el).and_then(|n| n.as_ref()) else {
        return out;
    };
    for &c in &node.children {
        if let Some(ce) = tree.nodes.get(c).and_then(|n| n.as_ref()) {
            if local_name(&ce.tag) == local {
                out.push(c);
            }
        }
    }
    out
}

#[inline]
pub fn txt<'a>(tree: &'a Tree, el: NodeId, local: &str) -> &'a str {
    match child(tree, el, local) {
        Some(c) => tree.text(c).unwrap_or("").trim(),
        None => "",
    }
}

#[inline]
pub fn el_text<'a>(tree: &'a Tree, el: NodeId) -> &'a str {
    tree.text(el).unwrap_or("").trim()
}

pub fn descendants_by_local(tree: &Tree, scope: NodeId, local: &str) -> Vec<NodeId> {
    let mut out = Vec::new();
    let Some(root_node) = tree.nodes.get(scope).and_then(|n| n.as_ref()) else {
        return out;
    };
    let mut stack: Vec<NodeId> = root_node.children.iter().copied().rev().collect();
    while let Some(cur) = stack.pop() {
        let Some(el) = tree.nodes.get(cur).and_then(|n| n.as_ref()) else {
            continue;
        };
        if local_name(&el.tag) == local {
            out.push(cur);
        }
        for &c in el.children.iter().rev() {
            stack.push(c);
        }
    }
    out
}

pub fn first_descendant_by_local(tree: &Tree, scope: NodeId, local: &str) -> Option<NodeId> {
    let root_node = tree.nodes.get(scope)?.as_ref()?;
    let mut stack: Vec<NodeId> = root_node.children.iter().copied().rev().collect();
    while let Some(cur) = stack.pop() {
        let Some(el) = tree.nodes.get(cur).and_then(|n| n.as_ref()) else {
            continue;
        };
        if local_name(&el.tag) == local {
            return Some(cur);
        }
        for &c in el.children.iter().rev() {
            stack.push(c);
        }
    }
    None
}

pub fn placemarks(tree: &Tree, scope: NodeId) -> Vec<NodeId> {
    let mut out = Vec::new();
    let Some(root_node) = tree.nodes.get(scope).and_then(|n| n.as_ref()) else {
        return out;
    };
    let mut stack: Vec<NodeId> = root_node.children.iter().copied().rev().collect();
    while let Some(cur) = stack.pop() {
        let Some(el) = tree.nodes.get(cur).and_then(|n| n.as_ref()) else {
            continue;
        };
        let loc = local_name(&el.tag);
        if loc == "Placemark" {
            out.push(cur);
            let has_nested = el.children.iter().any(|&c| {
                tree.nodes.get(c).and_then(|n| n.as_ref()).is_some_and(|ce| {
                    let loc = local_name(&ce.tag);
                    loc == "Folder" || loc == "Placemark"
                })
            });
            if !has_nested {
                continue;
            }
        }
        if matches!(loc, "Style" | "StyleMap") {
            continue;
        }
        for &c in el.children.iter().rev() {
            stack.push(c);
        }
    }
    out
}

#[inline]
pub fn has_geom(tree: &Tree, pm: NodeId, geom: &str) -> bool {
    first_descendant_by_local(tree, pm, geom).is_some()
}

pub fn folders_path(tree: &Tree, pm: NodeId) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = tree.nodes.get(pm).and_then(|n| n.as_ref()).and_then(|e| e.parent);
    while let Some(pid) = cur {
        let Some(el) = tree.nodes.get(pid).and_then(|n| n.as_ref()) else {
            break;
        };
        if local_name(&el.tag) == "Folder" {
            out.push(txt(tree, pid, "name").to_string());
        }
        cur = el.parent;
    }
    out.reverse();
    out
}

pub fn data_fields(tree: &Tree, pm: NodeId) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for el in descendants_by_local(tree, pm, "SimpleData") {
        let key = tree.get(el, "name").unwrap_or("").trim().to_string();
        let val = el_text(tree, el).to_string();
        out.push((key, val));
    }
    for el in descendants_by_local(tree, pm, "Data") {
        let key = tree.get(el, "name").unwrap_or("").trim().to_string();
        let val = txt(tree, el, "value").to_string();
        out.push((key, val));
    }
    out
}

pub struct StyleIndex {
    pub styles: HashMap<String, NodeId>,
    pub maps: HashMap<String, NodeId>,
}

impl StyleIndex {
    pub fn build(tree: &Tree) -> Self {
        let mut styles = HashMap::new();
        let mut maps = HashMap::new();
        for d in tree.descendants(tree.root) {
            let Some(el) = tree.nodes.get(d).and_then(|n| n.as_ref()) else {
                continue;
            };
            let loc = local_name(&el.tag);
            if loc == "Style" {
                if let Some(id) = tree.get(d, "id") {
                    if !id.is_empty() {
                        styles.entry(id.to_string()).or_insert(d);
                    }
                }
            } else if loc == "StyleMap" {
                if let Some(id) = tree.get(d, "id") {
                    if !id.is_empty() {
                        maps.entry(id.to_string()).or_insert(d);
                    }
                }
            }
        }
        Self { styles, maps }
    }
}

pub fn coord_list_ftth(tree: &Tree, pm: NodeId, geom: &str) -> Vec<(f64, f64)> {
    let mut pts = Vec::new();
    for g in descendants_by_local(tree, pm, geom) {
        if let Some(cel) = child(tree, g, "coordinates") {
            let raw = el_text(tree, cel);
            for tok in raw.split_whitespace() {
                let mut parts = tok.split(',');
                let Some(lon_s) = parts.next() else { continue };
                let Some(lat_s) = parts.next() else { continue };
                if let (Ok(lon), Ok(lat)) = (lon_s.parse::<f64>(), lat_s.parse::<f64>()) {
                    if lon.is_finite() && lat.is_finite() {
                        pts.push((lon, lat));
                    }
                }
            }
        }
    }
    pts
}

pub fn point_lon_lat(tree: &Tree, pm: NodeId) -> Option<(f64, f64)> {
    let pt = first_descendant_by_local(tree, pm, "Point")?;
    let cel = child(tree, pt, "coordinates")?;
    let tok = el_text(tree, cel).split_whitespace().next()?;
    let mut parts = tok.split(',');
    let lon = parts.next()?.parse::<f64>().ok()?;
    let lat = parts.next()?.parse::<f64>().ok()?;
    if lon.is_finite() && lat.is_finite() {
        Some((lon, lat))
    } else {
        None
    }
}

#[inline]
pub fn dist_meters(a: (f64, f64), b: (f64, f64)) -> f64 {
    let rlat1 = a.1.to_radians();
    let rlat2 = b.1.to_radians();
    let dlat = (b.1 - a.1).to_radians();
    let dlon = (b.0 - a.0).to_radians();
    let h = (dlat / 2.0).sin().powi(2) + rlat1.cos() * rlat2.cos() * (dlon / 2.0).sin().powi(2);
    2.0 * EARTH_R_M * h.sqrt().asin()
}

pub fn seg_dist2_ftth(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let px = p.0 - (a.0 + t * dx);
    let py = p.1 - (a.1 + t * dy);
    px * px + py * py
}

pub fn document_root(tree: &Tree) -> NodeId {
    first_descendant_by_local(tree, tree.root, "Document").unwrap_or(tree.root)
}
