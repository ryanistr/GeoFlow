use super::model::{NodeId, Tree};
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use std::collections::HashMap;

pub struct ParseResult {
    pub tree: Tree,
    pub ns: String,
}

pub fn parse(xml: &str) -> Result<ParseResult, String> {
    let sanitized = crate::xml_dom::sanitize_bare_ampersands(xml);
    let mut reader = Reader::from_str(&sanitized);
    reader.config_mut().trim_text(false);
    reader.config_mut().check_end_names = false;

    let mut tree = Tree::new("__dummy__");
    tree.nodes.reserve(xml.len() / 80);
    let mut stack: Vec<NodeId> = Vec::new();
    let mut scopes: Vec<(usize, HashMap<String, String>)> = Vec::new();
    let mut root_set = false;
    let mut depth = 0usize;

    let mut buf = Vec::new();
    loop {
        let ev = reader.read_event_into(&mut buf);
        match ev {
            Ok(Event::Start(e)) => {
                let cur_scope = scopes.last().map(|(_, m)| m);
                let (tag, attribs, decls) = read_start(&e, cur_scope);
                let id = tree.create(tag);
                {
                    let el = tree.nodes[id].as_mut().unwrap();
                    el.attrib = attribs;
                }
                if !decls.is_empty() {
                    let mut scope = cur_scope.cloned().unwrap_or_default();
                    for (p, ns) in decls {
                        scope.insert(p, ns);
                    }
                    scopes.push((depth, scope));
                }

                if !root_set {
                    tree.root = id;
                    let ns = tree.nodes[id]
                        .as_ref()
                        .unwrap()
                        .tag
                        .strip_prefix('{')
                        .and_then(|t| t.split_once('}').map(|(n, _)| n.to_string()))
                        .unwrap_or_default();
                    tree.prefixes = extract_prefixes(&e, &ns);
                    root_set = true;
                } else if let Some(parent) = stack.last() {
                    tree.append_child(*parent, id);
                }
                stack.push(id);
                depth += 1;
            }
            Ok(Event::Empty(e)) => {
                let cur_scope = scopes.last().map(|(_, m)| m);
                let (tag, attribs, _decls) = read_start(&e, cur_scope);
                let id = tree.create(tag);
                {
                    let el = tree.nodes[id].as_mut().unwrap();
                    el.attrib = attribs;
                }
                if !root_set {
                    tree.root = id;
                    let ns = tree.nodes[id]
                        .as_ref()
                        .unwrap()
                        .tag
                        .strip_prefix('{')
                        .and_then(|t| t.split_once('}').map(|(n, _)| n.to_string()))
                        .unwrap_or_default();
                    tree.prefixes = extract_prefixes(&e, &ns);
                    root_set = true;
                } else if let Some(parent) = stack.last() {
                    tree.append_child(*parent, id);
                }
            }
            Ok(Event::End(_)) => {
                depth = depth.saturating_sub(1);
                if let Some(_id) = stack.pop()
                    && scopes.last().is_some_and(|(d, _)| *d == depth)
                {
                    scopes.pop();
                }
            }
            Ok(Event::Text(t)) => {
                let txt = t
                    .decode()
                    .map(|c| c.into_owned())
                    .unwrap_or_else(|_| String::from_utf8_lossy(&t).into_owned());
                push_text(&mut tree, &stack, txt);
            }
            Ok(Event::CData(c)) => {
                let txt = String::from_utf8_lossy(&c).into_owned();
                push_text(&mut tree, &stack, txt);
            }
            Ok(Event::GeneralRef(r)) => {
                let raw_ref = String::from_utf8_lossy(&r);
                push_text(&mut tree, &stack, decode_ref(&raw_ref));
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(e) => return Err(format!("parse error: {e}")),
        }
        buf.clear();
    }
    if !root_set {
        return Err("dokumen kosong".to_string());
    }
    let ns = tree.nodes[tree.root]
        .as_ref()
        .unwrap()
        .tag
        .strip_prefix('{')
        .and_then(|t| t.split_once('}').map(|(n, _)| n.to_string()))
        .unwrap_or_default();
    tree.nodes[0] = None;
    Ok(ParseResult { tree, ns })
}

fn read_start(
    e: &BytesStart,
    scope: Option<&HashMap<String, String>>,
) -> (
    String,
    Vec<(String, String)>,
    Vec<(String, String)>,
) {
    let qname = e.name();
    let name = String::from_utf8_lossy(qname.as_ref());
    let mut attribs = Vec::new();
    let mut decls = Vec::new();
    for a in e.attributes().flatten() {
        let key = String::from_utf8_lossy(a.key.as_ref());
        let value = a.unescape_value().map(|v| v.into_owned()).unwrap_or_default();
        if let Some(pfx) = key.strip_prefix("xmlns:") {
            decls.push((pfx.to_string(), value));
            continue;
        }
        if key == "xmlns" {
            decls.push((String::new(), value));
            continue;
        }
        attribs.push((key.into_owned(), value));
    }
    let tag = resolve_tag(&name, scope, &decls);
    (tag, attribs, decls)
}

fn resolve_tag(
    name: &str,
    scope: Option<&HashMap<String, String>>,
    decls: &[(String, String)],
) -> String {
    let (prefix, local) = match name.split_once(':') {
        Some((p, l)) => (Some(p), l),
        None => (None, name),
    };
    let ns: Option<&str> = decls
        .iter()
        .find(|(p, _)| {
            if let Some(pfx) = prefix {
                p == pfx
            } else {
                p.is_empty()
            }
        })
        .map(|(_, ns)| ns.as_str())
        .or_else(|| scope.and_then(|s| s.get(prefix.unwrap_or("")).map(|v| v.as_str())));
    match ns {
        Some(ns) if !ns.is_empty() => {
            let mut out = String::with_capacity(ns.len() + 2 + local.len());
            out.push('{');
            out.push_str(ns);
            out.push('}');
            out.push_str(local);
            out
        }
        _ => local.to_string(),
    }
}

fn extract_prefixes(e: &BytesStart, default_ns: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if !default_ns.is_empty() {
        out.push((default_ns.to_string(), String::new()));
    }
    for a in e.attributes().flatten() {
        let key = String::from_utf8_lossy(a.key.as_ref());
        let value = a.unescape_value().map(|v| v.into_owned()).unwrap_or_default();
        if let Some(pfx) = key.strip_prefix("xmlns:")
            && !pfx.is_empty()
            && !value.is_empty()
        {
            out.push((value, pfx.to_string()));
        }
    }
    out
}

fn push_text(tree: &mut Tree, stack: &[NodeId], text: String) {
    if text.is_empty() {
        return;
    }
    let Some(&cur) = stack.last() else { return };
    let last_child = tree.nodes[cur].as_ref().unwrap().children.last().copied();
    match last_child {
        Some(lc) => {
            let tail = tree.nodes[lc].as_ref().unwrap().tail.clone();
            let new_tail = match tail {
                Some(existing) => existing + &text,
                None => text,
            };
            tree.nodes[lc].as_mut().unwrap().tail = Some(new_tail);
        }
        None => {
            let t = tree.nodes[cur].as_ref().unwrap().text.clone();
            let new_t = match t {
                Some(existing) => existing + &text,
                None => text,
            };
            tree.nodes[cur].as_mut().unwrap().text = Some(new_t);
        }
    }
}

fn decode_ref(s: &str) -> String {
    let decoded: Option<String> = match s {
        "lt" => Some("<".into()),
        "gt" => Some(">".into()),
        "amp" => Some("&".into()),
        "quot" => Some("\"".into()),
        "apos" => Some("'".into()),
        s if s.starts_with('#') => {
            let body = &s[1..];
            let code = if let Some(hex) = body.strip_prefix('x') {
                u32::from_str_radix(hex, 16)
            } else {
                body.parse::<u32>()
            };
            code.ok().and_then(char::from_u32).map(|c| c.to_string())
        }
        _ => None,
    };
    decoded.unwrap_or_else(|| format!("&{s};"))
}
