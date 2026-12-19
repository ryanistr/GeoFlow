// Spatial duplicate index (AppJS v3.52): same asset type + < 1 m distance.

use std::collections::HashMap;

use crate::kml::model::{NodeId, Tree};
use crate::validator::dom;

pub const DUPLICATE_NEAR_METERS: f64 = 1.0;

struct Row {
    pm: NodeId,
    asset: String,
    ll: (f64, f64),
    x: f64,
    y: f64,
}

#[inline]
fn point_xy_meters(ll: (f64, f64)) -> (f64, f64) {
    let r = std::f64::consts::PI / 180.0;
    (ll.0 * 111_320.0 * (ll.1 * r).cos(), ll.1 * 110_574.0)
}

fn uf_find(parent: &mut [usize], mut i: usize) -> usize {
    let mut r = i;
    while parent[r] != r {
        r = parent[r];
    }
    while parent[i] != i {
        let q = parent[i];
        parent[i] = r;
        i = q;
    }
    r
}

fn uf_union(parent: &mut [usize], rank: &mut [u8], a: usize, b: usize) {
    let mut ra = uf_find(parent, a);
    let mut rb = uf_find(parent, b);
    if ra == rb {
        return;
    }
    if rank[ra] < rank[rb] {
        std::mem::swap(&mut ra, &mut rb);
    }
    parent[rb] = ra;
    if rank[ra] == rank[rb] {
        rank[ra] += 1;
    }
}

pub fn build_duplicate_spatial_index(
    tree: &Tree,
    asset_type_fn: &dyn Fn(NodeId) -> String,
) -> HashMap<NodeId, String> {
    let doc = dom::document_root(tree);
    let mut rows = Vec::new();
    for pm in dom::placemarks(tree, doc) {
        if !dom::has_geom(tree, pm, "Point") {
            continue;
        }
        let asset = asset_type_fn(pm).trim().to_uppercase();
        if asset.is_empty() || asset == "UNKNOWN" || asset == "REVIEW" {
            continue;
        }
        let Some(ll) = dom::point_lon_lat(tree, pm) else {
            continue;
        };
        let (x, y) = point_xy_meters(ll);
        rows.push(Row { pm, asset, ll, x, y });
    }

    let n = rows.len();
    let mut parent: Vec<usize> = (0..n).collect();
    let mut rank = vec![0u8; n];
    let mut by_asset: HashMap<&str, HashMap<(i64, i64), Vec<usize>>> = HashMap::new();

    for (i, row) in rows.iter().enumerate() {
        let buckets = by_asset.entry(row.asset.as_str()).or_default();
        let bx = (row.x / DUPLICATE_NEAR_METERS).floor() as i64;
        let by = (row.y / DUPLICATE_NEAR_METERS).floor() as i64;
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(arr) = buckets.get(&(bx + dx, by + dy)) {
                    for &j in arr {
                        if dom::dist_meters(row.ll, rows[j].ll) < DUPLICATE_NEAR_METERS {
                            uf_union(&mut parent, &mut rank, i, j);
                        }
                    }
                }
            }
        }
        buckets.entry((bx, by)).or_default().push(i);
    }

    let mut root_min: HashMap<usize, usize> = HashMap::new();
    for i in 0..n {
        let r = uf_find(&mut parent, i);
        root_min
            .entry(r)
            .and_modify(|prev| {
                if i < *prev {
                    *prev = i;
                }
            })
            .or_insert(i);
    }

    let mut result = HashMap::with_capacity(n);
    for (i, row) in rows.iter().enumerate() {
        let r = uf_find(&mut parent, i);
        let seed = root_min[&r];
        result.insert(row.pm, format!("{}||NEAR1M||{}", row.asset, seed));
    }
    result
}

pub fn duplicate_key<'a>(index: &'a HashMap<NodeId, String>, pm: NodeId) -> &'a str {
    index.get(&pm).map(|s| s.as_str()).unwrap_or("")
}
