// Helper bersama untuk pass-pass optimizer FTTH KMZ.
//
// Port bagian utilitas `.apv/backup-pre-optpatch-20261015/optimize_process_kmz.py`
// (8592 baris) yang dipakai banyak pass: keyword matching, tag namespaced,
// nama folder/placemark, parsing coordinates, jarak geo, kode segmen, dan
// sanitisasi KML. Nomor baris pada doc comment merujuk file Python itu.
//
// Catatan port: `_parent_map` (:3617) dan `_drop` (:3621) Python tak perlu
// di-port terpisah — `Tree::parent_map()`/`Tree::ancestors()` dan
// `Tree::remove()` di kml::model sudah meliputnya (lihat `drop_subtree`).

#![allow(dead_code)] // disambungkan oleh modul pass optimizer berikutnya

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;

use crate::kml::model::{NodeId, Tree};

// ============================ keyword matching ============================

thread_local! {
    // Cache satu alternasi per kelompok keyword — padanan `_kw_re_cache`
    // (optimize_process_kmz.py:136). Di-key hash isi + verifikasi elemen,
    // bukan id() seperti Python, supaya slice sementara tak bisa memakai
    // entry milik kelompok lain.
    static KW_CACHE: RefCell<HashMap<u64, (Vec<String>, Regex)>> = RefCell::new(HashMap::new());
}

// FNV-1a atas isi keyword; hanya untuk seleksi cepat, isi tetap diverifikasi.
fn kw_hash(keywords: &[&str]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    h = h.wrapping_mul(0x100_0000_01b3) ^ (keywords.len() as u64);
    for kw in keywords {
        for &b in kw.as_bytes() {
            h = (h ^ (b as u64)).wrapping_mul(0x100_0000_01b3);
        }
        h = (h ^ 0x2f).wrapping_mul(0x100_0000_01b3);
    }
    h
}

// `_kw_re` (optimize_process_kmz.py:139): satu alternasi; keyword ber-spasi
// substring, kata tunggal dibingkai `\b`. Pattern tak bisa invalid karena
// keyword di-escape — panic di sini berarti bug kode, bukan data.
fn compile_kw_regex(keywords: &[&str]) -> Regex {
    let cap = keywords.iter().map(|k| k.len() + 4).sum::<usize>() + keywords.len();
    let mut pat = String::with_capacity(cap);
    for (i, kw) in keywords.iter().enumerate() {
        if i > 0 {
            pat.push('|');
        }
        let esc = regex::escape(kw);
        if kw.contains(' ') {
            pat.push_str(&esc);
        } else {
            pat.push_str("\\b");
            pat.push_str(&esc);
            pat.push_str("\\b");
        }
    }
    Regex::new(&pat).expect("alternasi keyword ter-escape tak bisa invalid")
}

fn with_kw_regex<R>(keywords: &[&str], f: impl FnOnce(&Regex) -> R) -> R {
    KW_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        let h = kw_hash(keywords);
        let hit = cache
            .get(&h)
            .is_some_and(|e| e.0.iter().eq(keywords.iter().copied()));
        if !hit {
            let kws: Vec<String> = keywords.iter().map(|s| s.to_string()).collect();
            cache.insert(h, (kws, compile_kw_regex(keywords)));
        }
        let re = &cache.get(&h).expect("baris di atas memasukkannya").1;
        f(re)
    })
}

/// `kw_hit` (optimize_process_kmz.py:149): true jika salah satu `keywords`
/// cocok di `text` (di-lowercase dulu, kosong = false).
pub fn kw_hit(text: &str, keywords: &[&str]) -> bool {
    if text.is_empty() {
        return false;
    }
    let lower = text.to_lowercase();
    with_kw_regex(keywords, |re| re.find(&lower).is_some())
}

// ============================ tag namespaced =============================

thread_local! {
    // Memo `{ns}name` per (ns, name) — padanan `_q_cache`
    // (optimize_process_kmz.py:158). Dua tingkat supaya lookup tak alokasi.
    static Q_CACHE: RefCell<HashMap<String, HashMap<String, String>>> = RefCell::new(HashMap::new());
}

/// `_q` (optimize_process_kmz.py:161): string tag ET `"{ns}name"`, dimemoisasi
/// per thread karena hot loop memanggilnya jutaan kali per file.
pub fn q(ns: &str, name: &str) -> String {
    Q_CACHE.with(|cache| {
        {
            let cache = cache.borrow();
            if let Some(inner) = cache.get(ns) {
                if let Some(s) = inner.get(name) {
                    return s.clone();
                }
            }
        }
        let s = format!("{{{ns}}}{name}");
        cache
            .borrow_mut()
            .entry(ns.to_string())
            .or_default()
            .insert(name.to_string(), s.clone());
        s
    })
}

// ============================ teks & whitespace ==========================

/// `_us` (optimize_process_kmz.py:13): strip Unicode whitespace dua sisi
/// (BOM, zero-width, LTR/RTL mark, spasi biasa) yang sering menempel pada
/// nama placemark source.
pub fn us(s: &str) -> &str {
    s.trim_matches(|c: char| {
        matches!(
            c,
            '\u{feff}' | '\u{200b}'..='\u{200d}' | '\u{200e}' | '\u{200f}'
                | '\u{2028}' | '\u{2029}' | ' ' | '\t' | '\n' | '\r'
        )
    })
}

// ============================ folder & placemark =========================

/// `_folder_name` (optimize_process_kmz.py:6353): teks anak `<name>` folder
/// yang sudah di-trim; `""` jika tak ada.
pub fn folder_name<'t>(tree: &'t Tree, folder: NodeId, ns: &str) -> &'t str {
    let name_tag = q(ns, "name");
    match tree.child(folder, &name_tag) {
        Some(n) => tree.text(n).map(str::trim).unwrap_or(""),
        None => "",
    }
}

/// `_get_or_create_subfolder` (optimize_process_kmz.py:6358): sub-Folder
/// pertama bernama `title` di `parent` (pencarian case-insensitive ASCII);
/// dibuat bila belum ada.
pub fn get_or_create_subfolder(tree: &mut Tree, parent: NodeId, ns: &str, title: &str) -> NodeId {
    let folder_tag = q(ns, "Folder");
    let existing = tree.children(parent).into_iter().find(|&c| {
        tree.tag(c) == folder_tag.as_str() && folder_name(tree, c, ns).eq_ignore_ascii_case(title)
    });
    if let Some(id) = existing {
        return id;
    }
    let sub = tree.create(folder_tag);
    tree.append_child(parent, sub);
    let nm = tree.create(q(ns, "name"));
    tree.append_child(sub, nm);
    tree.set_text(nm, Some(title.to_string()));
    sub
}

/// Pola `pn.text` (optimize_process_kmz.py:3595) / `name_of` (:8021): teks
/// anak `<name>` placemark mentah, tanpa strip.
pub fn placemark_name<'t>(tree: &'t Tree, pm: NodeId, ns: &str) -> Option<&'t str> {
    let name_tag = q(ns, "name");
    tree.child(pm, &name_tag).and_then(|n| tree.text(n))
}

/// `_us(pn.text)` (optimize_process_kmz.py:3596): nama placemark dibersihkan
/// dari Unicode whitespace; `""` jika tak ada `<name>`.
pub fn placemark_name_clean<'t>(tree: &'t Tree, pm: NodeId, ns: &str) -> &'t str {
    placemark_name(tree, pm, ns).map(us).unwrap_or("")
}

static TAG_STRIP_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<[^>]+>").expect("pola statis"));

/// `get_placemark_description` (optimize_process_kmz.py:874): teks
/// `<description>` lowercased, tag HTML diganti spasi, spasi dirapatkan.
pub fn placemark_description(tree: &Tree, pm: NodeId, ns: &str) -> String {
    let tag = q(ns, "description");
    let Some(d) = tree.child(pm, &tag) else {
        return String::new();
    };
    let Some(t) = tree.text(d) else {
        return String::new();
    };
    let plain = TAG_STRIP_RE.replace_all(t, " ");
    let low = plain.to_lowercase();
    let mut out = String::with_capacity(low.len());
    for (i, w) in low.split_whitespace().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(w);
    }
    out
}

/// `get_original_folder_path` (optimize_process_kmz.py:909): nilai
/// ExtendedData/Data[name="OriginalFolderPath"]/value placemark.
pub fn get_original_folder_path(tree: &Tree, pm: NodeId, ns: &str) -> Option<String> {
    let ed = tree.child(pm, &q(ns, "ExtendedData"))?;
    let data_tag = q(ns, "Data");
    let value_tag = q(ns, "value");
    for d in tree.children(ed) {
        if tree.tag(d) != data_tag {
            continue;
        }
        if tree.get(d, "name") != Some("OriginalFolderPath") {
            continue;
        }
        let v = tree.child(d, &value_tag)?;
        return tree.text(v).map(|t| t.to_string());
    }
    None
}

/// `_under_review` (optimize_process_kmz.py:6430): true jika salah satu
/// leluhur Folder elemen bernama mengandung "REVIEW" (case-insensitive).
pub fn under_review(tree: &Tree, el: NodeId, ns: &str) -> bool {
    let folder_tag = q(ns, "Folder");
    for anc in tree.ancestors(el) {
        if tree.tag(anc) == folder_tag.as_str()
            && folder_name(tree, anc, ns).to_uppercase().contains("REVIEW")
        {
            return true;
        }
    }
    false
}

/// Kelompok keyword marker existing — padanan `EXISTING_CONTEXT_KWS`
/// (optimize_process_kmz.py:902).
const EXISTING_CONTEXT_KWS: &[&str] = &[
    "ext",
    "existing",
    "exsiting",
    "eksisting",
    "exs",
    "eks",
    "sharing",
    "3rd",
];

/// `has_existing_context` (optimize_process_kmz.py:921): placemark punya
/// marker existing pada name, description, OriginalFolderPath, atau nama
/// folder leluhurnya.
pub fn has_existing_context(tree: &Tree, pm: NodeId, ns: &str) -> bool {
    if let Some(n) = placemark_name(tree, pm, ns) {
        if kw_hit(n, EXISTING_CONTEXT_KWS) {
            return true;
        }
    }
    let desc = placemark_description(tree, pm, ns);
    if kw_hit(&desc, EXISTING_CONTEXT_KWS) {
        return true;
    }
    if let Some(p) = get_original_folder_path(tree, pm, ns) {
        if kw_hit(&p, EXISTING_CONTEXT_KWS) {
            return true;
        }
    }
    let folder_tag = q(ns, "Folder");
    for anc in tree.ancestors(pm) {
        if tree.tag(anc) == folder_tag.as_str()
            && kw_hit(folder_name(tree, anc, ns), EXISTING_CONTEXT_KWS)
        {
            return true;
        }
    }
    false
}

/// `_drop` (optimize_process_kmz.py:3621): port langsung ke `Tree::remove`
/// (detach dari parent + hapus seluruh subtree); dibungkus supaya call site
/// pass bisa mirip Python.
pub fn drop_subtree(tree: &mut Tree, id: NodeId) {
    tree.remove(id);
}

// ============================ koordinat & geo ============================

/// `parse_coords` (optimize_process_kmz.py:862): token "lon,lat[,alt]"
/// dipisah whitespace → (lon, lat); token dengan <2 angka atau float cacat
/// dilewati (kelakukan sama dengan `_coords_of` :7910).
pub fn parse_coords(coord_text: &str) -> Vec<(f64, f64)> {
    let mut out = Vec::with_capacity(coord_text.split_whitespace().count());
    for tok in coord_text.split_whitespace() {
        let mut it = tok.split(',');
        let (a, b) = match (it.next(), it.next()) {
            (Some(a), Some(b)) => (a, b),
            _ => continue,
        };
        if let (Ok(x), Ok(y)) = (a.parse::<f64>(), b.parse::<f64>()) {
            out.push((x, y));
        }
    }
    out
}

/// `_coords_of` (optimize_process_kmz.py:7910): gabungan token semua
/// `.//coordinates` di dalam `el`.
pub fn coords_of(tree: &Tree, el: NodeId, ns: &str) -> Vec<(f64, f64)> {
    let tag = q(ns, "coordinates");
    let nodes = tree.findall_from(el, &tag);
    let total: usize = nodes
        .iter()
        .map(|n| tree.text(*n).map(str::len).unwrap_or(0))
        .sum();
    let mut out = Vec::with_capacity(total / 8);
    for n in nodes {
        if let Some(t) = tree.text(n) {
            out.extend(parse_coords(t));
        }
    }
    out
}

/// `_center_of` (optimize_process_kmz.py:7924): rata-rata semua koordinat di
/// `el`; None jika tak punya koordinat.
pub fn center_of(tree: &Tree, el: NodeId, ns: &str) -> Option<(f64, f64)> {
    let pts = coords_of(tree, el, ns);
    if pts.is_empty() {
        return None;
    }
    let (sx, sy) = pts
        .iter()
        .fold((0.0, 0.0), |(ax, ay), &(x, y)| (ax + x, ay + y));
    let n = pts.len() as f64;
    Some((sx / n, sy / n))
}

/// `point_of` (optimize_process_kmz.py:1957): koordinat Point pertama
/// placemark (descendant), token pertama; None jika tak ada.
pub fn point_of(tree: &Tree, pm: NodeId, ns: &str) -> Option<(f64, f64)> {
    let pt = tree.find_first_from(pm, &q(ns, "Point"))?;
    let c = tree.child(pt, &q(ns, "coordinates"))?;
    let t = tree.text(c)?;
    parse_coords(t).into_iter().next()
}

const EARTH_R_M: f64 = 6_371_000.0;

/// `dist` (optimize_process_kmz.py:1967) dan `_line_length_m` (:7329): jarak
/// haversine dua titik (lon, lat) dalam meter.
pub fn haversine_m(a: (f64, f64), b: (f64, f64)) -> f64 {
    let rlat1 = a.1.to_radians();
    let rlat2 = b.1.to_radians();
    let dlat = (b.1 - a.1).to_radians();
    let dlon = (b.0 - a.0).to_radians();
    let h = (dlat / 2.0).sin().powi(2)
        + rlat1.cos() * rlat2.cos() * (dlon / 2.0).sin().powi(2);
    2.0 * EARTH_R_M * h.sqrt().asin()
}

/// `_line_length_m` (optimize_process_kmz.py:7329): panjang polyline
/// (haversine, meter).
pub fn line_length_m(pts: &[(f64, f64)]) -> f64 {
    let mut total = 0.0;
    for w in pts.windows(2) {
        total += haversine_m(w[0], w[1]);
    }
    total
}

/// `dist_point_to_segment` (optimize_process_kmz.py:847): jarak titik-ke-ruas
/// Euclidean di ruang derajat lon/lat (bukan meter) untuk JB/pole snapping.
pub fn dist_point_to_segment(px: f64, py: f64, x1: f64, y1: f64, x2: f64, y2: f64) -> f64 {
    let dx = x2 - x1;
    let dy = y2 - y1;
    let l2 = dx * dx + dy * dy;
    if l2 == 0.0 {
        return (px - x1).hypot(py - y1);
    }
    let t = ((px - x1) * dx + (py - y1) * dy) / l2;
    if t <= 0.0 {
        return (px - x1).hypot(py - y1);
    }
    if t >= 1.0 {
        return (px - x2).hypot(py - y2);
    }
    (px - x1 - t * dx).hypot(py - y1 - t * dy)
}

// ============================ kode segmen ================================

static SEGMENT_CODE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[A-Z]{3}-[A-Z0-9]{3}-[DF]\d{2}").expect("pola statis")
});

fn segment_full_match(text: &str) -> bool {
    match SEGMENT_CODE_RE.find(text) {
        Some(m) => m.len() == text.len(),
        None => false,
    }
}

/// `extract_segment_codes` (optimize_process_kmz.py:905, regex :901): semua
/// kode segmen unik (doc-order) dari teks, mis. "TST-AAF-D13". Python set —
/// di sini Vec dedup; cek keanggotaan lewat `placemark_matches_segment`.
pub fn extract_segment_codes(text: &str) -> Vec<String> {
    let upper = text.to_uppercase();
    let mut out = Vec::new();
    let mut seen = HashSet::with_capacity(8);
    for m in SEGMENT_CODE_RE.find_iter(&upper) {
        if seen.insert(m.as_str()) {
            out.push(m.as_str().to_string());
        }
    }
    out
}

fn push_unique(out: &mut Vec<String>, s: &str) {
    if !out.iter().any(|e| e == s) {
        out.push(s.to_string());
    }
}

/// `placemark_matches_segment` (optimize_process_kmz.py:954): true jika nama
/// placemark memuat kode segmen yang juga ada di `universe`.
pub fn placemark_matches_segment(placemark_name: &str, universe: &[String]) -> bool {
    extract_segment_codes(placemark_name)
        .iter()
        .any(|c| universe.iter().any(|u| u == c))
}

/// `build_segment_universe` (optimize_process_kmz.py:968): kumpulan kode
/// segmen dari `base_segment_names`, `<name>` Document, dan nama semua Folder
/// (Python set — di sini Vec dedup urutan masukan).
pub fn build_segment_universe(tree: &Tree, ns: &str, base_segment_names: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for s in base_segment_names {
        for c in extract_segment_codes(s) {
            push_unique(&mut out, &c);
        }
        let t = s.trim().to_uppercase();
        if segment_full_match(&t) {
            push_unique(&mut out, &t);
        }
    }
    if let Some(doc) = tree.find_first_from(tree.root, &q(ns, "Document")) {
        if let Some(dn) = tree.child(doc, &q(ns, "name")) {
            if let Some(t) = tree.text(dn) {
                for c in extract_segment_codes(t) {
                    push_unique(&mut out, &c);
                }
            }
        }
    }
    let folder_tag = q(ns, "Folder");
    for f in tree.findall(&folder_tag) {
        if let Some(n) = tree.child(f, &q(ns, "name")) {
            if let Some(t) = tree.text(n) {
                for c in extract_segment_codes(t) {
                    push_unique(&mut out, &c);
                }
            }
        }
    }
    out
}

// ============================ sanitisasi KML =============================

static XMLNS_DECL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"xmlns:(\w+)=""#).expect("pola statis"));

static PREFIX_USE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<(\w+):").expect("pola statis"));

fn is_ascii_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn scan_ascii_undeclared_prefixes(raw: &str) -> Option<Vec<&str>> {
    let bytes = raw.as_bytes();
    let mut decls: HashSet<&str> = HashSet::new();
    for (pos, _) in raw.match_indices("xmlns:") {
        let mut i = pos + 6;
        let start = i;
        while i < bytes.len() && is_ascii_word(bytes[i]) {
            i += 1;
        }
        if i < bytes.len() && bytes[i] >= 0x80 {
            return None;
        }
        if i > start && i + 1 < bytes.len() && bytes[i] == b'=' && bytes[i + 1] == b'"' {
            decls.insert(&raw[start..i]);
        }
    }
    let mut used: HashSet<&str> = HashSet::new();
    for (pos, _) in raw.match_indices('<') {
        let mut i = pos + 1;
        if i >= bytes.len() {
            continue;
        }
        let first = bytes[i];
        if first == b'/' || first == b'!' || first == b'?' {
            continue;
        }
        if first >= 0x80 {
            return None;
        }
        let start = i;
        while i < bytes.len() && is_ascii_word(bytes[i]) {
            i += 1;
        }
        if i < bytes.len() && bytes[i] >= 0x80 {
            return None;
        }
        if i > start && i < bytes.len() && bytes[i] == b':' {
            used.insert(&raw[start..i]);
        }
    }
    Some(
        used.into_iter()
            .filter(|p| *p != "kml" && !decls.contains(p))
            .collect(),
    )
}

/// `_sanitize_kml` (optimize_process_kmz.py:7302): buang elemen ber-prefix
/// namespace yang tak dideklarasikan (mis. `<ns2:link>` Google Earth Pro).
/// Bila tak ada prefix terlarang, input dipakai apa adanya (Cow::Borrowed).
pub fn sanitize_kml(raw: &str) -> Cow<'_, str> {
    let undeclared: Vec<&str> = match scan_ascii_undeclared_prefixes(raw) {
        Some(v) => v,
        None => {
            let mut decls = HashSet::new();
            for c in XMLNS_DECL_RE.captures_iter(raw) {
                if let Some(m) = c.get(1) {
                    decls.insert(m.as_str());
                }
            }
            let mut used = HashSet::new();
            for c in PREFIX_USE_RE.captures_iter(raw) {
                if let Some(m) = c.get(1) {
                    used.insert(m.as_str());
                }
            }
            used.iter()
                .copied()
                .filter(|p| *p != "kml" && !decls.contains(p))
                .collect()
        }
    };
    if undeclared.is_empty() {
        return Cow::Borrowed(raw);
    }
    let mut text = String::with_capacity(raw.len());
    text.push_str(raw);
    for prefix in undeclared {
        let esc = regex::escape(prefix);
        let self_closing = Regex::new(&format!("<{esc}:[^>]*/>")).expect("pola prefix valid");
        text = self_closing.replace_all(&text, "").into_owned();
        let paired =
            Regex::new(&format!("(?s)<{esc}:[^>]*>.*?</{esc}:[^>]*>")).expect("pola prefix valid");
        text = paired.replace_all(&text, "").into_owned();
    }
    Cow::Owned(text)
}

// =============================== tes =====================================
// Ekspektasi di bawah BUKAN dibuat-buat: berasal dari menjalankan langsung
// optimize_process_kmz.py ( Python 3, .apv/backup-pre-optpatch-20261015 )
// atas input yang sama — lihat catatan port di kepala file.

/// _naming_values (optimize_process_kmz.py:7547) — ambil nilai ExtendedData
/// ber-name key, urut doc-order, strip, tanpa duplikat.
pub fn naming_values(tree: &Tree, pm: NodeId, ns: &str, key: &str) -> Vec<String> {
    let ext = match tree.child(pm, &q(ns, "ExtendedData")) {
        Some(e) => e,
        None => return Vec::new(),
    };
    let data_tag = q(ns, "Data");
    let value_tag = q(ns, "value");
    let mut out: Vec<String> = Vec::new();
    for id in std::iter::once(ext).chain(tree.descendants(ext)) {
        if tree.get(id, "name") != Some(key) {
            continue;
        }
        let value = if tree.tag(id) == data_tag {
            tree.child(id, &value_tag).and_then(|v| tree.text(v))
        } else {
            tree.text(id)
        };
        if let Some(v) = value {
            let v = v.trim();
            if !v.is_empty() && !out.iter().any(|x| x == v) {
                out.push(v.to_string());
            }
        }
    }
    out
}

/// _has_preserved_geometry_name (optimize_process_kmz.py:7561)
pub fn has_preserved_geometry_name(tree: &Tree, pm: NodeId, ns: &str) -> bool {
    let assigned = naming_values(tree, pm, ns, "NamingAssignedName");
    if assigned.len() != 1 {
        return false;
    }
    tree.child(pm, &q(ns, "name"))
        .and_then(|ne| tree.text(ne))
        .map_or(false, |t| t == assigned[0])
}

// ============================ segmen & LINE group =========================

/// `_SEG_LINE_ORDER` (optimize_process_kmz.py:6893): huruf LINE per nomor
/// segmen (S01 -> A, S02 -> B, ...).
pub const SEG_LINE_ORDER: [&str; 10] = ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J"];

/// `EXISTING_KW` (optimize_process_kmz.py:126) — keyword existing/ext/sharing.
pub const EXISTING_KW: &[&str] = &[
    "ext", "existing", "exsiting", "eksisting", "exp", "xp", "ln", "sharing", "3rd", "exs", "eks",
    "pe", "pln", "pju", "indihome", "ex", "telkom", "tlkm",
];

/// `round()` Python: round-half-to-EVEN (banker's rounding), bukan
/// round-half-away-from-zero milik f64::round(). Dipakai untuk panjang kabel
/// supaya nama `AE-<len>M` identik byte-dengan-byte.
pub fn py_round(x: f64) -> i64 {
    let f = x.floor();
    let diff = x - f;
    if diff > 0.5 {
        f as i64 + 1
    } else if diff < 0.5 {
        f as i64
    } else {
        // tepat 0.5 -> ke genap terdekat
        let i = f as i64;
        if i % 2 == 0 {
            i
        } else {
            i + 1
        }
    }
}

/// `_derive_project_code` (optimize_process_kmz.py:7001): kode proyek
/// `<AAA-XXX-Dnn|Fnn>` dari segment_names, lalu dari placemark pertama
/// yang cocok. `None` = kosong (caller PY: `if not fdt: return 0`).
pub fn derive_project_code(tree: &Tree, ns: &str, segment_names: &[String]) -> Option<String> {
    static RE_FULL: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[A-Z]{3}-[A-Z0-9]{3}-[DF]\d{2}$").expect("pola statis"));
    static RE_HEAD: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^([A-Z]{3}-[A-Z0-9]{3}-[DF]\d{2})").expect("pola statis"));
    for s in segment_names {
        let t = s.trim().to_uppercase();
        if RE_FULL.is_match(&t) {
            return Some(t);
        }
    }
    let pm_tag = q(ns, "Placemark");
    let nm_tag = q(ns, "name");
    for pm in tree.findall(&pm_tag) {
        if let Some(ne) = tree.child(pm, &nm_tag) {
            if let Some(t) = tree.text(ne) {
                let t = us(t).to_uppercase();
                if let Some(c) = RE_HEAD.captures(&t) {
                    return Some(c.get(1).map(|m| m.as_str()).unwrap_or_default().to_string());
                }
            }
        }
    }
    None
}

/// `_dominant_seg_code` (optimize_process_kmz.py:6896): token `S##` paling
/// sering pada nama placemark dalam sebuah LINE group. `None` bila tak ada
/// kode. Tie-break: yang muncul pertama (sama dengan max() Python atas
/// dict insertion-ordered).
pub fn dominant_seg_code(tree: &Tree, lf: NodeId, ns: &str) -> Option<String> {
    static RE_SEG: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)(?:^|-)S(\d{2})(?:-|$)").expect("pola statis"));
    let pm_tag = q(ns, "Placemark");
    let nm_tag = q(ns, "name");
    let mut counts: Vec<(String, usize)> = Vec::new();
    for pm in tree.findall_from(lf, &pm_tag) {
        if let Some(ne) = tree.child(pm, &nm_tag) {
            if let Some(t) = tree.text(ne) {
                for c in RE_SEG.captures_iter(t) {
                    // Python memakai teks mentah hasil capture (regex
                    // IGNORECASE, tanpa .upper()) sebagai key Counter.
                    let s = c.get(1).map(|m| m.as_str().to_string()).unwrap_or_default();
                    if s.is_empty() {
                        continue;
                    }
                    if let Some(slot) = counts.iter_mut().find(|(k, _)| *k == s) {
                        slot.1 += 1;
                    } else {
                        counts.push((s, 1));
                    }
                }
            }
        }
    }
    counts
        .into_iter()
        .max_by(|a, b| a.1.cmp(&b.1))
        .map(|(k, _)| k)
}

/// Hasil `_line_seg_map` (optimize_process_kmz.py:6910).
pub struct LineSegMap {
    /// seg ("01") -> LINE folder; pemilik pertama menang (setdefault).
    pub seg_to_line: Vec<(String, NodeId)>,
    /// (LINE folder, seg) untuk LINE yang punya kode nama.
    pub coded_lines: Vec<(NodeId, String)>,
}

impl LineSegMap {
    pub fn line_of(&self, seg: &str) -> Option<NodeId> {
        self.seg_to_line
            .iter()
            .find(|(s, _)| s == seg)
            .map(|(_, l)| *l)
    }
    pub fn seg_of(&self, line: NodeId) -> Option<&str> {
        self.seg_to_line
            .iter()
            .find(|(_, l)| *l == line)
            .map(|(s, _)| s.as_str())
    }
}

/// `_line_seg_map` (optimize_process_kmz.py:6910) — peta segmen->LINE group
/// dari kode nama FAT di dalam tiap LINE; fallback posisional A/B/C hanya
/// bila SEMUA LINE tak berkode.
pub fn line_seg_map(tree: &Tree, cluster: NodeId, ns: &str) -> LineSegMap {
    let fo_tag = q(ns, "Folder");
    let mut seg_to_line: Vec<(String, NodeId)> = Vec::new();
    let mut coded_lines: Vec<(NodeId, String)> = Vec::new();
    let mut soft_count = 0usize;
    let mut line_children: Vec<NodeId> = Vec::new();
    for c in tree.children(cluster) {
        if tree.tag(c) != fo_tag {
            continue;
        }
        if !folder_name(tree, c, ns)
            .trim()
            .to_uppercase()
            .starts_with("LINE ")
        {
            continue;
        }
        line_children.push(c);
    }
    for lf in line_children.clone() {
        match dominant_seg_code(tree, lf, ns) {
            None => soft_count += 1,
            Some(sc) => {
                coded_lines.push((lf, sc.clone()));
                if !seg_to_line.iter().any(|(s, _)| *s == sc) {
                    seg_to_line.push((sc, lf));
                }
            }
        }
    }
    if !seg_to_line.is_empty() {
        return LineSegMap {
            seg_to_line,
            coded_lines,
        };
    }
    // tak ada kode nama sama sekali:-posisi A/B/C bila semua LINE tak berkode
    if soft_count == line_children.len() {
        let mut named: Vec<(String, NodeId)> = line_children
            .into_iter()
            .map(|lf| (folder_name(tree, lf, ns).trim().to_uppercase(), lf))
            .collect();
        named.sort_by(|a, b| a.0.cmp(&b.0));
        for (i, (_, lf)) in named.into_iter().enumerate() {
            let seg = format!("{:02}", i + 1);
            if !seg_to_line.iter().any(|(s, _)| *s == seg) {
                seg_to_line.push((seg, lf));
            }
        }
    }
    LineSegMap {
        seg_to_line,
        coded_lines,
    }
}

// ============================ shared pass helpers ========================

pub const EXISTING_POLE_FOLDER_KW: &[&str] =
    &["exsisting", "eksisting", "exisisting", "exs", "eks", "existing"];

pub const FEEDER_CORE_COLORS: &[&str] =
    &["ff00aaff", "ff00ffff", "ff0000ff", "ff000055", "ffff00aa"];

static FEEDER_CORE_NAME_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(288|144|96|72|48)\b(?:\s*(?:core|f|fibre|fiber))?")
        .expect("pola statis")
});

static FAT_VCODE_RENAME_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(-v\d+)-+(\d+)$").expect("pola statis")
});

static CABLE_CORE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:-|\b)0?(288|144|96|72|48|36|24|12)(?:c|f|core)?\b")
        .expect("pola statis")
});

static ROUTE_JB_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bjb\d*\b").expect("pola statis"));

pub fn get_provenance_icon(tree: &Tree, pm: NodeId, ns: &str) -> String {
    let Some(ed) = tree.child(pm, &q(ns, "ExtendedData")) else {
        return String::new();
    };
    let data_tag = q(ns, "Data");
    let value_tag = q(ns, "value");
    for d in tree.children(ed) {
        if tree.tag(d) == data_tag.as_str() && tree.get(d, "name") == Some("OriginalIconHref") {
            if let Some(v) = tree.child(d, &value_tag) {
                if let Some(t) = tree.text(v) {
                    return t.trim().to_string();
                }
            }
        }
    }
    String::new()
}

pub fn provenance_folder(tree: &Tree, pm: NodeId, ns: &str) -> String {
    let data_tag = q(ns, "Data");
    let value_tag = q(ns, "value");
    for d in tree.findall_from(pm, &data_tag) {
        if tree.get(d, "name") == Some("OriginalFolderPath") {
            if let Some(v) = tree.child(d, &value_tag) {
                if let Some(t) = tree.text(v) {
                    return t.trim().to_string();
                }
            }
        }
    }
    String::new()
}

pub fn is_olt_node(
    tree: &Tree,
    pm: NodeId,
    ns: &str,
    style_idx: &crate::passes::classify::StyleIdIndex,
) -> bool {
    if tree.find_first_from(pm, &q(ns, "Point")).is_none() {
        return false;
    }
    let (_, oi) = crate::passes::classify::resolve_original_style(tree, ns, pm, style_idx);
    let has_marker = oi
        .as_deref()
        .is_some_and(|s| s.ends_with("homegardenbusiness.png"))
        || get_provenance_icon(tree, pm, ns).ends_with("homegardenbusiness.png");
    if !has_marker {
        return false;
    }
    let folder_tag = q(ns, "Folder");
    let name_tag = q(ns, "name");
    let mut folders: Vec<String> = Vec::new();
    for anc in tree.ancestors(pm) {
        if tree.tag(anc) == folder_tag.as_str() {
            if let Some(fnn) = tree.child(anc, &name_tag) {
                if let Some(t) = tree.text(fnn) {
                    if !t.is_empty() {
                        folders.push(t.to_string());
                    }
                }
            }
        }
    }
    folders.reverse();
    let desc = placemark_description(tree, pm, ns);
    !crate::passes::classify::is_housecount_context(&folders, &desc)
}

pub fn fix_fat_vcode_name(name: &str) -> String {
    FAT_VCODE_RENAME_RE.replace(name, "${1}").into_owned()
}

pub fn cable_core_of(name: &str) -> u32 {
    CABLE_CORE_RE
        .captures(&name.to_lowercase())
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse::<u32>().ok())
        .unwrap_or(0)
}

pub fn level_of_folder(tree: &Tree, folder: NodeId, ns: &str) -> Option<&'static str> {
    let fo_tag = q(ns, "Folder");
    for anc in tree.ancestors(folder) {
        if tree.tag(anc) == fo_tag.as_str() {
            match folder_name(tree, anc, ns).trim().to_uppercase().as_str() {
                "CLUSTER" => return Some("CLUSTER"),
                "SUBFEEDER" => return Some("SUBFEEDER"),
                "FEEDER" => return Some("FEEDER"),
                _ => {}
            }
        }
    }
    None
}

pub fn file_has_feeder(tree: &Tree, ns: &str) -> bool {
    let fo_tag = q(ns, "Folder");
    for f in tree.iter_tag(&fo_tag) {
        if folder_name(tree, f, ns).to_uppercase() == "FEEDER" {
            return true;
        }
    }
    let pm_tag = q(ns, "Placemark");
    let ls_tag = q(ns, "LineString");
    let st_tag = q(ns, "Style");
    let col_tag = q(ns, "color");
    let lst_tag = q(ns, "LineStyle");
    let nm_tag = q(ns, "name");
    for pm in tree.findall(&pm_tag) {
        if tree.find_first_from(pm, &ls_tag).is_none() {
            continue;
        }
        if let Some(style) = tree.child(pm, &st_tag) {
            if let Some(lstyle) = tree.find_first_from(style, &lst_tag) {
                if let Some(c) = tree.child(lstyle, &col_tag) {
                    if let Some(t) = tree.text(c) {
                        let low = t.trim().to_lowercase();
                        if FEEDER_CORE_COLORS.contains(&low.as_str()) {
                            return true;
                        }
                    }
                }
            }
        }
        if let Some(pn) = tree.child(pm, &nm_tag) {
            if let Some(t) = tree.text(pn) {
                if FEEDER_CORE_NAME_RE.is_match(t) {
                    return true;
                }
            }
        }
    }
    false
}

pub fn wrapper_folder(tree: &Tree, ns: &str, doc: NodeId) -> NodeId {
    let fo_tag = q(ns, "Folder");
    for f in tree.findall(&fo_tag) {
        if folder_name(tree, f, ns).to_uppercase() == "CLUSTER" {
            if let Some(p) = tree.parent_of(f) {
                if tree.tag(p) == fo_tag.as_str() {
                    return p;
                }
            }
        }
    }
    doc
}

pub fn find_feeder_folder(tree: &mut Tree, ns: &str, doc: NodeId) -> Option<NodeId> {
    let fo_tag = q(ns, "Folder");
    for f in tree.findall(&fo_tag) {
        if folder_name(tree, f, ns).to_uppercase() == "FEEDER" {
            return Some(f);
        }
    }
    if !file_has_feeder(tree, ns) {
        return None;
    }
    let wrapper = wrapper_folder(tree, ns, doc);
    let feeder = tree.create(fo_tag);
    tree.append_child(wrapper, feeder);
    let nm = tree.create(q(ns, "name"));
    tree.append_child(feeder, nm);
    tree.set_text(nm, Some("FEEDER".to_string()));
    Some(feeder)
}

pub fn route_target(name_lower: &str) -> Option<&'static str> {
    use crate::passes::classify::{
        BIZNET_KW, FMI_KW, INDIHOME_KW, LINKNET_KW, NEW_POLE_KW, PLN_KW, POLE_NAME_KW, TELKOM_KW,
    };
    let trimmed = name_lower.trim();
    if trimmed == "olt" || trimmed == "pop" {
        return Some("OLT");
    }
    if name_lower.contains("joint")
        || name_lower.contains("closure")
        || ROUTE_JB_RE.is_match(name_lower)
    {
        return Some("JOINT CLOSURE");
    }
    if name_lower.contains("slack") || name_lower.contains("coilan") {
        return Some("SLACK HANGER");
    }
    if name_lower.contains("cable") && !name_lower.contains("distribution") {
        return Some("CABLE");
    }
    let map: &[(&[&str], &'static str)] = &[
        (NEW_POLE_KW, "NEW POLE 7-4"),
        (PLN_KW, "EXISTING POLE PLN 9-4"),
        (TELKOM_KW, "EXISTING POLE PARTNER"),
        (INDIHOME_KW, "EXISTING POLE PARTNER"),
        (LINKNET_KW, "EXISTING POLE PARTNER"),
        (BIZNET_KW, "EXISTING POLE PARTNER"),
        (FMI_KW, "EXISTING POLE PARTNER"),
    ];
    for (kws, tgt) in map {
        if kw_hit(name_lower, kws) {
            return Some(*tgt);
        }
    }
    if name_lower.contains("hide") {
        return Some("NEW POLE 7-4");
    }
    if kw_hit(name_lower, EXISTING_POLE_FOLDER_KW) {
        return Some("EXISTING POLE MTI 7-4");
    }
    if kw_hit(name_lower, POLE_NAME_KW) {
        return Some("EXISTING POLE MTI 7-4");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const NS: &str = "http://www.opengis.net/kml/2.2";
    fn tag(n: &str) -> String {
        format!("{{{NS}}}{n}")
    }

    // Kelompok keyword salinan persis dari optimize_process_kmz.py:104-127.
    const NEW_POLE_KW: &[&str] = &["new pole", "np"];
    const PLN_KW: &[&str] = &["pln", "pju"];
    const EXISTING_KW: &[&str] = &[
        "ext", "existing", "exsiting", "eksisting", "exp", "xp", "ln", "sharing", "3rd", "exs",
        "eks", "pe", "pln", "pju", "indihome", "ex", "telkom", "tlkm",
    ];
    const PE_KW: &[&str] = &["pe"];

    const PROBES: &[&str] = &[
        "NEW POLE MTI 7-4",
        "newpole",
        "NP 7'3m JB 1 S03",
        "pln pju 9-4",
        "PLN_EXISTING",
        "EXT POLE TELKOM TLKM",
        "",
        "indihome   sharing",
        "3rd party pole",
        "np",
    ];

    fn hits(kws: &[&str]) -> Vec<bool> {
        PROBES.iter().map(|&t| kw_hit(t, kws)).collect()
    }

    #[test]
    fn kw_hit_matches_python() {
        // Output optimize_process_kmz.kw_hit atas PROBES, per kelompok.
        assert_eq!(
            hits(NEW_POLE_KW),
            vec![true, false, true, false, false, false, false, false, false, true]
        );
        assert_eq!(
            hits(PLN_KW),
            vec![false, false, false, true, false, false, false, false, false, false]
        );
        assert_eq!(
            hits(EXISTING_KW),
            vec![false, false, false, true, false, true, false, true, true, false]
        );
        assert_eq!(
            hits(PE_KW),
            vec![false, false, false, false, false, false, false, false, false, false]
        );
    }

    #[test]
    fn kw_hit_multiword_substring_singleword_boundary() {
        // 'new pole' multi-kata → substring; 'np' kata tunggal → \b.
        assert!(kw_hit("my new pole x", NEW_POLE_KW));
        assert!(!kw_hit("newpole", NEW_POLE_KW));
        assert!(kw_hit("xx np yy", NEW_POLE_KW));
        // keyword dengan meta-karakter regex lolos escape; `\b` antara dua
        // karakter bukan-kata tak pernah cocok — Python memberi False juga.
        assert!(!kw_hit("a (np) b", &["(np)"]));
        assert!(kw_hit("x(np)y", &["(np)"]));
    }

    #[test]
    fn parse_coords_matches_python() {
        assert_eq!(
            parse_coords("107.1,-6.2,0 107.2,-6.3 junk 1,2,3,4 9.5,9.6 -7,-8"),
            vec![
                (107.1, -6.2),
                (107.2, -6.3),
                (1.0, 2.0),
                (9.5, 9.6),
                (-7.0, -8.0)
            ]
        );
        assert!(parse_coords("").is_empty());
        assert!(parse_coords("junk").is_empty());
    }

    #[test]
    fn geo_matches_python() {
        let a = (107.1, -6.2);
        let b = (107.20001, -6.20002);
        let c = (107.3, -6.25);
        let two = line_length_m(&[a, b]);
        assert!((two - 11055.559794376553).abs() < 1e-6, "{two}");
        let three = line_length_m(&[a, b, c]);
        assert!((three - 23426.936397931655).abs() < 1e-6, "{three}");
        assert!((haversine_m(a, b) - two).abs() < 1e-9);
    }

    #[test]
    fn dist_point_to_segment_cases() {
        assert_eq!(dist_point_to_segment(4.0, 5.0, 1.0, 1.0, 1.0, 1.0), 5.0);
        assert_eq!(dist_point_to_segment(2.0, 0.0, 0.0, 0.0, 1.0, 0.0), 1.0);
        assert_eq!(dist_point_to_segment(0.5, 0.5, 0.0, 0.0, 1.0, 0.0), 0.5);
    }

    #[test]
    fn segment_codes_match_python() {
        assert_eq!(
            extract_segment_codes("tst-aaf-d13 dan TST-AAG-f08 xx TST-AAF-D13"),
            vec!["TST-AAF-D13".to_string(), "TST-AAG-F08".to_string()]
        );
        assert!(extract_segment_codes("tidak ada kode").is_empty());
        assert!(seg_fullmatch_helper("TST-AAF-D13"));
        assert!(!seg_fullmatch_helper("XX-MTM-D13 extra"));
    }

    fn seg_fullmatch_helper(s: &str) -> bool {
        segment_full_match(&s.trim().to_uppercase())
    }

    #[test]
    fn sanitize_kml_matches_python() {
        let raw = "<?xml version=\"1.0\"?><kml xmlns=\"http://www.opengis.net/kml/2.2\">\
                   <Document><ns2:link href=\"x\"/><Folder><name>a</name></Folder>\
                   <ns2:foo>text</ns2:foo><Placemark/></Document></kml>";
        let cleaned = sanitize_kml(raw);
        assert_eq!(
            cleaned,
            "<?xml version=\"1.0\"?><kml xmlns=\"http://www.opengis.net/kml/2.2\">\
             <Document><Folder><name>a</name></Folder><Placemark/></Document></kml>"
        );
        // bersih → dipakai apa adanya.
        let clean = raw.replace("ns2:", "");
        assert_eq!(sanitize_kml(&clean), Cow::Borrowed(clean.as_str()));
    }

    #[test]
    fn q_and_us() {
        assert_eq!(q(NS, "name"), "{http://www.opengis.net/kml/2.2}name");
        // cache tak boleh mencampur nama berbeda.
        assert_eq!(q(NS, "Folder"), "{http://www.opengis.net/kml/2.2}Folder");
        assert_eq!(us("\u{200e}TST-AAH-D10\u{feff}"), "TST-AAH-D10");
        assert_eq!(us("  PO 1 \t\n"), "PO 1");
        assert_eq!(us(""), "");
    }

    fn build_tree() -> (Tree, NodeId) {
        let mut tree = Tree::new(tag("kml"));
        let doc = tree.create(tag("Document"));
        tree.append_child(tree.root, doc);
        (tree, doc)
    }

    #[test]
    fn folder_helpers() {
        let (mut tree, doc) = build_tree();
        let f1 = get_or_create_subfolder(&mut tree, doc, NS, "FEEDER");
        let f2 = get_or_create_subfolder(&mut tree, doc, NS, "feeder");
        assert_eq!(f1, f2); // case-insensitive → instance sama
        assert_eq!(folder_name(&tree, f1, NS), "FEEDER");
        // missing name → ""
        let plain = tree.create(tag("Folder"));
        tree.append_child(doc, plain);
        assert_eq!(folder_name(&tree, plain, NS), "");
    }

    fn placemark_in(tree: &mut Tree, parent: NodeId) -> NodeId {
        let pm = tree.create(tag("Placemark"));
        tree.append_child(parent, pm);
        pm
    }

    fn set_name(tree: &mut Tree, pm: NodeId, text: &str) {
        let n = tree.create(tag("name"));
        tree.append_child(pm, n);
        tree.set_text(n, Some(text.to_string()));
    }

    #[test]
    fn placemark_text_helpers() {
        let (mut tree, doc) = build_tree();
        let pm = placemark_in(&mut tree, doc);
        set_name(&mut tree, pm, "\u{200e}EXT POLE\u{feff}");
        let d = tree.create(tag("description"));
        tree.append_child(pm, d);
        tree.set_text(
            d,
            Some("  <b>EXT</b> sharing \n POLE ".to_string()),
        );
        assert_eq!(placemark_name(&tree, pm, NS).unwrap(), "\u{200e}EXT POLE\u{feff}");
        assert_eq!(placemark_name_clean(&tree, pm, NS), "EXT POLE");
        assert_eq!(placemark_description(&tree, pm, NS), "ext sharing pole");
        assert!(has_existing_context(&tree, pm, NS));
        // tanpa ExtendedData → None
        assert_eq!(get_original_folder_path(&tree, pm, NS), None);
    }

    #[test]
    fn original_folder_path() {
        let (mut tree, doc) = build_tree();
        let pm = placemark_in(&mut tree, doc);
        let ed = tree.create(tag("ExtendedData"));
        tree.append_child(pm, ed);
        let d1 = tree.create(tag("Data"));
        tree.append_child(ed, d1);
        tree.set(d1, "name", "Other");
        let d2 = tree.create(tag("Data"));
        tree.append_child(ed, d2);
        tree.set(d2, "name", "OriginalFolderPath");
        let v = tree.create(tag("value"));
        tree.append_child(d2, v);
        tree.set_text(v, Some("FE/CLUSTER/LINE A".to_string()));
        assert_eq!(
            get_original_folder_path(&tree, pm, NS),
            Some("FE/CLUSTER/LINE A".to_string())
        );
    }

    fn folder(tree: &mut Tree, parent: NodeId, name: &str) -> NodeId {
        let f = tree.create(tag("Folder"));
        tree.append_child(parent, f);
        let n = tree.create(tag("name"));
        tree.append_child(f, n);
        tree.set_text(n, Some(name.to_string()));
        f
    }

    #[test]
    fn under_review_and_drop() {
        let (mut tree, doc) = build_tree();
        let rev = folder(&mut tree, doc, "REVIEW_UNCLASSIFIED");
        let inner = folder(&mut tree, rev, "ASAL");
        let pm = placemark_in(&mut tree, inner);
        assert!(under_review(&tree, pm, NS));
        let nrm = folder(&mut tree, doc, "FEEDER");
        let pm2 = placemark_in(&mut tree, nrm);
        assert!(!under_review(&tree, pm2, NS));
        // drop subtree: Python _drop
        drop_subtree(&mut tree, rev);
        assert!(!tree.is_alive(rev));
        assert!(!tree.is_alive(inner));
        assert!(!tree.is_alive(pm));
        assert!(tree.is_alive(pm2));
    }

    #[test]
    fn coords_and_center_and_point() {
        let (mut tree, doc) = build_tree();
        let f = folder(&mut tree, doc, "DUMMY");
        let pm = placemark_in(&mut tree, f);
        let pt = tree.create(tag("Point"));
        tree.append_child(pm, pt);
        let c = tree.create(tag("coordinates"));
        tree.append_child(pt, c);
        tree.set_text(c, Some("107.1,-6.2 107.2,-6.3".to_string()));
        let linestring = tree.create(tag("LineString"));
        tree.append_child(f, linestring);
        let c2 = tree.create(tag("coordinates"));
        tree.append_child(linestring, c2);
        tree.set_text(c2, Some("107.0,-6.0 107.5,-6.5".to_string()));

        assert_eq!(point_of(&tree, pm, NS), Some((107.1, -6.2)));
        assert_eq!(
            coords_of(&tree, f, NS),
            vec![(107.1, -6.2), (107.2, -6.3), (107.0, -6.0), (107.5, -6.5)]
        );
        let ctr = center_of(&tree, f, NS).unwrap();
        assert!((ctr.0 - 107.2).abs() < 1e-9 && (ctr.1 + 6.25).abs() < 1e-9);
    }

    #[test]
    fn universe_and_match() {
        let (mut tree, doc) = build_tree();
        let dn = tree.create(tag("name"));
        tree.append_child(doc, dn);
        tree.set_text(dn, Some("TST-AAF-D13 bundle".to_string()));
        folder(&mut tree, doc, "TST-AAG-F08 area");
        let u = build_segment_universe(&tree, NS, &["TST-AAF-D13", "random junk"]);
        assert!(u.iter().any(|c| c == "TST-AAF-D13"));
        assert!(u.iter().any(|c| c == "TST-AAG-F08"));
        assert!(!u.iter().any(|c| *c == "random junk"));
        assert!(placemark_matches_segment("x TST-AAF-D13 y", &u));
        assert!(!placemark_matches_segment("TST-AAH-D10", &u));
    }
}
