// Pass style — port tabel preset + apply_style (optimize_process_kmz.py:18-99,
// 535-564). Dipakai rename_coilan_to_slack, relocate_and_style_jbs,
// relocate_fdt_hp_counters, restyle_all_placemarks, dll.

use crate::kml::model::{NodeId, Tree};

#[derive(Clone, Copy)]
pub enum Preset {
    Point {
        color: &'static str,
        scale: Option<&'static str>,
        href: Option<&'static str>,
    },
    Line {
        color: &'static str,
        width: Option<&'static str>,
    },
}

/// `presets` (optimize_process_kmz.py:18) — tabelpreset icon/line standar.
/// Kata kunciNama preset harus persis seperti di PY (dipakai sebagai key).
pub fn preset(name: &str) -> Option<Preset> {
    use Preset::*;
    const P: &[(&str, Preset)] = &[
        // CABLES
        ("CABLE ADSS 12 CORE", Line { color: "ffffaa00", width: Some("3.0") }),
        ("CABLE ADSS 24 CORE", Line { color: "ff00ff00", width: Some("3.0") }),
        ("CABLE ADSS 36 CORE", Line { color: "ffff00ff", width: Some("3.0") }),
        ("CABLE ADSS 48 CORE", Line { color: "ffff00aa", width: Some("3.0") }),
        ("CABLE ADSS 72 CORE", Line { color: "ff000055", width: Some("3.0") }),
        ("CABLE ADSS 96 CORE", Line { color: "ff0000ff", width: Some("3.0") }),
        ("CABLE ADSS 144 CORE", Line { color: "ff00ffff", width: Some("3.0") }),
        ("CABLE ADSS 288 CORE", Line { color: "ff00aaff", width: Some("3.0") }),
        ("CABLE EXISTING / 3RD PARTY", Line { color: "ffffffff", width: Some("3.0") }),
        ("SUB DUCT 40/34", Line { color: "4d0000ff", width: Some("10.0") }),
        ("SUB DUCT 32/28", Line { color: "4dff00ff", width: Some("10.0") }),
        ("SUB DUCT 3RD PARTY", Line { color: "4dffffff", width: Some("10.0") }),
        ("DISTRIBUSI", Line { color: "ff00ff00", width: Some("3.0") }),
        // OLT
        ("OLT", Point { color: "ffffffff", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/ranger_station.png") }),
        // FAT
        ("FAT EXISTING", Point { color: "ffffffff", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/triangle.png") }),
        ("FAT 48 CORE", Point { color: "ffff00aa", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/triangle.png") }),
        ("FAT 32 CORE", Point { color: "ffff00ff", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/triangle.png") }),
        ("FAT 24 CORE", Point { color: "ff0000ff", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/triangle.png") }),
        ("FAT 16 CORE", Point { color: "ff00ffff", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/triangle.png") }),
        ("FAT 8 CORE", Point { color: "ff00ff00", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/triangle.png") }),
        // POLES
        ("POLE 6M - 2.5 INCH", Point { color: "ff00ffff", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/placemark_circle.png") }),
        ("POLE 7M - 2.5 INCH", Point { color: "ffff00aa", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/placemark_circle.png") }),
        ("POLE 7M - 3 INCH", Point { color: "ffffff00", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/placemark_circle.png") }),
        ("POLE 7M - 4 INCH", Point { color: "ff00ff00", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/placemark_circle.png") }),
        ("POLE 9M - 4 INCH", Point { color: "ff0000ff", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/placemark_circle.png") }),
        ("POLE 12M - 12 INCH", Point { color: "ff000055", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/placemark_circle.png") }),
        ("POLE ULIN 8M - 3 INCH", Point { color: "ffff0000", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/placemark_circle.png") }),
        ("POLE SHARING / 3RD PARTY / EXT", Point { color: "ffffffff", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/placemark_circle.png") }),
        // JOINT CLOSURE (JB)
        ("JOINT CLOSURE 12 CORE", Point { color: "ffffaa00", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/forbidden.png") }),
        ("JOINT CLOSURE 24 CORE", Point { color: "ff00ff00", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/forbidden.png") }),
        ("JOINT CLOSURE 36 CORE", Point { color: "ffff00ff", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/forbidden.png") }),
        ("JOINT CLOSURE 48 CORE", Point { color: "ffff00aa", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/forbidden.png") }),
        ("JOINT CLOSURE 72 CORE", Point { color: "ff000055", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/forbidden.png") }),
        ("JOINT CLOSURE 96 CORE", Point { color: "ff0000ff", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/forbidden.png") }),
        ("JOINT CLOSURE 144 CORE", Point { color: "ff00ffff", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/forbidden.png") }),
        ("JOINT CLOSURE 288 CORE", Point { color: "ff00aaff", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/forbidden.png") }),
        ("JOINT CLOSURE EXISTING", Point { color: "ffffffff", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/forbidden.png") }),
        // FDT
        ("FDT 288 CORE", Point { color: "ff00aaff", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/cross-hairs.png") }),
        ("FDT 144 CORE", Point { color: "ff00ffff", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/cross-hairs.png") }),
        ("FDT 96 CORE", Point { color: "ff0000ff", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/cross-hairs.png") }),
        ("FDT 72 CORE", Point { color: "ff000055", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/cross-hairs.png") }),
        ("FDT 48 CORE", Point { color: "ffff00aa", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/cross-hairs.png") }),
        ("FDT SHARING / 3RD PARTY / EXT", Point { color: "ffffffff", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/cross-hairs.png") }),
        // MISC POINTS
        ("SLACK CABLE", Point { color: "ff0000ff", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/target.png") }),
        ("SLACK CABLE EXISTING", Point { color: "ffffffff", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/target.png") }),
        ("HOMEPASS COVER", Point { color: "ff00ff00", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/homegardenbusiness.png") }),
        ("HOMEPASS NOT COVER", Point { color: "ff0000ff", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/homegardenbusiness.png") }),
        // MISC LINES
        ("SLING WIRE", Line { color: "ffffff00", width: Some("3.0") }),
        ("DROP WIRE", Line { color: "ff3d3d3d", width: Some("3.0") }),
        // UNDERGROUND
        ("HANDHOLE 120x120x130", Point { color: "ffffff00", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/square.png") }),
        ("HANDHOLE 100x100x130", Point { color: "ffff00ff", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/square.png") }),
        ("HANDHOLE 80x80x130", Point { color: "ff00aaff", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/square.png") }),
        ("HANDHOLE EXISTING", Point { color: "ffffffff", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/square.png") }),
        ("PEDESTAL HANDHOLE", Point { color: "ffffffff", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/paddle/grn-blank.png") }),
        ("HANDHOLE 40x40x60", Point { color: "ffff0000", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/square.png") }),
        ("HANDHOLE 20x20x20", Point { color: "ff00ff00", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/square.png") }),
        ("T WAY", Point { color: "ff00ffff", scale: Some("0.8"),
            href: Some("http://maps.google.com/mapfiles/kml/shapes/open-diamond.png") }),
        ("TALI PANCING", Line { color: "ff7faaaa", width: Some("3.0") }),
        ("GALVANIS", Line { color: "ff000055", width: Some("10.0") }),
        ("PVC 4INCH", Line { color: "ff00ffff", width: Some("10.0") }),
    ];
    P.iter().find(|(k, _)| *k == name).map(|(_, v)| *v)
}

/// `apply_style` (optimize_process_kmz.py:535) — hapus styleUrl/Style lama
/// dari placemark, lalu tulis ulangStyle preset (inline, di akhir children).
/// `orig_icon` dipakai hanya bila preset tak punya href.
pub fn apply_style(
    tree: &mut Tree,
    pm: NodeId,
    ns: &str,
    preset_name: &str,
    orig_icon: Option<&str>,
) {
    use crate::helpers as H;
    let p = match preset(preset_name) {
        Some(p) => p,
        None => return,
    };
    let q_style = H::q(ns, "Style");
    let q_url = H::q(ns, "styleUrl");
    // hapus styleUrl & Style direct-child lama
    let kids = tree.children(pm);
    for c in kids {
        let t = tree.tag(c);
        if t == q_style || t == q_url {
            tree.remove(c);
        }
    }
    let st = tree.create(q_style);
    tree.append_child(pm, st);
    match p {
        Preset::Point { color, scale, href } => {
            let q_is = H::q(ns, "IconStyle");
            let q_color = H::q(ns, "color");
            let is_ = tree.create(q_is);
            tree.append_child(st, is_);
            let c = tree.create(q_color);
            tree.append_child(is_, c);
            tree.set_text(c, Some(color.to_string()));
            if let Some(s) = scale {
                let q_scale = H::q(ns, "scale");
                let sc = tree.create(q_scale);
                tree.append_child(is_, sc);
                tree.set_text(sc, Some(s.to_string()));
            }
            let target = href.or(orig_icon);
            if let Some(h) = target {
                let q_icon = H::q(ns, "Icon");
                let q_href = H::q(ns, "href");
                let ic = tree.create(q_icon);
                tree.append_child(is_, ic);
                let hr = tree.create(q_href);
                tree.append_child(ic, hr);
                tree.set_text(hr, Some(h.to_string()));
            }
        }
        Preset::Line { color, width } => {
            let q_ls = H::q(ns, "LineStyle");
            let q_color = H::q(ns, "color");
            let ls = tree.create(q_ls);
            tree.append_child(st, ls);
            let c = tree.create(q_color);
            tree.append_child(ls, c);
            tree.set_text(c, Some(color.to_string()));
            if let Some(w) = width {
                let q_w = H::q(ns, "width");
                let we = tree.create(q_w);
                tree.append_child(ls, we);
                tree.set_text(we, Some(w.to_string()));
            }
        }
    }
}
