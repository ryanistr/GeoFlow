use rustc_hash::FxHashMap;

use crate::xml_dom::XmlNode;

#[inline]
pub fn get_point(pm: &XmlNode) -> Option<(f64, f64)> {
    let coord = pm
        .child("Point")
        .and_then(|p| p.child_text("coordinates"))?;
    let mut parts = coord.trim().split(',');
    let x = parts.next()?.trim().parse::<f64>().ok()?;
    let y = parts.next()?.trim().parse::<f64>().ok()?;
    Some((x, y))
}

pub fn get_line(pm: &XmlNode) -> Option<Vec<(f64, f64)>> {
    let coord = pm
        .child("LineString")
        .and_then(|l| l.child_text("coordinates"))?;
    let mut pts = Vec::new();
    for tok in coord.split_whitespace() {
        let mut parts = tok.split(',');
        if let (Some(xs), Some(ys)) = (parts.next(), parts.next())
            && let (Ok(x), Ok(y)) = (xs.parse::<f64>(), ys.parse::<f64>())
        {
            pts.push((x, y));
        }
    }
    Some(pts)
}

pub fn polygon_outer_coords(pm: &XmlNode) -> Option<&str> {
    pm.child("Polygon")?
        .child("outerBoundaryIs")?
        .child("LinearRing")?
        .child_text("coordinates")
}

pub fn polygon_perimeter(pm: &XmlNode) -> f64 {
    let Some(coord) = polygon_outer_coords(pm) else {
        return 0.0;
    };
    let mut pts = Vec::new();
    for tok in coord.split_whitespace() {
        let mut parts = tok.split(',');
        if let (Some(xs), Some(ys)) = (parts.next(), parts.next())
            && let (Ok(x), Ok(y)) = (xs.parse::<f64>(), ys.parse::<f64>())
        {
            pts.push((x, y));
        }
    }
    let mut per = 0.0;
    for w in pts.windows(2) {
        per += (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
    }
    per
}

pub fn bbox_area(pm: &XmlNode) -> f64 {
    let Some(coord) = polygon_outer_coords(pm) else {
        return 0.0;
    };
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut any = false;
    for tok in coord.split_whitespace() {
        let mut parts = tok.split(',');
        if let (Some(xs), Some(ys)) = (parts.next(), parts.next())
            && let (Ok(x), Ok(y)) = (xs.parse::<f64>(), ys.parse::<f64>())
        {
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
            any = true;
        }
    }
    if !any {
        0.0
    } else {
        (max_x - min_x) * (max_y - min_y)
    }
}

pub fn dist_pt_seg(x: f64, y: f64, pts: &[(f64, f64)]) -> f64 {
    let mut best = 1e18_f64;
    for w in pts.windows(2) {
        let (ax, ay) = w[0];
        let (bx, by) = w[1];
        let vx = bx - ax;
        let vy = by - ay;
        let wx = x - ax;
        let wy = y - ay;
        let l2 = vx * vx + vy * vy;
        let t = if l2 == 0.0 {
            0.0
        } else {
            ((wx * vx + wy * vy) / l2).clamp(0.0, 1.0)
        };
        let px = ax + t * vx;
        let py = ay + t * vy;
        best = best.min((x - px).hypot(y - py));
    }
    best * 111_000.0
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LineKey {
    pub dcode: Option<u32>,
    pub sec: String,
}

pub struct LineIndex {
    pub lines: Vec<(LineKey, Vec<Vec<(f64, f64)>>)>,
    cache: FxHashMap<(u64, u64), Option<LineKey>>,
}

impl LineIndex {
    pub fn new(entries: Vec<(LineKey, Vec<Vec<(f64, f64)>>)>) -> Self {
        Self {
            lines: entries,
            cache: FxHashMap::default(),
        }
    }

    pub fn assign(&mut self, x: f64, y: f64) -> Option<LineKey> {
        let key = (x.to_bits(), y.to_bits());
        if let Some(cached) = self.cache.get(&key) {
            return cached.clone();
        }
        let mut best: Option<LineKey> = None;
        let mut bd = 1e18_f64;
        for (lk, polylines) in &self.lines {
            for pts in polylines {
                let dd = dist_pt_seg(x, y, pts);
                if dd < bd {
                    bd = dd;
                    best = Some(lk.clone());
                }
            }
        }
        self.cache.insert(key, best.clone());
        best
    }
}
