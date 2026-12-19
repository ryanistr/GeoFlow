use std::sync::LazyLock;

use regex::Regex;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::config::{ATOM_NS, KML_NS};
use crate::span_index::{SpanIndex, document_region, inner_range, s1_decls, unescape_xml};
use crate::xml_dom::{XmlNode, heal_unbound_prefixes, parse_xml};

static RE_FOLDER_OPEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^<Folder[^>]*>").unwrap());
static RE_LEADING_NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)^\s*<name>(.*?)</name>").unwrap());

/// Precomputed S1 shared `<Style>` + `<StyleMap>` raw blocks for the entire merged KML.
/// Computing `s1_decls` once over all shared styles avoids repeating 5 MB scans per project.
pub struct S1RawExtractor<'a> {
    pub kml_text: &'a str,
    pub shared_styles_decls: String,
    pub style_colors: FxHashMap<String, (String, String)>,
    pub style_maps: FxHashMap<String, String>,
    pub style_doc: XmlNode,
    pub project_order: Vec<String>,
    folder_spans: FxHashMap<String, (usize, usize)>,
}

impl<'a> S1RawExtractor<'a> {
    pub fn prepare(kml_text: &'a str) -> Result<Self, String> {
        let idx = SpanIndex::build(kml_text);
        let (ds, de) = document_region(kml_text)
            .ok_or_else(|| "no <Document> in merged kml".to_string())?;
        let children = idx.children(ds, de);

        let mut sty_buf = String::with_capacity(kml_text.len() / 2);
        let mut smap_buf = String::new();
        let mut folder_spans = FxHashMap::default();
        let mut project_order = Vec::new();

        for ch in children {
            let nm = ch.name(kml_text);
            let raw = ch.raw(kml_text);
            if nm == "Style" {
                sty_buf.push_str(raw);
            } else if nm == "StyleMap" {
                smap_buf.push_str(raw);
            } else if nm == "Folder"
                && let Some(open_m) = RE_FOLDER_OPEN.find(raw)
                && let Some(name_cap) = RE_LEADING_NAME.captures(&raw[open_m.end()..])
            {
                let pname = unescape_xml(&name_cap[1]);
                if !pname.is_empty() && !folder_spans.contains_key(&pname) {
                    project_order.push(pname.clone());
                    folder_spans.insert(pname, (ch.start, ch.end));
                }
            }
        }

        let mut styles_combined = String::with_capacity(sty_buf.len() + smap_buf.len());
        styles_combined.push_str(&sty_buf);
        styles_combined.push_str(&smap_buf);
        let shared_styles_decls = s1_decls(&styles_combined);

        let mut style_colors = FxHashMap::default();
        let mut style_maps = FxHashMap::default();
        let mut style_doc = XmlNode::new("Document");
        if !styles_combined.is_empty() {
            let wrapped = format!(
                "<kml xmlns=\"{KML_NS}\" xmlns:gx=\"http://www.google.com/kml/ext/2.2\" xmlns:atom=\"{ATOM_NS}\"><Document>{styles_combined}</Document></kml>"
            );
            let healed = heal_unbound_prefixes(&wrapped);
            if let Ok(mut style_root) = parse_xml(&healed)
                && let Some(sd) = style_root.document_mut()
            {
                (style_colors, style_maps) =
                    crate::pipeline::presets::style_lookup(Some(sd));
                style_doc = std::mem::replace(sd, XmlNode::new("Document"));
            }
        }

        Ok(Self {
            kml_text,
            shared_styles_decls,
            style_colors,
            style_maps,
            style_doc,
            project_order,
            folder_spans,
        })
    }

    /// Build Tahap-1 `doc.kml` without the shared style block, plus the byte offset after `</name>`
    /// where `shared_styles_decls` belongs.
    pub fn s1_body_only_kml(&self, project: &str) -> Result<(usize, String), String> {
        let Some(&(fs, fe)) = self.folder_spans.get(project) else {
            return Err(format!("project not found: {project}"));
        };
        let raw = &self.kml_text[fs..fe];
        let open_m = RE_FOLDER_OPEN
            .find(raw)
            .ok_or_else(|| format!("malformed Folder open tag for {project}"))?;
        let m0end = open_m.end();
        let nm_cap = RE_LEADING_NAME
            .captures(&raw[m0end..])
            .ok_or_else(|| format!("missing Folder name for {project}"))?;
        let nm_full = nm_cap.get(0).unwrap();
        let rel_name_start = nm_full.as_str().find("<name").unwrap_or(0);
        let n_open = m0end + rel_name_start;
        let n_close = m0end + nm_full.end();
        let close = raw
            .rfind("</Folder>")
            .ok_or_else(|| format!("missing </Folder> for {project}"))?;

        let mut body_part = String::with_capacity(close - m0end + 32);
        body_part.push_str(&raw[m0end..n_open]);
        body_part.push_str(&raw[n_close..close]);
        body_part.push_str("</Document></kml>");
        let body_decls = s1_decls(&body_part);

        let esc_project = project.replace('&', "&amp;");
        let prefix = "<kml xmlns=\"http://www.opengis.net/kml/2.2\" xmlns:gx=\"http://www.google.com/kml/ext/2.2\"><Document><name>";
        let insert_pos = prefix.len() + esc_project.len() + "</name>".len();
        let mut out = String::with_capacity(insert_pos + body_decls.len());
        out.push_str(prefix);
        out.push_str(&esc_project);
        out.push_str("</name>");
        out.push_str(&body_decls);
        Ok((insert_pos, out))
    }

    /// Build the byte-exact Tahap-1 `doc.kml` string for a project.
    pub fn s1_doc_kml(&self, project: &str) -> Result<String, String> {
        let (insert_pos, body_only) = self.s1_body_only_kml(project)?;
        let mut out = String::with_capacity(body_only.len() + self.shared_styles_decls.len());
        out.push_str(&body_only[..insert_pos]);
        out.push_str(&self.shared_styles_decls);
        out.push_str(&body_only[insert_pos..]);
        Ok(out)
    }

    /// Parse a single project's `<Folder>` slice directly in parallel worker threads without
    /// parsing or cloning global `<Style>`/`<StyleMap>` definitions 15 times.
    pub fn parse_project_s1(&self, project: &str) -> Result<XmlNode, String> {
        let Some(&(fs, fe)) = self.folder_spans.get(project) else {
            return Err(format!("project not found: {project}"));
        };
        let raw_folder = &self.kml_text[fs..fe];
        let wrapped = format!(
            "<kml xmlns=\"{KML_NS}\" xmlns:gx=\"http://www.google.com/kml/ext/2.2\" xmlns:atom=\"{ATOM_NS}\">{raw_folder}</kml>"
        );
        let healed = heal_unbound_prefixes(&wrapped);
        let root = parse_xml(&healed)?;
        let folder = root
            .children
            .into_iter()
            .find(|c| c.local == "Folder")
            .ok_or_else(|| format!("missing Folder element for {project}"))?;

        let mut p_root = XmlNode::new("kml");
        p_root.set_attr("xmlns", KML_NS);
        let mut p_doc = XmlNode::new("Document");
        p_doc.children.push(XmlNode::with_text("name", project));
        p_doc.children.push(XmlNode::with_text("open", "1"));
        p_doc.children.extend(folder.children);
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
        p_doc.children.push(link);
        p_root.children.push(p_doc);
        Ok(p_root)
    }
}

/// Split merged `doc.kml` into `{project_name: <kml root>}` with ONLY transitively needed Styles/StyleMaps.
pub fn split_merged_projects(kml_text: &str) -> Result<Vec<(String, XmlNode)>, String> {
    let healed = heal_unbound_prefixes(kml_text);
    let root = parse_xml(&healed)?;
    let doc = root
        .document()
        .ok_or_else(|| "no <Document> in merged kml".to_string())?;

    let mut styles: Vec<&XmlNode> = Vec::new();
    let mut style_by_id: FxHashMap<&str, &XmlNode> = FxHashMap::default();
    let mut folders: Vec<&XmlNode> = Vec::new();

    for c in &doc.children {
        if (c.local == "Style" || c.local == "StyleMap")
            && let Some(id) = c.attr("id")
        {
            styles.push(c);
            style_by_id.entry(id).or_insert(c);
        } else if c.local == "Folder" {
            folders.push(c);
        }
    }

    let collect_needed_ids = |folder: &XmlNode| -> FxHashSet<String> {
        let mut ids: FxHashSet<String> = FxHashSet::default();
        let mut stack = vec![folder];
        while let Some(el) = stack.pop() {
            if el.local == "styleUrl" {
                if let Some(t) = el.text.as_deref() {
                    let clean = t.trim().trim_start_matches('#');
                    if !clean.is_empty() {
                        ids.insert(clean.to_string());
                    }
                }
            } else if el.local == "Style" {
                for sub in &el.children {
                    if sub.local == "styleUrl"
                        && let Some(t) = sub.text.as_deref()
                    {
                        let clean = t.trim().trim_start_matches('#');
                        if !clean.is_empty() {
                            ids.insert(clean.to_string());
                        }
                    }
                }
            }
            if (el.local == "Style" || el.local == "StyleMap")
                && let Some(id) = el.attr("id")
            {
                ids.insert(id.to_string());
            }
            for ch in &el.children {
                stack.push(ch);
            }
        }
        for _hop in 0..4 {
            let mut add = Vec::new();
            for mid in &ids {
                if let Some(m) = style_by_id.get(mid.as_str())
                    && m.local == "StyleMap"
                {
                    let mut mstack = vec![*m];
                    while let Some(n) = mstack.pop() {
                        if n.local == "styleUrl"
                            && let Some(t) = n.text.as_deref()
                        {
                            let clean = t.trim().trim_start_matches('#');
                            if !clean.is_empty() && !ids.contains(clean) {
                                add.push(clean.to_string());
                            }
                        }
                        for c in &n.children {
                            mstack.push(c);
                        }
                    }
                }
            }
            if add.is_empty() {
                break;
            }
            for a in add {
                ids.insert(a);
            }
        }
        ids
    };

    let mut out = Vec::with_capacity(folders.len());
    for folder in folders {
        let pname = folder.folder_name();
        if pname.is_empty() {
            continue;
        }
        let wanted = collect_needed_ids(folder);

        let mut p_root = XmlNode::new("kml");
        p_root.set_attr("xmlns", KML_NS);
        let mut p_doc = XmlNode::new("Document");
        p_doc.children.push(XmlNode::with_text("name", pname));
        for s in &styles {
            if let Some(id) = s.attr("id")
                && wanted.contains(id)
            {
                p_doc.children.push((*s).clone());
            }
        }
        p_doc.children.push(XmlNode::with_text("open", "1"));
        for ch in &folder.children {
            p_doc.children.push(ch.clone());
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
        p_doc.children.push(link);
        p_root.children.push(p_doc);
        out.push((pname.to_string(), p_root));
    }

    let _ = inner_range;
    Ok(out)
}
