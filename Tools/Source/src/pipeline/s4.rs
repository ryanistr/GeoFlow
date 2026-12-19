use rustc_hash::FxHashMap;

use crate::pipeline::presets::{preset_for, style_element_for, style_lookup};
use crate::xml_dom::XmlNode;

fn walk_s4(
    elem: &mut XmlNode,
    path: &[String],
    colors: &FxHashMap<String, (String, String)>,
    maps: &FxHashMap<String, String>,
) {
    for ch in &mut elem.children {
        if ch.local == "Folder" {
            let mut next_path = path.to_vec();
            next_path.push(ch.folder_name().to_string());
            walk_s4(ch, &next_path, colors, maps);
        } else if ch.local == "Placemark" {
            let Some(preset) = preset_for(ch, path, colors, maps) else {
                continue;
            };
            ch.children.retain(|c| c.local != "styleUrl");
            let style = style_element_for(preset);
            if let Some(geo_idx) = ch.children.iter().position(|c| {
                matches!(
                    c.local.as_str(),
                    "Point" | "LineString" | "Polygon" | "MultiGeometry" | "Track" | "Model"
                )
            }) {
                ch.children.insert(geo_idx, style);
            }
        }
    }
}

pub fn build_s4(s3_root: &XmlNode) -> XmlNode {
    let empty_colors = FxHashMap::default();
    let empty_maps = FxHashMap::default();
    build_s4_with_lookup(s3_root, &empty_colors, &empty_maps)
}

pub fn build_s4_with_lookup(
    s3_root: &XmlNode,
    base_colors: &FxHashMap<String, (String, String)>,
    base_maps: &FxHashMap<String, String>,
) -> XmlNode {
    let mut out = s3_root.clone();
    let Some(doc) = out.document_mut() else {
        return out;
    };
    let mut colors = base_colors.clone();
    let mut maps = base_maps.clone();
    let (local_colors, local_maps) = style_lookup(Some(doc));
    for (k, v) in local_colors {
        colors.insert(k, v);
    }
    for (k, v) in local_maps {
        maps.insert(k, v);
    }
    for ch in &mut doc.children {
        if ch.local == "Folder" {
            let path = vec![ch.folder_name().to_string()];
            walk_s4(ch, &path, &colors, &maps);
        }
    }
    out
}
