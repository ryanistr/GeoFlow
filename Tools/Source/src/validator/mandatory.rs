// Mandatory asset & co-location audit (AppJS v3.78 + v3.95 + v4.00 + v4.03 + v4.08).

use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;

use crate::kml::model::{NodeId, Tree};
use crate::validator::dom;

pub const FTTH_SLACK_COLOCATION_METERS: f64 = 1.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MandatoryIssue {
    pub level: String,
    pub name: String,
    pub path: String,
    pub remark: String,
}

static SUBDUCT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"SUB\s*DUCT|SUBDUCK|HDPE|(?:^|[^A-Za-z0-9_])DUCT(?:[^A-Za-z0-9_]|$)")
        .expect("valid subduct regex")
});

fn is_subduct_utility(tree: &Tree, pm: NodeId) -> bool {
    let s = format!(
        "{} / {} / {}",
        dom::folders_path(tree, pm).join(" / "),
        dom::txt(tree, pm, "name"),
        dom::txt(tree, pm, "description")
    )
    .to_uppercase();
    SUBDUCT_RE.is_match(&s)
}

fn asset_label(asset: &str) -> &str {
    match asset {
        "CUSTOMER" => "HOMEPASS",
        "JOINT CLOSURE" => "JC",
        _ => asset,
    }
}

pub fn mandatory_asset_audit(
    tree: &Tree,
    asset_type_fn: &dyn Fn(NodeId) -> String,
    level_fn: &dyn Fn(NodeId) -> String,
) -> Vec<MandatoryIssue> {
    let doc = dom::document_root(tree);
    let all_pms = dom::placemarks(tree, doc);
    let mut issues = Vec::new();

    let mut cluster_pms = Vec::new();
    let mut subfeeder_pms = Vec::new();
    let mut feeder_pms = Vec::new();
    for &pm in &all_pms {
        match level_fn(pm).as_str() {
            "CLUSTER" => cluster_pms.push(pm),
            "SUBFEEDER" => subfeeder_pms.push(pm),
            "FEEDER" => feeder_pms.push(pm),
            _ => {}
        }
    }

    let rules: [(&str, &[NodeId], &[&[&str]]); 3] = [
        (
            "CLUSTER",
            &cluster_pms,
            &[
                &["FDT"],
                &["FAT"],
                &["CUSTOMER"],
                &["POLE", "HANDHOLE"],
                &["CABLE"],
            ],
        ),
        (
            "SUBFEEDER",
            &subfeeder_pms,
            &[
                &["JOINT CLOSURE"],
                // v4.08: FDT tidak lagi wajib di SUBFEEDER.
                &["POLE", "HANDHOLE"],
                &["CABLE"],
            ],
        ),
        (
            "FEEDER",
            &feeder_pms,
            &[
                &["OLT"],
                // v3.95: FDT tidak lagi wajib di FEEDER.
            ],
        ),
    ];

    for (level, items, level_rules) in rules {
        if items.is_empty() {
            continue;
        }
        let assets: HashSet<String> = items.iter().map(|&pm| asset_type_fn(pm)).collect();
        for alternatives in level_rules {
            if alternatives.iter().any(|a| assets.contains(*a)) {
                continue;
            }
            let label = alternatives
                .iter()
                .map(|a| asset_label(a))
                .collect::<Vec<_>>()
                .join(" atau ");
            issues.push(MandatoryIssue {
                level: level.to_string(),
                name: format!("[{level}] Mandatory Asset"),
                path: level.to_string(),
                remark: format!("Mandatory {level}: {label} tidak ditemukan"),
            });
        }
    }

    let slack_pts: Vec<(f64, f64)> = all_pms
        .iter()
        .copied()
        .filter(|&pm| asset_type_fn(pm) == "SLACK HANGER" && dom::has_geom(tree, pm, "Point"))
        .filter_map(|pm| dom::point_lon_lat(tree, pm))
        .collect();

    for &pm in &all_pms {
        let asset = asset_type_fn(pm);
        if !matches!(asset.as_str(), "FDT" | "FAT" | "JOINT CLOSURE")
            || !dom::has_geom(tree, pm, "Point")
        {
            continue;
        }
        let Some(ll) = dom::point_lon_lat(tree, pm) else {
            continue;
        };
        if slack_pts
            .iter()
            .any(|&s_ll| dom::dist_meters(ll, s_ll) <= FTTH_SLACK_COLOCATION_METERS)
        {
            continue;
        }
        let lv = level_fn(pm);
        let level = if lv.is_empty() {
            "UNKNOWN".to_string()
        } else {
            lv
        };
        let raw_name = dom::txt(tree, pm, "name");
        let name = if raw_name.is_empty() {
            "(tanpa nama)".to_string()
        } else {
            raw_name.to_string()
        };
        let fp = dom::folders_path(tree, pm);
        let path = if fp.is_empty() {
            "(root)".to_string()
        } else {
            fp.join(" / ")
        };
        issues.push(MandatoryIssue {
            level,
            name,
            path,
            remark: format!(
                "Slack Hanger mandatory: {asset} tidak memiliki Slack Hanger pada titik yang sama (toleransi 1 m)"
            ),
        });
    }

    // v4.03 (isLteRelocationV400 = false): HANDHOLE per level wajib punya SUBDUCT.
    let mut by_level: Vec<(String, bool, bool)> = Vec::new();
    for &pm in &all_pms {
        let lv = level_fn(pm);
        let level = if lv.is_empty() {
            "REVIEW".to_string()
        } else {
            lv
        };
        let entry = match by_level.iter().position(|e| e.0 == level) {
            Some(idx) => &mut by_level[idx],
            None => {
                by_level.push((level, false, false));
                by_level.last_mut().expect("pushed above")
            }
        };
        if asset_type_fn(pm) == "HANDHOLE" {
            entry.1 = true;
        }
        if is_subduct_utility(tree, pm) {
            entry.2 = true;
        }
    }

    for (level, has_handhole, has_subduct) in by_level {
        if !has_handhole || has_subduct {
            continue;
        }
        issues.push(MandatoryIssue {
            level: level.clone(),
            name: format!("[{level}] Underground Mandatory"),
            path: level.clone(),
            remark: format!(
                "Mandatory Underground {level}: HANDHOLE ditemukan tetapi SUBDUCT tidak ditemukan"
            ),
        });
    }

    issues
}
