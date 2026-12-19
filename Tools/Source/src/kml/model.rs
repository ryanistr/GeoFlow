use std::collections::HashMap;

pub type NodeId = usize;

#[derive(Debug, Clone)]
pub struct Element {
    pub tag: String,
    pub attrib: Vec<(String, String)>,
    pub text: Option<String>,
    pub tail: Option<String>,
    pub children: Vec<NodeId>,
    pub parent: Option<NodeId>,
}

impl Element {
    pub fn new(tag: impl Into<String>) -> Self {
        Element {
            tag: tag.into(),
            attrib: Vec::new(),
            text: None,
            tail: None,
            children: Vec::new(),
            parent: None,
        }
    }
}

pub struct Tree {
    pub nodes: Vec<Option<Element>>,
    pub free: Vec<NodeId>,
    pub root: NodeId,
    pub prefixes: Vec<(String, String)>,
}

impl Tree {
    pub fn new(root_tag: impl Into<String>) -> Self {
        Tree {
            nodes: vec![Some(Element::new(root_tag))],
            free: Vec::new(),
            root: 0,
            prefixes: Vec::new(),
        }
    }

    pub fn create(&mut self, tag: impl Into<String>) -> NodeId {
        if let Some(id) = self.free.pop() {
            self.nodes[id] = Some(Element::new(tag));
            id
        } else {
            self.nodes.push(Some(Element::new(tag)));
            self.nodes.len() - 1
        }
    }

    pub fn delete(&mut self, id: NodeId) {
        self.nodes[id] = None;
        self.free.push(id);
    }

    pub fn is_alive(&self, id: NodeId) -> bool {
        self.nodes[id].is_some()
    }

    pub fn detach(&mut self, id: NodeId) {
        let parent = self.nodes[id].as_ref().unwrap().parent;
        if let Some(p) = parent
            && let Some(pe) = self.nodes[p].as_mut()
        {
            pe.children.retain(|c| *c != id);
        }
        self.nodes[id].as_mut().unwrap().parent = None;
    }

    pub fn remove(&mut self, id: NodeId) {
        self.detach(id);
        let mut stack = vec![id];
        while let Some(cur) = stack.pop() {
            if let Some(el) = self.nodes[cur].as_ref() {
                stack.extend_from_slice(&el.children);
            }
            self.delete(cur);
        }
    }

    pub fn remove_batch(&mut self, ids: &[NodeId]) {
        if ids.is_empty() {
            return;
        }
        let n = self.nodes.len();
        let mut mark = vec![false; n];
        let mut parent_seen = vec![false; n];
        let mut parents = Vec::new();
        for &id in ids {
            if id >= n {
                continue;
            }
            if let Some(el) = self.nodes[id].as_ref() {
                mark[id] = true;
                if let Some(p) = el.parent
                    && p < n
                    && !parent_seen[p]
                {
                    parent_seen[p] = true;
                    parents.push(p);
                }
            }
        }
        for p in parents {
            if !mark[p]
                && let Some(pe) = self.nodes[p].as_mut()
            {
                pe.children.retain(|c| !mark[*c]);
            }
        }
        let mut stack = Vec::with_capacity(ids.len());
        for &id in ids {
            if id < n && self.nodes[id].is_some() {
                stack.push(id);
                while let Some(cur) = stack.pop() {
                    if let Some(el) = self.nodes[cur].as_ref() {
                        stack.extend_from_slice(&el.children);
                    }
                    self.delete(cur);
                }
            }
        }
    }

    pub fn append_child(&mut self, parent: NodeId, child: NodeId) {
        self.detach(child);
        self.nodes[child].as_mut().unwrap().parent = Some(parent);
        self.nodes[parent].as_mut().unwrap().children.push(child);
    }

    pub fn insert_child(&mut self, parent: NodeId, index: usize, child: NodeId) {
        self.detach(child);
        self.nodes[child].as_mut().unwrap().parent = Some(parent);
        let children = &mut self.nodes[parent].as_mut().unwrap().children;
        children.insert(index.min(children.len()), child);
    }

    pub fn append_multiple(&mut self, parent: NodeId, kids: &[NodeId]) {
        for c in kids {
            self.append_child(parent, *c);
        }
    }

    pub fn copy_subtree_from(&mut self, src: &Tree, src_id: NodeId) -> NodeId {
        let src_el = src.nodes[src_id].as_ref().expect("alive src node");
        let dst_id = self.create(src_el.tag.clone());
        {
            let dst_el = self.nodes[dst_id].as_mut().unwrap();
            dst_el.attrib = src_el.attrib.clone();
            dst_el.text = src_el.text.clone();
            dst_el.tail = src_el.tail.clone();
        }
        for &c in &src_el.children {
            let child_dst = self.copy_subtree_from(src, c);
            self.append_child(dst_id, child_dst);
        }
        dst_id
    }

    pub fn tag(&self, id: NodeId) -> &str {
        &self.nodes[id].as_ref().unwrap().tag
    }

    pub fn get(&self, id: NodeId, name: &str) -> Option<&str> {
        self.nodes[id]
            .as_ref()
            .unwrap()
            .attrib
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn set(&mut self, id: NodeId, name: &str, value: impl Into<String>) {
        let value = value.into();
        let el = self.nodes[id].as_mut().unwrap();
        for (k, v) in el.attrib.iter_mut() {
            if k == name {
                *v = value;
                return;
            }
        }
        el.attrib.push((name.to_string(), value));
    }

    pub fn unset(&mut self, id: NodeId, name: &str) {
        self.nodes[id]
            .as_mut()
            .unwrap()
            .attrib
            .retain(|(k, _)| k != name);
    }

    pub fn text(&self, id: NodeId) -> Option<&str> {
        self.nodes[id].as_ref().unwrap().text.as_deref()
    }

    pub fn set_text(&mut self, id: NodeId, t: Option<String>) {
        self.nodes[id].as_mut().unwrap().text = t;
    }

    pub fn tail(&self, id: NodeId) -> Option<&str> {
        self.nodes[id].as_ref().unwrap().tail.as_deref()
    }

    pub fn set_tail(&mut self, id: NodeId, t: Option<String>) {
        self.nodes[id].as_mut().unwrap().tail = t;
    }

    pub fn children(&self, id: NodeId) -> Vec<NodeId> {
        self.nodes[id].as_ref().unwrap().children.clone()
    }

    pub fn children_len(&self, id: NodeId) -> usize {
        self.nodes[id].as_ref().unwrap().children.len()
    }

    pub fn parent_of(&self, id: NodeId) -> Option<NodeId> {
        self.nodes[id].as_ref().unwrap().parent
    }

    pub fn ancestors(&self, id: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut cur = self.parent_of(id);
        while let Some(p) = cur {
            out.push(p);
            cur = self.parent_of(p);
        }
        out
    }

    pub fn parent_map(&self) -> HashMap<NodeId, NodeId> {
        let mut map = HashMap::new();
        for (id, slot) in self.nodes.iter().enumerate() {
            if let Some(el) = slot {
                for c in &el.children {
                    map.insert(*c, id);
                }
            }
        }
        map
    }

    pub fn descendants(&self, id: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut stack: Vec<NodeId> = self.nodes[id]
            .as_ref()
            .unwrap()
            .children
            .iter()
            .copied()
            .rev()
            .collect();
        while let Some(cur) = stack.pop() {
            out.push(cur);
            if let Some(el) = self.nodes[cur].as_ref() {
                for c in el.children.iter().rev() {
                    stack.push(*c);
                }
            }
        }
        out
    }

    fn local_name(tag: &str) -> &str {
        match tag.rsplit_once('}') {
            Some((_, local)) => local,
            None => tag,
        }
    }

    fn is_style_subtag(local: &str) -> bool {
        matches!(
            local,
            "Style"
                | "StyleMap"
                | "IconStyle"
                | "LineStyle"
                | "PolyStyle"
                | "LabelStyle"
                | "BalloonStyle"
                | "ListStyle"
                | "Pair"
                | "Icon"
                | "href"
                | "color"
                | "scale"
                | "width"
                | "fill"
                | "outline"
                | "key"
                | "styleUrl"
                | "hotSpot"
                | "colorMode"
                | "bgColor"
                | "textColor"
                | "text"
                | "displayMode"
                | "listItemType"
                | "maxSnippetLines"
                | "ItemIcon"
                | "state"
        )
    }

    fn skips_container_children(tag: &str) -> bool {
        matches!(
            Self::local_name(tag),
            "Style" | "StyleMap" | "Placemark" | "ExtendedData" | "Point" | "LineString" | "Polygon"
        )
    }

    fn is_style_container(tag: &str) -> bool {
        matches!(Self::local_name(tag), "Style" | "StyleMap")
    }

    pub fn findall(&self, tag: &str) -> Vec<NodeId> {
        self.findall_from(self.root, tag)
    }

    pub fn findall_from(&self, id: NodeId, tag: &str) -> Vec<NodeId> {
        let target_local = Self::local_name(tag);
        let skip_non_containers = matches!(target_local, "Placemark" | "Folder");
        let skip_styles = !Self::is_style_subtag(target_local);
        let mut out = Vec::new();
        let mut stack: Vec<NodeId> = self.nodes[id]
            .as_ref()
            .unwrap()
            .children
            .iter()
            .copied()
            .rev()
            .collect();
        while let Some(cur) = stack.pop() {
            let Some(el) = self.nodes[cur].as_ref() else {
                continue;
            };
            if el.tag == tag {
                out.push(cur);
            }
            if skip_non_containers {
                if Self::skips_container_children(&el.tag) {
                    continue;
                }
            } else if skip_styles && Self::is_style_container(&el.tag) {
                continue;
            }
            for c in el.children.iter().rev() {
                stack.push(*c);
            }
        }
        out
    }

    pub fn find_first_from(&self, id: NodeId, tag: &str) -> Option<NodeId> {
        let target_local = Self::local_name(tag);
        let skip_non_containers = matches!(target_local, "Placemark" | "Folder");
        let skip_styles = !Self::is_style_subtag(target_local);
        let mut stack: Vec<NodeId> = self.nodes[id]
            .as_ref()
            .unwrap()
            .children
            .iter()
            .copied()
            .rev()
            .collect();
        while let Some(cur) = stack.pop() {
            let Some(el) = self.nodes[cur].as_ref() else {
                continue;
            };
            if el.tag == tag {
                return Some(cur);
            }
            if skip_non_containers {
                if Self::skips_container_children(&el.tag) {
                    continue;
                }
            } else if skip_styles && Self::is_style_container(&el.tag) {
                continue;
            }
            for c in el.children.iter().rev() {
                stack.push(*c);
            }
        }
        None
    }

    pub fn child(&self, id: NodeId, tag: &str) -> Option<NodeId> {
        self.nodes[id]
            .as_ref()
            .unwrap()
            .children
            .iter()
            .copied()
            .find(|c| self.nodes[*c].as_ref().unwrap().tag == tag)
    }

    pub fn find_path(&self, path: &str) -> Option<NodeId> {
        self.find_path_from(self.root, path)
    }

    pub fn find_path_from(&self, id: NodeId, path: &str) -> Option<NodeId> {
        if let Some(rest) = path.strip_prefix(".//") {
            let mut parts = rest.split('/');
            let first = parts.next()?;
            let mut candidates = self.findall_from(id, first);
            for part in parts {
                candidates = candidates
                    .into_iter()
                    .flat_map(|c| self.nodes[c].as_ref().unwrap().children.clone())
                    .filter(|c| self.nodes[*c].as_ref().unwrap().tag == part)
                    .collect();
            }
            return candidates.into_iter().next();
        }
        let mut node = Some(id);
        for part in path.split('/') {
            node = node.and_then(|n| self.child(n, part));
        }
        node
    }

    pub fn iter_tag(&self, tag: &str) -> Vec<NodeId> {
        let root = self.root;
        let mut out = Vec::new();
        if self.nodes[root].as_ref().unwrap().tag == tag {
            out.push(root);
        }
        out.extend(self.findall(tag));
        out
    }

    pub fn count_nodes(&self) -> usize {
        self.nodes.iter().filter(|s| s.is_some()).count()
    }

    pub fn deep_copy(&mut self, id: NodeId) -> NodeId {
        let new_root = self.create(self.nodes[id].as_ref().unwrap().tag.clone());
        let mut work: Vec<(NodeId, NodeId)> = vec![(id, new_root)];
        while let Some((src, dst)) = work.pop() {
            let el = self.nodes[src].as_ref().unwrap();
            let attrib = el.attrib.clone();
            let text = el.text.clone();
            let tail = el.tail.clone();
            let kids = el.children.clone();
            {
                let d = self.nodes[dst].as_mut().unwrap();
                d.attrib = attrib;
                d.text = text;
                d.tail = tail;
            }
            for c in kids {
                let tag = self.nodes[c].as_ref().unwrap().tag.clone();
                let nc = self.create(tag);
                self.append_child(dst, nc);
                work.push((c, nc));
            }
        }
        new_root
    }
}

impl std::ops::Index<NodeId> for Tree {
    type Output = Element;
    fn index(&self, id: NodeId) -> &Element {
        self.nodes[id].as_ref().expect("alive node")
    }
}
