use super::model::{NodeId, Tree};
use std::collections::HashMap;

fn default_registry() -> HashMap<&'static str, &'static str> {
    let mut m = HashMap::new();
    m.insert("http://www.w3.org/XML/1998/namespace", "xml");
    m.insert("http://www.w3.org/1999/xhtml", "html");
    m.insert("http://www.w3.org/1999/02/22-rdf-syntax-ns#", "rdf");
    m.insert("http://schemas.xmlsoap.org/wsdl/", "wsdl");
    m.insert("http://www.w3.org/2001/XMLSchema", "xs");
    m.insert("http://www.w3.org/2001/XMLSchema-instance", "xsi");
    m.insert("http://purl.org/dc/elements/1.1/", "dc");
    m
}

pub fn to_string(tree: &Tree) -> String {
    let registry = default_registry();
    let root_tag = tree.nodes[tree.root].as_ref().unwrap().tag.clone();
    let root_ns = root_tag
        .strip_prefix('{')
        .and_then(|t| t.split_once('}').map(|(n, _)| n.to_string()))
        .unwrap_or_default();

    let mut order: Vec<String> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for id in std::iter::once(tree.root).chain(tree.descendants(tree.root)) {
        let tag = &tree.nodes[id].as_ref().unwrap().tag;
        if let Some(ns) = tag.strip_prefix('{').and_then(|t| t.split_once('}').map(|(n, _)| n))
            && !ns.is_empty()
            && seen.insert(ns.to_string())
        {
            order.push(ns.to_string());
        }
    }

    let mut prefix_of: HashMap<String, String> = HashMap::new();
    let mut order_assign: Vec<(String, String)> = Vec::new();
    prefix_of.insert(root_ns.clone(), String::new());
    if !root_ns.is_empty() {
        order_assign.push((root_ns.clone(), String::new()));
    }
    let mut counter = 1usize;
    for ns in &order {
        if ns == &root_ns {
            continue;
        }
        if let Some(p) = registry.get(ns.as_str()) {
            prefix_of.insert(ns.clone(), p.to_string());
            order_assign.push((ns.clone(), p.to_string()));
        } else {
            let p = format!("ns{counter}");
            counter += 1;
            prefix_of.insert(ns.clone(), p.clone());
            order_assign.push((ns.clone(), p));
        }
    }

    let mut out = String::new();
    out.push_str("<?xml version='1.0' encoding='utf-8'?>\n");
    write_element(tree, tree.root, &prefix_of, &order_assign, &mut out);
    out
}

fn write_element(
    tree: &Tree,
    id: NodeId,
    prefix_of: &HashMap<String, String>,
    order_assign: &[(String, String)],
    out: &mut String,
) {
    let el = tree.nodes[id].as_ref().unwrap();
    let is_root = id == tree.root;
    let tag = prefixed_tag(&el.tag, prefix_of);
    out.push('<');
    out.push_str(&tag);
    if is_root {
        write_ns_decls(order_assign, out);
    }
    for (k, v) in &el.attrib {
        out.push(' ');
        out.push_str(k);
        out.push('=');
        out.push('"');
        escape_attr(v, out);
        out.push('"');
    }
    if el.children.is_empty() && el.text.is_none() {
        out.push_str(" />");
    } else {
        out.push('>');
        if let Some(t) = &el.text {
            escape_text(t, out);
        }
        for c in &el.children {
            write_element(tree, *c, prefix_of, order_assign, out);
        }
        out.push_str("</");
        out.push_str(&tag);
        out.push('>');
    }
    if let Some(tail) = &el.tail {
        escape_text(tail, out);
    }
}

fn prefixed_tag(tag: &str, prefix_of: &HashMap<String, String>) -> String {
    let (ns, local) = match tag.strip_prefix('{').and_then(|t| t.split_once('}')) {
        Some((ns, local)) => (ns, local),
        None => return tag.to_string(),
    };
    if ns.is_empty() {
        return local.to_string();
    }
    match prefix_of.get(ns) {
        Some(p) if p.is_empty() => local.to_string(),
        Some(p) => format!("{p}:{local}"),
        None => local.to_string(),
    }
}

fn write_ns_decls(order_assign: &[(String, String)], out: &mut String) {
    for (ns, pfx) in order_assign {
        out.push_str(" xmlns");
        if !pfx.is_empty() {
            out.push(':');
            out.push_str(pfx);
        }
        out.push('=');
        out.push('"');
        escape_attr(ns, out);
        out.push('"');
    }
}

fn escape_text(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
}

fn escape_attr(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' => out.push_str("&#9;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            _ => out.push(c),
        }
    }
}
