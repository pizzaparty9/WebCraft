//! Runtime DOM arena for the live canvas.
//!
//! The parser hands back a flat `NNode` list whose indices are only valid for
//! one parse. The canvas needs a tree it can walk while the pointer moves, so
//! each painted element gets a stable-at-runtime `NodeId` and the tree keeps
//! the attributes and the computed screen rectangle for every node.
//!
//! Selection and hit-testing deliberately use the arena index first. When a
//! frame is rebuilt after an edit, callers can fall back to the element's
//! explicit `id` or `class`, which survive re-parsing much better than an arena
//! slot does.

use std::collections::HashMap;

use eframe::egui;
use egui::{Pos2, Rect};

use crate::preview::HitBox;
use crate::{NodeId, hit_test};
use dw_engine::NNode;

/// One element in the runtime DOM. The arena owns the nodes, so children are
/// referenced by `NodeId` instead of pointers and no reference cycles exist.
#[derive(Clone, Debug)]
pub struct DomNode {
    pub id: NodeId,
    pub tag: String,
    pub attrs: HashMap<String, String>,
    /// Computed bounding rectangle in canvas/screen space.
    pub rect: egui::Rect,
    pub children: Vec<NodeId>,
    /// Index in the parser's flat `NNode` arena; useful for source edits.
    pub source: usize,
    /// Position in the renderer's paint list. Children are sorted by this so
    /// a hit test can test the last-painted (topmost) sibling first.
    pub paint: usize,
}

/// A `Vec`-backed arena. `NodeId(0)` is always the virtual document root, so a
/// hit test can start at one known place even when the page has several
/// top-level elements.
#[derive(Clone, Debug, Default)]
pub struct DomTree {
    nodes: Vec<DomNode>,
    roots: Vec<NodeId>,
    by_source: HashMap<usize, NodeId>,
    by_html_id: HashMap<String, NodeId>,
    by_class: HashMap<String, Vec<NodeId>>,
}

impl DomTree {
    pub fn new() -> Self {
        let mut tree = Self::default();
        tree.nodes.push(DomNode {
            id: NodeId(0),
            tag: "#document".to_string(),
            attrs: HashMap::new(),
            // The virtual root's rectangle is filled in once we know the page.
            rect: Rect::NOTHING,
            children: Vec::new(),
            source: usize::MAX,
            paint: 0,
        });
        tree
    }

    pub fn node(&self, id: NodeId) -> Option<&DomNode> {
        self.nodes.get(id.0)
    }

    pub fn node_mut(&mut self, id: NodeId) -> Option<&mut DomNode> {
        self.nodes.get_mut(id.0)
    }

    pub fn nodes(&self) -> &[DomNode] {
        &self.nodes
    }

    pub fn roots(&self) -> &[NodeId] {
        &self.roots
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.len() <= 1
    }

    fn push(
        &mut self,
        tag: &str,
        attrs: HashMap<String, String>,
        rect: Rect,
        source: usize,
        paint: usize,
    ) -> NodeId {
        let id = NodeId(self.nodes.len());
        self.nodes.push(DomNode {
            id,
            tag: tag.to_string(),
            attrs,
            rect,
            children: Vec::new(),
            source,
            paint,
        });
        id
    }

    fn add_child(&mut self, parent: NodeId, child: NodeId) {
        if let Some(p) = self.nodes.get_mut(parent.0) {
            if !p.children.contains(&child) {
                p.children.push(child);
            }
        }
    }

    /// Build the runtime tree from a parser arena and the boxes the renderer
    /// just painted. Elements without a box (display:none, clipped away) are
    /// skipped, and their visible children attach to the nearest visible
    /// ancestor so hit-testing still reaches them.
    pub fn build(nodes: &[NNode], boxes: &[HitBox]) -> Self {
        let mut tree = Self::new();
        let mut rects: HashMap<usize, Rect> = HashMap::new();
        let mut paint_order: HashMap<usize, usize> = HashMap::new();
        for (order, b) in boxes.iter().enumerate() {
            rects
                .entry(b.node)
                .and_modify(|r| *r = r.union(b.rect))
                .or_insert(b.rect);
            // A node can paint several fragments (inline text, list markers).
            // Its last fragment decides where it sits above its siblings.
            paint_order.insert(b.node, order);
        }

        let mut visible: HashMap<usize, NodeId> = HashMap::new();
        let mut bounds: Option<Rect> = None;

        // Document order keeps parents before children.
        for (source, node) in nodes.iter().enumerate() {
            if node.kind != 0 {
                continue;
            }
            let Some(rect) = rects.get(&source).copied() else {
                continue;
            };
            let attrs = node
                .attrs
                .iter()
                .map(|a| (a.name.to_ascii_lowercase(), a.value.clone()))
                .collect::<HashMap<_, _>>();
            let paint = paint_order.get(&source).copied().unwrap_or(source);
            let id = tree.push(&node.tag, attrs, rect, source, paint);
            tree.by_source.insert(source, id);
            if let Some(v) = tree
                .nodes
                .get(id.0)
                .and_then(|n| n.attrs.get("id"))
                .cloned()
            {
                if !v.trim().is_empty() {
                    tree.by_html_id.insert(v, id);
                }
            }
            if let Some(v) = tree
                .nodes
                .get(id.0)
                .and_then(|n| n.attrs.get("class"))
                .cloned()
            {
                for class in v.split_whitespace() {
                    tree.by_class.entry(class.to_string()).or_default().push(id);
                }
            }
            visible.insert(source, id);
            bounds = Some(match bounds {
                Some(b) => b.union(rect),
                None => rect,
            });
        }

        // Link every visible node to its nearest visible ancestor.
        for (source, id) in &visible {
            let mut parent = nodes.get(*source).map(|n| n.parent).unwrap_or(-1);
            let mut attached = false;
            let mut guard = 0;
            while parent >= 0 && guard < 512 {
                if let Some(pid) = visible.get(&(parent as usize)).copied() {
                    tree.add_child(pid, *id);
                    attached = true;
                    break;
                }
                parent = nodes.get(parent as usize).map(|n| n.parent).unwrap_or(-1);
                guard += 1;
            }
            if !attached {
                tree.roots.push(*id);
                tree.add_child(NodeId(0), *id);
            }
        }

        // `visible` is a HashMap, so links were added in arbitrary order. Put
        // every child list back into paint order; recursive hit-testing walks
        // it backwards, which makes the topmost overlapping layer win instead
        // of whichever sibling happened to be inserted first.
        for i in 0..tree.nodes.len() {
            let mut kids = tree.nodes[i].children.clone();
            kids.sort_by_key(|child| {
                let n = &tree.nodes[child.0];
                (n.paint, n.source, child.0)
            });
            tree.nodes[i].children = kids;
        }

        if let Some(root) = tree.nodes.get_mut(0) {
            root.rect = bounds.unwrap_or(Rect::EVERYTHING);
        }
        tree
    }

    /// Arena lookup first, then explicit `id`, then the first `class` match.
    /// This is the fallback path used when an old `NodeId` no longer exists
    /// after the document has been re-parsed.
    pub fn resolve(
        &self,
        source: Option<usize>,
        html_id: Option<&str>,
        class: Option<&str>,
    ) -> Option<NodeId> {
        let mut found = source.and_then(|s| self.by_source.get(&s).copied());
        if found.is_none() {
            found = html_id
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .and_then(|v| self.by_html_id.get(v).copied());
        }
        if found.is_none() {
            found = class
                .and_then(|v| v.split_whitespace().next())
                .and_then(|v| self.by_class.get(v).and_then(|v| v.first()).copied());
        }
        found
    }

    /// Resolve a parser node by its flat index, with id/class fallbacks drawn
    /// from that parser node when the arena slot moved.
    pub fn resolve_nnode(&self, nodes: &[NNode], source: usize) -> Option<NodeId> {
        let node = nodes.get(source);
        let html_id = node.and_then(|n| {
            n.attrs
                .iter()
                .find(|a| a.name.eq_ignore_ascii_case("id"))
                .map(|a| a.value.as_str())
        });
        let class = node.and_then(|n| {
            n.attrs
                .iter()
                .find(|a| a.name.eq_ignore_ascii_case("class"))
                .map(|a| a.value.as_str())
        });
        self.resolve(Some(source), html_id, class)
    }

    pub fn find_by_html_id(&self, id: &str) -> Option<NodeId> {
        self.by_html_id.get(id.trim()).copied()
    }

    pub fn find_by_class(&self, class: &str) -> Option<NodeId> {
        self.by_class
            .get(class.trim())
            .and_then(|items| items.first().copied())
    }

    pub fn find_by_source(&self, source: usize) -> Option<NodeId> {
        self.by_source.get(&source).copied()
    }

    /// Deepest element under a canvas position.
    pub fn hit(&self, pos: Pos2) -> Option<NodeId> {
        let root = self.nodes.first()?;
        if !root.rect.contains(pos) {
            return None;
        }
        hit_test(NodeId(0), self, pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::vec2;

    fn tree() -> DomTree {
        let mut tree = DomTree::new();
        let mut page = HashMap::new();
        page.insert("id".into(), "page".into());
        let root = tree.push(
            "body",
            HashMap::new(),
            Rect::from_min_size(Pos2::ZERO, vec2(300.0, 200.0)),
            1,
            1,
        );
        let card = tree.push(
            "div",
            page,
            Rect::from_min_size(Pos2::new(20.0, 20.0), vec2(200.0, 100.0)),
            2,
            2,
        );
        let title = tree.push(
            "h1",
            HashMap::new(),
            Rect::from_min_size(Pos2::new(30.0, 30.0), vec2(120.0, 40.0)),
            3,
            3,
        );
        tree.add_child(NodeId(0), root);
        tree.add_child(root, card);
        tree.add_child(card, title);
        tree.nodes[0].rect = Rect::from_min_size(Pos2::ZERO, vec2(300.0, 200.0));
        tree.roots.push(root);
        tree.by_source.insert(2, card);
        tree.by_html_id.insert("page".into(), card);
        tree
    }

    #[test]
    fn deepest_child_wins() {
        let t = tree();
        assert_eq!(t.hit(Pos2::new(35.0, 35.0)), Some(NodeId(3)));
        assert_eq!(t.hit(Pos2::new(100.0, 90.0)), Some(NodeId(2)));
        assert_eq!(t.hit(Pos2::new(280.0, 180.0)), Some(NodeId(1)));
        assert_eq!(t.hit(Pos2::new(500.0, 500.0)), None);
    }

    #[test]
    fn id_and_class_are_fallbacks() {
        let t = tree();
        assert_eq!(t.resolve(None, Some("page"), None), Some(NodeId(2)));
        assert_eq!(t.resolve(Some(99), Some("page"), None), Some(NodeId(2)));
        assert_eq!(t.find_by_html_id("page"), Some(NodeId(2)));
        assert_eq!(t.resolve(None, Some("missing"), None), None);
    }

    #[test]
    fn repeated_tags_get_distinct_ids_and_topmost_wins() {
        let mut tree = DomTree::new();
        let body = tree.push(
            "body",
            HashMap::new(),
            Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0)),
            10,
            1,
        );
        // Three <p> elements and two <div> wrappers share tag names, exactly
        // like the sample pages. Overlapping text blocks must not collide.
        let first = tree.push(
            "p",
            HashMap::new(),
            Rect::from_min_size(Pos2::new(10.0, 10.0), vec2(200.0, 80.0)),
            11,
            2,
        );
        let second = tree.push(
            "p",
            HashMap::new(),
            Rect::from_min_size(Pos2::new(10.0, 10.0), vec2(200.0, 80.0)),
            12,
            3,
        );
        let child = tree.push(
            "div",
            HashMap::new(),
            Rect::from_min_size(Pos2::new(30.0, 20.0), vec2(80.0, 40.0)),
            13,
            4,
        );
        let third = tree.push(
            "h3",
            HashMap::new(),
            Rect::from_min_size(Pos2::new(150.0, 10.0), vec2(150.0, 80.0)),
            14,
            5,
        );
        tree.add_child(NodeId(0), body);
        tree.add_child(body, first);
        tree.add_child(body, second);
        tree.add_child(second, child);
        tree.add_child(body, third);
        tree.nodes[0].rect = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0));

        // The last-painted overlapping <h3> is on top where it covers the
        // earlier <p> blocks.
        assert_eq!(tree.hit(Pos2::new(200.0, 30.0)), Some(third));
        // Elsewhere the deepest child of the later <p> wins, proving the hit
        // is by arena id rather than by tag name.
        assert_eq!(tree.hit(Pos2::new(50.0, 30.0)), Some(child));
        assert_eq!(tree.hit(Pos2::new(50.0, 70.0)), Some(second));
        assert_eq!(tree.hit(Pos2::new(300.0, 200.0)), Some(body));
    }
}
