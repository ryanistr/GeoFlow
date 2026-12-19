use std::collections::BTreeSet;
use std::borrow::Cow;
use std::io::Cursor;

use quick_xml::Reader;
use quick_xml::events::Event;
use regex::Regex;
use std::sync::LazyLock;

use crate::config::{ATOM_NS, GX_NS, KML_NS};

static RE_PREFIX_USE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<([A-Za-z_][\w.-]*):").expect("prefix use regex"));
static RE_PREFIX_DECL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"xmlns:([A-Za-z_][\w.-]*)\s*=").expect("prefix decl regex"));
static RE_ROOT_TAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<kml\b[^>]*>").expect("root tag regex"));

/// Heal undeclared XML namespace prefixes (such as `<ns1:...>`), binding them to KML NS.
pub fn heal_unbound_prefixes(kml_text: &str) -> String {
    let mut used: BTreeSet<&str> = BTreeSet::new();
    for cap in RE_PREFIX_USE.captures_iter(kml_text) {
        if let Some(m) = cap.get(1) {
            used.insert(m.as_str());
        }
    }
    if used.is_empty() {
        return kml_text.to_string();
    }
    for cap in RE_PREFIX_DECL.captures_iter(kml_text) {
        if let Some(m) = cap.get(1) {
            used.remove(m.as_str());
        }
    }
    if used.is_empty() {
        return kml_text.to_string();
    }
    let Some(m) = RE_ROOT_TAG.find(kml_text) else {
        return kml_text.to_string();
    };
    let mut extra = String::new();
    for p in used {
        extra.push_str(&format!(" xmlns:{p}=\"{KML_NS}\""));
    }
    let cut = m.end() - 1;
    let mut out = String::with_capacity(kml_text.len() + extra.len());
    out.push_str(&kml_text[..cut]);
    out.push_str(&extra);
    out.push_str(&kml_text[cut..]);
    out
}

#[derive(Debug, Clone)]
pub struct XmlNode {
    pub raw_tag: String,
    pub local: String,
    pub attrs: Vec<(String, String)>,
    pub text: Option<String>,
    pub tail: Option<String>,
    pub children: Vec<XmlNode>,
    /// Index assigned to each <Placemark> in S1 order (`_pmidx`).
    pub pmidx: Option<usize>,
    /// Track whether S3/S4 moved/added provenance or changed icon/style.
    pub added_by_stage: bool,
}

impl XmlNode {
    pub fn new(tag: impl Into<String>) -> Self {
        let raw_tag = tag.into();
        let local = local_of(&raw_tag).to_string();
        Self {
            raw_tag,
            local,
            attrs: Vec::new(),
            text: None,
            tail: None,
            children: Vec::new(),
            pmidx: None,
            added_by_stage: false,
        }
    }

    pub fn with_text(tag: impl Into<String>, text: impl Into<String>) -> Self {
        let mut node = Self::new(tag);
        node.text = Some(text.into());
        node
    }

    #[inline]
    pub fn attr(&self, key: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == key || local_of(k) == key)
            .map(|(_, v)| v.as_str())
    }

    pub fn set_attr(&mut self, key: impl Into<String>, val: impl Into<String>) {
        let key = key.into();
        let val = val.into();
        if let Some(existing) = self.attrs.iter_mut().find(|(k, _)| *k == key) {
            existing.1 = val;
        } else {
            self.attrs.push((key, val));
        }
    }

    #[inline]
    pub fn child(&self, local_name: &str) -> Option<&XmlNode> {
        self.children.iter().find(|c| c.local == local_name)
    }

    #[inline]
    pub fn child_mut(&mut self, local_name: &str) -> Option<&mut XmlNode> {
        self.children.iter_mut().find(|c| c.local == local_name)
    }

    #[inline]
    pub fn child_text(&self, local_name: &str) -> Option<&str> {
        self.child(local_name)?.text.as_deref()
    }

    pub fn folder_name(&self) -> &str {
        self.child_text("name").unwrap_or("").trim()
    }

    pub fn find_descendant_text(&self, local_name: &str) -> Option<&str> {
        for c in &self.children {
            if c.local == local_name {
                return c.text.as_deref();
            }
            if let Some(found) = c.find_descendant_text(local_name) {
                return Some(found);
            }
        }
        None
    }

    pub fn collect_descendants<'a>(&'a self, local_name: &str, out: &mut Vec<&'a XmlNode>) {
        for c in &self.children {
            if c.local == local_name {
                out.push(c);
            }
            c.collect_descendants(local_name, out);
        }
    }

    pub fn collect_placemarks_mut<'a>(&'a mut self, out: &mut Vec<&'a mut XmlNode>) {
        for c in &mut self.children {
            if c.local == "Placemark" {
                out.push(c);
            } else {
                c.collect_placemarks_mut(out);
            }
        }
    }

    pub fn document(&self) -> Option<&XmlNode> {
        if self.local == "Document" {
            Some(self)
        } else {
            self.child("Document")
        }
    }

    pub fn document_mut(&mut self) -> Option<&mut XmlNode> {
        if self.local == "Document" {
            Some(self)
        } else {
            self.child_mut("Document")
        }
    }
}

#[inline]
pub fn local_of(tag: &str) -> &str {
    if let Some((_, rhs)) = tag.rsplit_once('}') {
        rhs
    } else if let Some((_, rhs)) = tag.split_once(':') {
        rhs
    } else {
        tag
    }
}

/// Normalize element tags from arbitrary prefixes (e.g. `ns0:Folder` -> `Folder`)
/// matching Python `xmlns:KML` / `xmlns:gx` / `xmlns:atom` rules when merging.
pub fn normalize_tag_for_kml(raw_tag: &str) -> String {
    if let Some((prefix, local)) = raw_tag.split_once(':') {
        match prefix {
            "gx" => format!("gx:{local}"),
            "atom" => format!("atom:{local}"),
            "kml" | "ns0" => local.to_string(),
            _ => raw_tag.to_string(),
        }
    } else {
        raw_tag.to_string()
    }
}

fn is_valid_xml_ref(tail: &[u8]) -> bool {
    if tail.is_empty() {
        return false;
    }
    if tail[0] == b'#' {
        if tail.len() >= 3 && (tail[1] == b'x' || tail[1] == b'X') {
            let mut i = 2;
            while i < tail.len() && tail[i].is_ascii_hexdigit() {
                i += 1;
            }
            return i > 2 && i < tail.len() && tail[i] == b';';
        }
        let mut i = 1;
        while i < tail.len() && tail[i].is_ascii_digit() {
            i += 1;
        }
        return i > 1 && i < tail.len() && tail[i] == b';';
    }
    if !(tail[0].is_ascii_alphabetic() || tail[0] == b'_') {
        return false;
    }
    let mut i = 1;
    while i < tail.len()
        && i < 32
        && (tail[i].is_ascii_alphanumeric() || matches!(tail[i], b'_' | b'-' | b'.'))
    {
        i += 1;
    }
    i < tail.len() && tail[i] == b';'
}

/// Escape bare `&` outside CDATA sections so `quick-xml` handles real-world KML.
pub fn sanitize_bare_ampersands(xml: &str) -> Cow<'_, str> {
    let bytes = xml.as_bytes();
    if !bytes.contains(&b'&') {
        return Cow::Borrowed(xml);
    }
    let mut out: Option<String> = None;
    let mut last = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"<![CDATA[") {
            if let Some(rel) = xml[i + 9..].find("]]>") {
                i = i + 9 + rel + 3;
                continue;
            }
            break;
        }
        if bytes[i] == b'&' && !is_valid_xml_ref(&bytes[i + 1..]) {
            let buf = out.get_or_insert_with(|| String::with_capacity(xml.len() + 32));
            buf.push_str(&xml[last..i]);
            buf.push_str("&amp;");
            last = i + 1;
        }
        i += 1;
    }
    match out {
        Some(mut buf) => {
            buf.push_str(&xml[last..]);
            Cow::Owned(buf)
        }
        None => Cow::Borrowed(xml),
    }
}

/// Parse XML text into an `XmlNode` root using `quick-xml`.
/// Note: leniently handles unbound namespace prefixes & mixed whitespace/CDATA.
pub fn parse_xml(xml_text: &str) -> Result<XmlNode, String> {
    let sanitized = sanitize_bare_ampersands(xml_text);
    let mut reader = Reader::from_reader(Cursor::new(sanitized.as_bytes()));
    reader.config_mut().trim_text(false);
    reader.config_mut().check_end_names = false;

    let mut stack: Vec<XmlNode> = Vec::with_capacity(32);
    let mut roots: Vec<XmlNode> = Vec::with_capacity(1);
    let mut buf = Vec::with_capacity(4096);

    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let raw_tag = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                let mut node = XmlNode::new(raw_tag);
                for a in e.attributes().flatten() {
                    let k = String::from_utf8_lossy(a.key.as_ref()).into_owned();
                    let v = a
                        .unescape_value()
                        .map(|c| c.into_owned())
                        .unwrap_or_else(|_| String::from_utf8_lossy(&a.value).into_owned());
                    node.attrs.push((k, v));
                }
                stack.push(node);
            }
            Ok(Event::Empty(e)) => {
                let raw_tag = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                let mut node = XmlNode::new(raw_tag);
                for a in e.attributes().flatten() {
                    let k = String::from_utf8_lossy(a.key.as_ref()).into_owned();
                    let v = a
                        .unescape_value()
                        .map(|c| c.into_owned())
                        .unwrap_or_else(|_| String::from_utf8_lossy(&a.value).into_owned());
                    node.attrs.push((k, v));
                }
                attach_finished_node(node, &mut stack, &mut roots);
            }
            Ok(Event::End(_)) => {
                if let Some(node) = stack.pop() {
                    attach_finished_node(node, &mut stack, &mut roots);
                }
            }
            Ok(Event::Text(e)) => {
                let txt = e
                    .decode()
                    .map(|c| quick_xml::escape::unescape(&c).map(|u| u.into_owned()).unwrap_or_else(|_| c.into_owned()))
                    .unwrap_or_else(|_| String::from_utf8_lossy(&e).into_owned());
                append_text_to_stack(&mut stack, &txt);
            }
            Ok(Event::CData(e)) => {
                let txt = String::from_utf8_lossy(&e).into_owned();
                append_text_to_stack(&mut stack, &txt);
            }
            Ok(Event::GeneralRef(e)) => {
                let raw_ref = String::from_utf8_lossy(&e);
                let ch = match raw_ref.as_ref() {
                    "amp" => "&".to_string(),
                    "lt" => "<".to_string(),
                    "gt" => ">".to_string(),
                    "quot" => "\"".to_string(),
                    "apos" => "'".to_string(),
                    other => {
                        if let Some(hex) = other.strip_prefix("#x") {
                            u32::from_str_radix(hex, 16)
                                .ok()
                                .and_then(char::from_u32)
                                .map(|c| c.to_string())
                                .unwrap_or_else(|| format!("&{other};"))
                        } else if let Some(dec) = other.strip_prefix('#') {
                            dec.parse::<u32>()
                                .ok()
                                .and_then(char::from_u32)
                                .map(|c| c.to_string())
                                .unwrap_or_else(|| format!("&{other};"))
                        } else {
                            format!("&{other};")
                        }
                    }
                };
                append_text_to_stack(&mut stack, &ch);
            }
            Ok(Event::Decl(_))
            | Ok(Event::Comment(_))
            | Ok(Event::PI(_))
            | Ok(Event::DocType(_)) => {}
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("XML parse error: {e}")),
        }
    }

    while let Some(node) = stack.pop() {
        attach_finished_node(node, &mut stack, &mut roots);
    }

    roots.into_iter().next().ok_or_else(|| "Empty XML document".into())
}

#[inline]
fn attach_finished_node(node: XmlNode, stack: &mut [XmlNode], roots: &mut Vec<XmlNode>) {
    if let Some(parent) = stack.last_mut() {
        parent.children.push(node);
    } else {
        roots.push(node);
    }
}

#[inline]
fn append_text_to_stack(stack: &mut [XmlNode], txt: &str) {
    let Some(top) = stack.last_mut() else {
        return;
    };
    if let Some(last_child) = top.children.last_mut() {
        match &mut last_child.tail {
            Some(existing) => existing.push_str(txt),
            None => last_child.tail = Some(txt.to_string()),
        }
    } else {
        match &mut top.text {
            Some(existing) => existing.push_str(txt),
            None => top.text = Some(txt.to_string()),
        }
    }
}

#[inline]
pub fn push_escaped_text(out: &mut String, s: &str) {
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
}

#[inline]
pub fn push_escaped_attr(out: &mut String, s: &str) {
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
}

/// Serialize an `XmlNode` preserving raw tag/attributes/text/tail (`ElementTree`-style or compact).
pub fn serialize_node(out: &mut String, node: &XmlNode, space_before_self_close: bool) {
    out.push('<');
    out.push_str(&node.raw_tag);
    for (k, v) in &node.attrs {
        out.push(' ');
        out.push_str(k);
        out.push_str("=\"");
        push_escaped_attr(out, v);
        out.push('"');
    }
    if node.children.is_empty() && node.text.is_none() {
        out.push_str(if space_before_self_close { " />" } else { "/>" });
    } else {
        out.push('>');
        if let Some(txt) = &node.text {
            push_escaped_text(out, txt);
        }
        for ch in &node.children {
            serialize_node(out, ch, space_before_self_close);
            if let Some(tail) = &ch.tail {
                push_escaped_text(out, tail);
            }
        }
        out.push_str("</");
        out.push_str(&node.raw_tag);
        out.push('>');
    }
}

pub fn serialize_document(root: &XmlNode, xml_decl: bool, space_before_self_close: bool) -> String {
    let mut out = String::with_capacity(65536);
    if xml_decl {
        out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    }
    serialize_node(&mut out, root, space_before_self_close);
    out
}

/// Strip existing XML declaration / namespace clutter on non-root `<kml>` attributes and build a clean KML wrapper.
pub fn ensure_kml_root_attrs(root: &mut XmlNode) {
    let mut attrs: Vec<(String, String)> = Vec::new();
    let mut has_xmlns = false;
    let mut has_gx = false;
    let mut has_atom = false;
    for (k, v) in &root.attrs {
        if k == "xmlns" {
            has_xmlns = true;
            attrs.push((k.clone(), v.clone()));
        } else if k == "xmlns:gx" {
            has_gx = true;
            attrs.push((k.clone(), v.clone()));
        } else if k == "xmlns:atom" {
            has_atom = true;
            attrs.push((k.clone(), v.clone()));
        } else {
            attrs.push((k.clone(), v.clone()));
        }
    }
    if !has_xmlns {
        attrs.insert(0, ("xmlns".to_string(), KML_NS.to_string()));
    }
    if !has_gx {
        attrs.push(("xmlns:gx".to_string(), GX_NS.to_string()));
    }
    if !has_atom {
        attrs.push(("xmlns:atom".to_string(), ATOM_NS.to_string()));
    }
    root.attrs = attrs;
}

/// Deep-normalize tag names inside a subtree for placement into master KML Document.
pub fn normalize_subtree_tags(node: &mut XmlNode) {
    node.raw_tag = normalize_tag_for_kml(&node.raw_tag);
    node.local = local_of(&node.raw_tag).to_string();
    node.attrs.retain(|(k, _)| !k.starts_with("xmlns"));
    for ch in &mut node.children {
        normalize_subtree_tags(ch);
    }
}
