use std::collections::BTreeMap;

use memchr::memchr;
use memchr::memmem;
use rustc_hash::FxHashMap;

#[derive(Debug, Clone, Copy)]
pub struct ChildSpan {
    pub name_start: usize,
    pub name_end: usize,
    pub start: usize,
    pub end: usize,
}

impl ChildSpan {
    #[inline]
    pub fn name<'a>(&self, text: &'a str) -> &'a str {
        &text[self.name_start..self.name_end]
    }

    #[inline]
    pub fn raw<'a>(&self, text: &'a str) -> &'a str {
        &text[self.start..self.end]
    }
}

pub struct SpanIndex<'a> {
    pub text: &'a str,
    children_map: FxHashMap<(usize, usize), Vec<ChildSpan>>,
}

#[inline]
fn is_tag_name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b':' || b == b'.' || b >= 0x80
}

#[inline]
fn tag_name_end(b: &[u8], from: usize, to: usize) -> Option<usize> {
    let mut i = from;
    while i < to && is_tag_name_byte(b[i]) {
        i += 1;
    }
    if i > from { Some(i) } else { None }
}

impl<'a> SpanIndex<'a> {
    /// Build a single-pass SIMD-accelerated byte span map for every XML element.
    pub fn build(text: &'a str) -> Self {
        let b = text.as_bytes();
        let n = b.len();
        let mut children_map: FxHashMap<(usize, usize), Vec<ChildSpan>> = FxHashMap::default();
        let mut stack: Vec<(usize, Vec<ChildSpan>)> = Vec::with_capacity(16);

        let comment_end = memmem::Finder::new(b"-->");
        let cdata_end = memmem::Finder::new(b"]]>");
        let pi_end = memmem::Finder::new(b"?>");

        let mut i = 0usize;
        while i < n {
            let Some(rel_lt) = memchr(b'<', &b[i..]) else {
                break;
            };
            let lt = i + rel_lt;
            let rest = &b[lt..];

            if rest.starts_with(b"<!--") {
                i = comment_end.find(&rest[4..]).map_or(n, |p| lt + 4 + p + 3);
                continue;
            }
            if rest.starts_with(b"<![CDATA[") {
                i = cdata_end.find(&rest[9..]).map_or(n, |p| lt + 9 + p + 3);
                continue;
            }
            if rest.starts_with(b"<?") {
                i = pi_end.find(&rest[2..]).map_or(n, |p| lt + 2 + p + 2);
                continue;
            }

            let Some(rel_gt) = memchr(b'>', &b[lt + 1..]) else {
                break;
            };
            let gt = lt + 1 + rel_gt;

            let closing = b.get(lt + 1) == Some(&b'/');
            let name_start = if closing { lt + 2 } else { lt + 1 };
            let Some(name_end) = tag_name_end(b, name_start, gt) else {
                i = gt + 1;
                continue;
            };

            let mut k = gt;
            while k > lt && b[k - 1].is_ascii_whitespace() {
                k -= 1;
            }
            let selfclose = !closing && k > lt && b[k - 1] == b'/';

            if selfclose {
                if let Some(top) = stack.last_mut() {
                    top.1.push(ChildSpan {
                        name_start,
                        name_end,
                        start: lt,
                        end: gt + 1,
                    });
                }
                i = gt + 1;
                continue;
            }

            if !closing {
                if let Some(top) = stack.last_mut() {
                    top.1.push(ChildSpan {
                        name_start: 0,
                        name_end: 0,
                        start: lt,
                        end: 0,
                    });
                }
                stack.push((gt + 1, Vec::new()));
                i = gt + 1;
                continue;
            }

            let Some((fr_start, fr_children)) = stack.pop() else {
                i = gt + 1;
                continue;
            };
            if let Some(parent) = stack.last_mut()
                && let Some(last) = parent.1.last_mut()
                && last.name_end == 0
            {
                last.name_start = name_start;
                last.name_end = name_end;
                last.end = gt + 1;
            }
            children_map.insert((fr_start, lt), fr_children);
            i = gt + 1;
        }

        Self { text, children_map }
    }

    #[inline]
    pub fn children(&self, start: usize, end: usize) -> &[ChildSpan] {
        self.children_map
            .get(&(start, end))
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }
}

/// Extract inner XML `(content_start, content_end)` for the first `<tag...>...</tag>` inside `slice`.
pub fn tag_content_range(text: &str, range_start: usize, range_end: usize, tag: &str) -> Option<(usize, usize)> {
    let sub = &text[range_start..range_end];
    let open_pat = format!("<{tag}");
    let rel = sub.find(&open_pat)?;
    let after_name = rel + open_pat.len();
    let next_b = sub.as_bytes().get(after_name)?;
    if *next_b != b'>' && !next_b.is_ascii_whitespace() {
        return None;
    }
    let gt = sub[after_name..].find('>')? + after_name;
    let c_start = range_start + gt + 1;
    let close_pat = format!("</{tag}>");
    let c_end = text[c_start..range_end].rfind(&close_pat)? + c_start;
    Some((c_start, c_end))
}

/// Find the `<Document>...</Document>` content range in an S1 `doc.kml`.
pub fn document_region(text: &str) -> Option<(usize, usize)> {
    let doc_open = text.find("<Document")?;
    let open_gt = text[doc_open..].find('>')? + doc_open;
    let ds = open_gt + 1;
    let de = text.rfind("</Document>")?;
    Some((ds, de))
}

/// Minimal entity unescape matching Python `_s1_unescape`.
pub fn unescape_xml(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Extract raw `<Placemark>` byte slices in depth-first S1 order.
pub fn collect_pm_raw_spans(idx: &SpanIndex<'_>, ds: usize, de: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    fn walk(idx: &SpanIndex<'_>, s: usize, e: usize, out: &mut Vec<(usize, usize)>) {
        for ch in idx.children(s, e) {
            let nm = ch.name(idx.text);
            if nm == "Placemark" {
                out.push((ch.start, ch.end));
            } else if matches!(nm, "Folder" | "Document") {
                if let Some((cs, ce)) = inner_range(idx.text, ch.start, ch.end, nm) {
                    walk(idx, cs, ce, out);
                }
            }
        }
    }
    walk(idx, ds, de, &mut out);
    out
}

#[inline]
pub fn inner_range(text: &str, start: usize, end: usize, tag_name: &str) -> Option<(usize, usize)> {
    let seg = &text[start..end];
    let gt = seg.find('>')?;
    if gt > 0 && seg.as_bytes()[gt - 1] == b'/' {
        return None;
    }
    let cs = start + gt + 1;
    let close_len = tag_name.len() + 3; // "</" + tag + ">"
    if cs + close_len > end {
        return None;
    }
    let ce = end - close_len;
    if ce >= cs && text[ce..end].starts_with("</") {
        Some((cs, ce))
    } else {
        text[cs..end]
            .rfind(&format!("</{tag_name}>"))
            .map(|p| (cs, cs + p))
    }
}

/// Inject missing `xmlns:gx` / `xmlns:atom` / `xmlns:ns1` / `xmlns:kml` declarations matching `_s1_decls`.
pub fn s1_decls(text: &str) -> String {
    let b = text.as_bytes();
    let n = b.len();
    let mut astack: Vec<Option<&'static str>> = Vec::with_capacity(16);
    let mut out = String::with_capacity(text.len() + 512);

    let comment_end = memmem::Finder::new(b"-->");
    let cdata_end = memmem::Finder::new(b"]]>");
    let pi_end = memmem::Finder::new(b"?>");

    let mut i = 0usize;
    while i < n {
        let Some(rel_lt) = memchr(b'<', &b[i..]) else {
            out.push_str(&text[i..]);
            break;
        };
        let lt = i + rel_lt;
        out.push_str(&text[i..lt]);
        let rest = &b[lt..];

        if rest.starts_with(b"<!--") {
            let j = comment_end.find(&rest[4..]).map_or(n, |p| lt + 4 + p + 3);
            out.push_str(&text[lt..j]);
            i = j;
            continue;
        }
        if rest.starts_with(b"<![CDATA[") {
            let j = cdata_end.find(&rest[9..]).map_or(n, |p| lt + 9 + p + 3);
            out.push_str(&text[lt..j]);
            i = j;
            continue;
        }
        if rest.starts_with(b"<?") {
            let j = pi_end.find(&rest[2..]).map_or(n, |p| lt + 2 + p + 2);
            out.push_str(&text[lt..j]);
            i = j;
            continue;
        }
        let Some(rel_gt) = memchr(b'>', &b[lt + 1..]) else {
            out.push_str(&text[lt..]);
            break;
        };
        let gt = lt + 1 + rel_gt;
        let seg = &text[lt..=gt];
        let closing = b.get(lt + 1) == Some(&b'/');
        let name_start = if closing { lt + 2 } else { lt + 1 };
        let Some(name_end) = tag_name_end(b, name_start, gt) else {
            out.push_str(seg);
            i = gt + 1;
            continue;
        };
        let name = &text[name_start..name_end];
        let after_name = name_end;
        let selfclose = !closing && seg[..seg.len() - 1].trim_end().ends_with('/');
        if name == "kml" {
            out.push_str(seg);
            i = gt + 1;
            continue;
        }

        let prefix_uri = name.split_once(':').and_then(|(p, _)| match p {
            "gx" => Some(("gx", crate::config::GX_NS)),
            "atom" => Some(("atom", crate::config::ATOM_NS)),
            "ns1" => Some(("ns1", crate::config::KML_NS)),
            _ => None,
        });

        let attrs = &text[after_name..gt];
        let add_prefix = prefix_uri.filter(|(p, _)| {
            !astack
                .iter()
                .any(|entry| entry.as_deref() == Some(*p))
        });
        let add_kml_attr = attrs.contains("kml:");

        if add_prefix.is_some() || add_kml_attr {
            out.push('<');
            out.push_str(name);
            if let Some((p, u)) = add_prefix {
                out.push_str(" xmlns:");
                out.push_str(p);
                out.push_str("=\"");
                out.push_str(u);
                out.push('"');
            }
            let attr_trimmed = if selfclose {
                let without_slash = attrs.trim_end();
                without_slash.strip_suffix('/').unwrap_or(without_slash).trim_end()
            } else {
                attrs
            };
            out.push_str(attr_trimmed);
            if add_kml_attr && !attrs.contains("xmlns:kml=") {
                out.push_str(" xmlns:kml=\"");
                out.push_str(crate::config::KML_NS);
                out.push('"');
            }
            out.push_str(if selfclose { "/>" } else { ">" });
        } else {
            out.push_str(seg);
        }

        if !closing && !selfclose {
            astack.push(prefix_uri.map(|(p, _)| p));
        } else if closing {
            let _ = astack.pop();
        }
        i = gt + 1;
    }

    let _ = BTreeMap::<String, String>::new();
    out
}
