//! The dock layout tree and its mutators.
//!
//! The layout is a recursive tree of [`DockNode`]s: a `Split` divides its area
//! among weighted children (along one axis), and a `Leaf` is a tab stack of
//! panels. The tree is the single source of truth for "what is docked where";
//! [`super::solve`] turns it into pixel rectangles for Slint, and
//! [`super::bind`] threads commands back in.
//!
//! Nodes are addressed by **path** (a list of child indices from the root). The
//! Slint side never sees paths — it sees flat, solve-order indices and resolves
//! them back to paths through the table [`super::solve`] produces. Mutators here
//! are pure and panel-id based where possible, so they are unit-testable with no
//! Slint or GPU in the loop.
//!
//! Invariant upheld by every mutator: **a panel id is mounted in at most one
//! leaf.** Anything that mounts a panel first detaches it from its old home.
//!
//! [`DockNode`] derives serde so [`super::persist`] can round-trip the tree to
//! `dock_layout.toml`. The enum uses an internal `kind` tag, which TOML
//! serializes cleanly for the two struct variants.

use serde::{Deserialize, Serialize};

/// Split axis. `Horizontal` lays children left-to-right (gutters run vertically);
/// `Vertical` lays children top-to-bottom (gutters run horizontally).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Orientation {
    Horizontal,
    Vertical,
}

/// Which edge of a target leaf a drop landed on, or its center.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    fn orientation(self) -> Orientation {
        match self {
            Side::Left | Side::Right => Orientation::Horizontal,
            Side::Top | Side::Bottom => Orientation::Vertical,
        }
    }

    /// True when the new sibling should be inserted before the target.
    fn before(self) -> bool {
        matches!(self, Side::Left | Side::Top)
    }
}

/// Where a moved/opened panel should land relative to a target leaf.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DropPosition {
    /// Add as a tab in the target leaf.
    Center,
    /// Split the target leaf, placing the panel on the given side.
    Edge(Side),
}

/// Classify a normalized drop point (`nx`, `ny` in 0..1 within a leaf's body)
/// into a center hit (add as a tab) or an edge hit (split on that side). The
/// inner half is the center zone; each outer quarter maps to its edge.
pub fn drop_zone(nx: f32, ny: f32) -> DropPosition {
    const EDGE: f32 = 0.25;
    let left = nx;
    let right = 1.0 - nx;
    let top = ny;
    let bottom = 1.0 - ny;
    let nearest = left.min(right).min(top).min(bottom);
    if nearest >= EDGE {
        DropPosition::Center
    } else if nearest == left {
        DropPosition::Edge(Side::Left)
    } else if nearest == right {
        DropPosition::Edge(Side::Right)
    } else if nearest == top {
        DropPosition::Edge(Side::Top)
    } else {
        DropPosition::Edge(Side::Bottom)
    }
}

/// One weighted child of a `Split`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DockChild {
    pub weight: f32,
    pub node: DockNode,
}

/// A node in the dock tree: either an internal split or a leaf tab stack.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum DockNode {
    Split {
        orientation: Orientation,
        children: Vec<DockChild>,
    },
    Leaf {
        tabs: Vec<String>,
        selected: usize,
    },
}

impl DockNode {
    /// A leaf holding a single panel.
    pub fn leaf(panel: impl Into<String>) -> DockNode {
        DockNode::Leaf {
            tabs: vec![panel.into()],
            selected: 0,
        }
    }

    /// A leaf holding the given panels (selected = first).
    pub fn leaf_tabs(tabs: Vec<String>) -> DockNode {
        DockNode::Leaf { tabs, selected: 0 }
    }

    /// An empty leaf (renders as a "drop here" placeholder).
    pub fn empty() -> DockNode {
        DockNode::Leaf {
            tabs: Vec::new(),
            selected: 0,
        }
    }

    /// A split with equally-weighted children. A convenience constructor used by
    /// tests; the registry builds the default tree with explicit weights.
    #[allow(dead_code)]
    pub fn split(orientation: Orientation, children: Vec<DockNode>) -> DockNode {
        let weight = if children.is_empty() {
            1.0
        } else {
            1.0 / children.len() as f32
        };
        DockNode::Split {
            orientation,
            children: children
                .into_iter()
                .map(|node| DockChild { weight, node })
                .collect(),
        }
    }
}

/// The dock layout: a tree rooted at a single node plus convenience operations.
#[derive(Clone, Debug, PartialEq)]
pub struct DockTree {
    pub root: DockNode,
}

impl DockTree {
    pub fn new(root: DockNode) -> DockTree {
        DockTree { root }
    }

    /// Borrow the node at `path` (a list of child indices from the root).
    pub fn node_at(&self, path: &[usize]) -> Option<&DockNode> {
        let mut node = &self.root;
        for &index in path {
            match node {
                DockNode::Split { children, .. } => node = &children.get(index)?.node,
                DockNode::Leaf { .. } => return None,
            }
        }
        Some(node)
    }

    fn node_at_mut(&mut self, path: &[usize]) -> Option<&mut DockNode> {
        let mut node = &mut self.root;
        for &index in path {
            match node {
                DockNode::Split { children, .. } => node = &mut children.get_mut(index)?.node,
                DockNode::Leaf { .. } => return None,
            }
        }
        Some(node)
    }

    /// Every panel id currently mounted, in tree order.
    #[cfg(test)]
    pub fn mounted_panels(&self) -> Vec<String> {
        let mut out = Vec::new();
        collect_panels(&self.root, &mut out);
        out
    }

    pub fn is_mounted(&self, panel: &str) -> bool {
        self.find_panel(panel).is_some()
    }

    pub fn is_selected(&self, panel: &str) -> bool {
        let Some((path, tab_index)) = self.find_panel(panel) else {
            return false;
        };
        matches!(
            self.node_at(&path),
            Some(DockNode::Leaf { selected, .. }) if *selected == tab_index
        )
    }

    /// Path to the leaf holding `panel`, plus its tab index within that leaf.
    pub fn find_panel(&self, panel: &str) -> Option<(Vec<usize>, usize)> {
        let mut path = Vec::new();
        find_panel(&self.root, panel, &mut path)
    }

    /// Paths to every leaf, in tree order.
    pub fn leaf_paths(&self) -> Vec<Vec<usize>> {
        let mut out = Vec::new();
        let mut path = Vec::new();
        collect_leaf_paths(&self.root, &mut path, &mut out);
        out
    }

    /// Select tab `index` in the leaf at `path`. No-op on a bad path/index.
    pub fn select_tab(&mut self, path: &[usize], index: usize) {
        if let Some(DockNode::Leaf { tabs, selected }) = self.node_at_mut(path) {
            if index < tabs.len() {
                *selected = index;
            }
        }
    }

    /// Select the leaf tab containing `panel`. Returns false when the panel is
    /// not mounted in the dock tree.
    pub fn select_panel(&mut self, panel: &str) -> bool {
        let Some((path, tab_index)) = self.find_panel(panel) else {
            return false;
        };
        self.select_tab(&path, tab_index);
        true
    }

    /// Move the boundary between children `gutter` and `gutter + 1` of the split
    /// at `split_path` to `fraction` (0..1 of the split's extent), keeping the
    /// pair's combined weight constant and never shrinking either side below its
    /// side-specific minimum fraction. Absolute (not incremental) so it tracks
    /// the cursor without drift as the handle re-solves under it.
    pub fn set_split_boundary(
        &mut self,
        split_path: &[usize],
        gutter: usize,
        fraction: f32,
        min_before_fraction: f32,
        min_after_fraction: f32,
    ) {
        if let Some(DockNode::Split { children, .. }) = self.node_at_mut(split_path) {
            if gutter + 1 >= children.len() {
                return;
            }
            let total: f32 = children
                .iter()
                .map(|c| c.weight)
                .sum::<f32>()
                .max(f32::EPSILON);
            let cum_before: f32 = children[..gutter].iter().map(|c| c.weight).sum();
            let pair = children[gutter].weight + children[gutter + 1].weight;
            let min_before = min_before_fraction * total;
            let min_after = min_after_fraction * total;
            let desired_a = fraction * total - cum_before;
            let new_a = desired_a.clamp(min_before, (pair - min_after).max(min_before));
            children[gutter].weight = new_a;
            children[gutter + 1].weight = pair - new_a;
        }
    }

    /// Detach a panel from wherever it is mounted, leaving a possibly-empty leaf
    /// behind (cleaned up by [`DockTree::normalize`]). Returns true if found.
    pub fn detach_panel(&mut self, panel: &str) -> bool {
        detach_panel(&mut self.root, panel)
    }

    /// Close (remove) a panel and tidy the tree.
    pub fn close_panel(&mut self, panel: &str) {
        if self.detach_panel(panel) {
            self.normalize();
        }
    }

    /// Move `panel` onto the target leaf at `target_path`, either as a new tab
    /// (`Center`) or by splitting the target (`Edge`). Detaches the panel from
    /// its current home first, then normalizes. A no-op when the move would not
    /// change anything (dropping a panel's only tab back onto its own leaf).
    pub fn move_panel(&mut self, panel: &str, target_path: &[usize], position: DropPosition) {
        // Center-dropping a panel onto the leaf that already holds it (and only
        // it) is a no-op; guard so we do not churn the tree pointlessly.
        if position == DropPosition::Center {
            if let Some((home, _)) = self.find_panel(panel) {
                if home == target_path {
                    if let Some(DockNode::Leaf { tabs, .. }) = self.node_at(target_path) {
                        if tabs.len() == 1 {
                            return;
                        }
                    }
                }
            }
        }

        self.detach_panel(panel);

        // The target path is still valid: detach only emptied a leaf's tab list,
        // it never removed a node (normalize does that, and we have not run it).
        match position {
            DropPosition::Center => {
                if let Some(DockNode::Leaf { tabs, selected }) = self.node_at_mut(target_path) {
                    tabs.push(panel.to_string());
                    *selected = tabs.len() - 1;
                }
            }
            DropPosition::Edge(side) => self.split_leaf(target_path, panel, side),
        }

        self.normalize();
    }

    /// Re-mount `panel` as a tab of the leaf at `target_path`, inserted at
    /// `tab_index` (clamped to the leaf's current tab count) instead of always
    /// appended. Used to restore a floated panel to its original tab position on
    /// redock (finding E26); `move_panel`'s `Center` branch always `push`es,
    /// which is right for a fresh drag-drop (no prior position to honor) but
    /// wrong for this restore. Returns `false` (no-op) when `target_path` no
    /// longer resolves to a leaf -- the caller falls back to [`DockTree::move_panel`]
    /// or the region-based [`super::bind::DockState::open_panel`] heuristic.
    pub fn move_panel_to_index(
        &mut self,
        panel: &str,
        target_path: &[usize],
        tab_index: usize,
    ) -> bool {
        if !matches!(self.node_at(target_path), Some(DockNode::Leaf { .. })) {
            return false;
        }
        self.detach_panel(panel);
        let Some(DockNode::Leaf { tabs, selected }) = self.node_at_mut(target_path) else {
            return false;
        };
        let index = tab_index.min(tabs.len());
        tabs.insert(index, panel.to_string());
        *selected = index;
        self.normalize();
        true
    }

    /// Mount `panel` as a new root-edge region. Used when reopening/floating a
    /// panel whose home region disappeared after its last tab was removed.
    pub fn insert_panel_at_root_edge(&mut self, panel: &str, side: Side, weight: f32) {
        self.detach_panel(panel);

        let desired = side.orientation();
        let panel_child = DockChild {
            weight: weight.clamp(0.05, 0.8),
            node: DockNode::leaf(panel),
        };

        match &mut self.root {
            DockNode::Split {
                orientation,
                children,
            } if *orientation == desired => {
                let remaining = (1.0 - panel_child.weight).max(0.05);
                for child in children.iter_mut() {
                    child.weight *= remaining;
                }
                if side.before() {
                    children.insert(0, panel_child);
                } else {
                    children.push(panel_child);
                }
            }
            _ => {
                let old = std::mem::replace(&mut self.root, DockNode::empty());
                let old_child = DockChild {
                    weight: (1.0 - panel_child.weight).max(0.05),
                    node: old,
                };
                let children = if side.before() {
                    vec![panel_child, old_child]
                } else {
                    vec![old_child, panel_child]
                };
                self.root = DockNode::Split {
                    orientation: desired,
                    children,
                };
            }
        }

        self.normalize();
    }

    /// Split the leaf at `target_path`, inserting a new leaf carrying `panel` on
    /// the given side. Caller is expected to have detached `panel` already and to
    /// `normalize()` afterwards (`move_panel` does both).
    pub fn split_leaf(&mut self, target_path: &[usize], panel: &str, side: Side) {
        let desired = side.orientation();
        let new_leaf = DockNode::leaf(panel);

        if target_path.is_empty() {
            // Splitting the root: wrap it in a new split.
            let old = std::mem::replace(&mut self.root, DockNode::empty());
            let children = ordered_children(old, new_leaf, side.before());
            self.root = DockNode::Split {
                orientation: desired,
                children,
            };
            return;
        }

        let (&idx, parent_path) = target_path.split_last().expect("non-empty checked above");
        let Some(DockNode::Split {
            orientation,
            children,
        }) = self.node_at_mut(parent_path)
        else {
            return;
        };

        if *orientation == desired {
            // Same axis: insert the new leaf adjacent to the target, splitting the
            // target's weight between the two.
            let w = children[idx].weight * 0.5;
            children[idx].weight = w;
            let insert_at = if side.before() { idx } else { idx + 1 };
            children.insert(
                insert_at,
                DockChild {
                    weight: w,
                    node: new_leaf,
                },
            );
        } else {
            // Cross axis: replace the target child with a new split of [old, new].
            let slot = &mut children[idx];
            let old = std::mem::replace(&mut slot.node, DockNode::empty());
            slot.node = DockNode::Split {
                orientation: desired,
                children: ordered_children(old, new_leaf, side.before()),
            };
        }
    }

    /// Tidy the tree: drop empty leaves, collapse single-child splits, flatten
    /// nested same-orientation splits, clamp tab selections, and renormalize
    /// weights. Idempotent. An empty root becomes a single empty leaf.
    pub fn normalize(&mut self) {
        let root = std::mem::replace(&mut self.root, DockNode::empty());
        self.root = clean(root).unwrap_or_else(DockNode::empty);
    }
}

/// Build the two-child vector for a split, ordering old/new by `new_first`.
fn ordered_children(old: DockNode, new: DockNode, new_first: bool) -> Vec<DockChild> {
    let (a, b) = if new_first { (new, old) } else { (old, new) };
    vec![
        DockChild {
            weight: 0.5,
            node: a,
        },
        DockChild {
            weight: 0.5,
            node: b,
        },
    ]
}

#[cfg(test)]
fn collect_panels(node: &DockNode, out: &mut Vec<String>) {
    match node {
        DockNode::Leaf { tabs, .. } => out.extend(tabs.iter().cloned()),
        DockNode::Split { children, .. } => {
            for child in children {
                collect_panels(&child.node, out);
            }
        }
    }
}

fn find_panel(node: &DockNode, panel: &str, path: &mut Vec<usize>) -> Option<(Vec<usize>, usize)> {
    match node {
        DockNode::Leaf { tabs, .. } => tabs
            .iter()
            .position(|t| t == panel)
            .map(|tab_index| (path.clone(), tab_index)),
        DockNode::Split { children, .. } => {
            for (index, child) in children.iter().enumerate() {
                path.push(index);
                if let Some(found) = find_panel(&child.node, panel, path) {
                    return Some(found);
                }
                path.pop();
            }
            None
        }
    }
}

fn collect_leaf_paths(node: &DockNode, path: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
    match node {
        DockNode::Leaf { .. } => out.push(path.clone()),
        DockNode::Split { children, .. } => {
            for (index, child) in children.iter().enumerate() {
                path.push(index);
                collect_leaf_paths(&child.node, path, out);
                path.pop();
            }
        }
    }
}

fn detach_panel(node: &mut DockNode, panel: &str) -> bool {
    match node {
        DockNode::Leaf { tabs, selected } => {
            if let Some(pos) = tabs.iter().position(|t| t == panel) {
                tabs.remove(pos);
                if *selected >= tabs.len() {
                    *selected = tabs.len().saturating_sub(1);
                }
                true
            } else {
                false
            }
        }
        DockNode::Split { children, .. } => {
            for child in children.iter_mut() {
                if detach_panel(&mut child.node, panel) {
                    return true;
                }
            }
            false
        }
    }
}

/// Recursively tidy a node, returning `None` when the node should be removed
/// entirely (an empty leaf or a split with no surviving children).
fn clean(node: DockNode) -> Option<DockNode> {
    match node {
        DockNode::Leaf { tabs, selected } => {
            if tabs.is_empty() {
                None
            } else {
                let selected = selected.min(tabs.len() - 1);
                Some(DockNode::Leaf { tabs, selected })
            }
        }
        DockNode::Split {
            orientation,
            children,
        } => {
            // Clean children, dropping the removed ones.
            let cleaned: Vec<DockChild> = children
                .into_iter()
                .filter_map(|child| {
                    clean(child.node).map(|node| DockChild {
                        weight: child.weight.max(0.0),
                        node,
                    })
                })
                .collect();

            // Flatten any child split that shares this split's orientation.
            let mut merged: Vec<DockChild> = Vec::with_capacity(cleaned.len());
            for child in cleaned {
                match child.node {
                    DockNode::Split {
                        orientation: child_orientation,
                        children: grandchildren,
                    } if child_orientation == orientation => {
                        let total: f32 = grandchildren
                            .iter()
                            .map(|g| g.weight)
                            .sum::<f32>()
                            .max(f32::EPSILON);
                        for grandchild in grandchildren {
                            merged.push(DockChild {
                                weight: child.weight * grandchild.weight / total,
                                node: grandchild.node,
                            });
                        }
                    }
                    other => merged.push(DockChild {
                        weight: child.weight,
                        node: other,
                    }),
                }
            }

            match merged.len() {
                0 => None,
                // Collapse a single-child split: the child takes the split's slot
                // (its weight is carried by the wrapping DockChild in the parent).
                1 => Some(merged.into_iter().next().unwrap().node),
                _ => {
                    renormalize(&mut merged);
                    Some(DockNode::Split {
                        orientation,
                        children: merged,
                    })
                }
            }
        }
    }
}

/// Scale a split's child weights to sum to 1.0, falling back to equal shares
/// when every weight is non-positive.
fn renormalize(children: &mut [DockChild]) {
    let total: f32 = children.iter().map(|c| c.weight).sum();
    if total > f32::EPSILON {
        for child in children.iter_mut() {
            child.weight /= total;
        }
    } else {
        let equal = 1.0 / children.len() as f32;
        for child in children.iter_mut() {
            child.weight = equal;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(children: Vec<DockNode>) -> DockNode {
        DockNode::split(Orientation::Horizontal, children)
    }
    fn v(children: Vec<DockNode>) -> DockNode {
        DockNode::split(Orientation::Vertical, children)
    }

    /// The default-style tree: [World Hierarchy | (Viewport / Assets+Log) | Inspector].
    fn sample() -> DockTree {
        DockTree::new(h(vec![
            DockNode::leaf("world-hierarchy"),
            v(vec![
                DockNode::leaf("viewport"),
                DockNode::leaf_tabs(vec!["assets".into(), "log".into()]),
            ]),
            DockNode::leaf("inspector"),
        ]))
    }

    #[test]
    fn mounted_panels_lists_every_tab_in_order() {
        assert_eq!(
            sample().mounted_panels(),
            vec!["world-hierarchy", "viewport", "assets", "log", "inspector"]
        );
    }

    #[test]
    fn find_panel_returns_path_and_tab_index() {
        let tree = sample();
        assert_eq!(tree.find_panel("world-hierarchy"), Some((vec![0], 0)));
        assert_eq!(tree.find_panel("viewport"), Some((vec![1, 0], 0)));
        assert_eq!(tree.find_panel("log"), Some((vec![1, 1], 1)));
        assert_eq!(tree.find_panel("inspector"), Some((vec![2], 0)));
        assert_eq!(tree.find_panel("missing"), None);
    }

    #[test]
    fn is_selected_reflects_leaf_selected_tab() {
        let mut tree = sample();
        assert!(tree.is_selected("assets"));
        assert!(!tree.is_selected("log"));

        let (path, _) = tree.find_panel("log").unwrap();
        tree.select_tab(&path, 1);

        assert!(!tree.is_selected("assets"));
        assert!(tree.is_selected("log"));
        assert!(!tree.is_selected("missing"));
    }

    #[test]
    fn select_panel_selects_the_tab_containing_that_panel() {
        let mut tree = sample();
        assert!(tree.is_selected("assets"));

        assert!(tree.select_panel("log"));
        assert!(!tree.is_selected("assets"));
        assert!(tree.is_selected("log"));
        assert!(!tree.select_panel("missing"));
    }

    #[test]
    fn close_panel_collapses_emptied_leaf_and_its_parent() {
        let mut tree = sample();
        tree.close_panel("viewport");
        // The viewport leaf empties; its parent V-split now has one child
        // (assets/log) and collapses up into the root H-split, flattening to
        // [world hierarchy | assets+log | inspector].
        assert_eq!(
            tree.mounted_panels(),
            vec!["world-hierarchy", "assets", "log", "inspector"]
        );
        assert_eq!(tree.find_panel("assets"), Some((vec![1], 0)));
        match &tree.root {
            DockNode::Split { children, .. } => assert_eq!(children.len(), 3),
            _ => panic!("root should stay a split"),
        }
    }

    #[test]
    fn move_panel_center_appends_a_tab_and_detaches_old_home() {
        let mut tree = sample();
        // Move Inspector into the assets/log leaf as a tab.
        tree.move_panel("inspector", &[1, 1], DropPosition::Center);
        // Inspector's old leaf (root child 2) empties and collapses; root now has
        // two children: hierarchy and the V-split.
        assert_eq!(tree.find_panel("inspector"), Some((vec![1, 1], 2)));
        match &tree.root {
            DockNode::Split { children, .. } => assert_eq!(children.len(), 2),
            _ => panic!("root should stay a split"),
        }
    }

    #[test]
    fn move_panel_to_index_inserts_at_the_requested_slot_not_the_end() {
        let mut tree = sample();
        // The assets/log leaf holds ["assets", "log"]; inserting "scratch" at
        // index 1 must land it BETWEEN them, unlike move_panel's Center branch
        // which always appends (finding E26).
        assert!(tree.move_panel_to_index("scratch", &[1, 1], 1));
        match tree.node_at(&[1, 1]) {
            Some(DockNode::Leaf { tabs, selected }) => {
                assert_eq!(
                    tabs,
                    &vec![
                        "assets".to_string(),
                        "scratch".to_string(),
                        "log".to_string()
                    ]
                );
                assert_eq!(*selected, 1);
            }
            other => panic!("unexpected node: {other:?}"),
        }
    }

    #[test]
    fn move_panel_to_index_clamps_an_out_of_range_index_to_the_end() {
        let mut tree = sample();
        assert!(tree.move_panel_to_index("scratch", &[1, 1], 99));
        match tree.node_at(&[1, 1]) {
            Some(DockNode::Leaf { tabs, selected }) => {
                assert_eq!(tabs.last().map(String::as_str), Some("scratch"));
                assert_eq!(*selected, tabs.len() - 1);
            }
            other => panic!("unexpected node: {other:?}"),
        }
    }

    #[test]
    fn move_panel_to_index_is_a_noop_when_the_target_path_is_not_a_leaf() {
        let mut tree = sample();
        let before = tree.clone();
        // `[1]` is the vertical split node itself, not one of its leaf children.
        assert!(!tree.move_panel_to_index("scratch", &[1], 0));
        assert_eq!(tree, before);
    }

    #[test]
    fn move_panel_edge_splits_the_target_leaf() {
        let mut tree = DockTree::new(DockNode::leaf("viewport"));
        tree.move_panel("world-hierarchy", &[], DropPosition::Edge(Side::Left));
        // Root becomes a horizontal split with World Hierarchy before viewport.
        match &tree.root {
            DockNode::Split {
                orientation,
                children,
            } => {
                assert_eq!(*orientation, Orientation::Horizontal);
                assert_eq!(children.len(), 2);
            }
            _ => panic!("root should be a split"),
        }
        assert_eq!(tree.mounted_panels(), vec!["world-hierarchy", "viewport"]);
        assert_eq!(tree.find_panel("world-hierarchy"), Some((vec![0], 0)));
    }

    #[test]
    fn insert_panel_at_root_edge_recreates_side_region() {
        let mut tree = sample();
        tree.close_panel("inspector");

        tree.insert_panel_at_root_edge("inspector", Side::Right, 0.24);

        assert_eq!(tree.find_panel("inspector"), Some((vec![2], 0)));
        match &tree.root {
            DockNode::Split {
                orientation,
                children,
            } => {
                assert_eq!(*orientation, Orientation::Horizontal);
                assert_eq!(children.len(), 3);
            }
            _ => panic!("root should be a horizontal split"),
        }
    }

    #[test]
    fn edge_split_into_same_orientation_parent_inserts_sibling() {
        let mut tree = sample();
        // Split the hierarchy leaf on its right with a new panel; parent is the
        // horizontal root, so it inserts a sibling rather than nesting.
        tree.move_panel("scratch", &[0], DropPosition::Edge(Side::Right));
        match &tree.root {
            DockNode::Split { children, .. } => assert_eq!(children.len(), 4),
            _ => panic!("root should stay a split"),
        }
        assert_eq!(tree.find_panel("scratch"), Some((vec![1], 0)));
    }

    #[test]
    fn center_drop_onto_own_solo_leaf_is_noop() {
        let mut tree = sample();
        let before = tree.clone();
        tree.move_panel("world-hierarchy", &[0], DropPosition::Center);
        assert_eq!(tree, before);
    }

    #[test]
    fn normalize_flattens_nested_same_orientation_splits() {
        // A horizontal split whose middle child is another horizontal split.
        let mut tree = DockTree::new(h(vec![
            DockNode::leaf("a"),
            h(vec![DockNode::leaf("b"), DockNode::leaf("c")]),
            DockNode::leaf("d"),
        ]));
        tree.normalize();
        match &tree.root {
            DockNode::Split {
                orientation,
                children,
            } => {
                assert_eq!(*orientation, Orientation::Horizontal);
                assert_eq!(children.len(), 4, "nested same-axis split should flatten");
                let sum: f32 = children.iter().map(|c| c.weight).sum();
                assert!((sum - 1.0).abs() < 1e-5, "weights renormalize to 1.0");
            }
            _ => panic!("root should stay a split"),
        }
        assert_eq!(tree.mounted_panels(), vec!["a", "b", "c", "d"]);
    }

    #[test]
    fn normalize_keeps_cross_orientation_nesting() {
        let mut tree = DockTree::new(h(vec![
            DockNode::leaf("a"),
            v(vec![DockNode::leaf("b"), DockNode::leaf("c")]),
        ]));
        let expected = tree.clone();
        tree.normalize();
        // Already-normal: weights equal, no flattening across axes.
        assert_eq!(tree, expected);
    }

    #[test]
    fn empty_tree_normalizes_to_single_empty_leaf() {
        let mut tree = DockTree::new(DockNode::empty());
        tree.normalize();
        assert_eq!(tree.root, DockNode::empty());
        assert!(tree.mounted_panels().is_empty());
    }

    #[test]
    fn set_split_boundary_positions_the_boundary_and_conserves_total() {
        let mut tree = DockTree::new(h(vec![DockNode::leaf("a"), DockNode::leaf("b")]));
        tree.set_split_boundary(&[], 0, 0.7, 0.1, 0.1);
        match &tree.root {
            DockNode::Split { children, .. } => {
                assert!((children[0].weight - 0.7).abs() < 1e-5);
                assert!((children[1].weight - 0.3).abs() < 1e-5);
            }
            _ => panic!(),
        }
    }

    #[test]
    fn set_split_boundary_respects_min_fraction() {
        let mut tree = DockTree::new(h(vec![DockNode::leaf("a"), DockNode::leaf("b")]));
        // Try to drive the boundary all the way left, past the left child's min.
        tree.set_split_boundary(&[], 0, 0.0, 0.15, 0.15);
        match &tree.root {
            DockNode::Split { children, .. } => {
                assert!(
                    children[0].weight >= 0.15 - 1e-5,
                    "left child clamped to min"
                );
                assert!((children[0].weight + children[1].weight - 1.0).abs() < 1e-5);
            }
            _ => panic!(),
        }
    }

    #[test]
    fn set_split_boundary_works_on_a_middle_gutter() {
        let mut tree = DockTree::new(h(vec![
            DockNode::leaf("a"),
            DockNode::leaf("b"),
            DockNode::leaf("c"),
        ]));
        // Equal thirds; move the b|c boundary to 0.8 of the extent.
        tree.set_split_boundary(&[], 1, 0.8, 0.05, 0.05);
        match &tree.root {
            DockNode::Split { children, .. } => {
                // a unchanged (~1/3); b grows to fill up to 0.8, c gets the rest.
                assert!((children[0].weight - 1.0 / 3.0).abs() < 1e-5);
                let boundary = children[0].weight + children[1].weight;
                assert!((boundary - 0.8).abs() < 1e-5);
                let sum: f32 = children.iter().map(|c| c.weight).sum();
                assert!((sum - 1.0).abs() < 1e-5);
            }
            _ => panic!(),
        }
    }

    #[test]
    fn set_split_boundary_uses_side_specific_minimums() {
        let mut tree = DockTree::new(h(vec![
            DockNode::leaf("center"),
            DockNode::leaf("inspector"),
        ]));
        tree.set_split_boundary(&[], 0, 0.9, 0.4, 0.2);
        match &tree.root {
            DockNode::Split { children, .. } => {
                assert!(
                    (children[0].weight - 0.8).abs() < 1e-5,
                    "before side stops where the after side reaches its own min"
                );
                assert!(
                    (children[1].weight - 0.2).abs() < 1e-5,
                    "after side uses its smaller minimum, not the before side's"
                );
            }
            _ => panic!(),
        }
    }

    #[test]
    fn select_tab_updates_selection_within_bounds() {
        let mut tree = sample();
        tree.select_tab(&[1, 1], 1);
        match tree.node_at(&[1, 1]) {
            Some(DockNode::Leaf { selected, .. }) => assert_eq!(*selected, 1),
            _ => panic!(),
        }
        // Out-of-range index is ignored.
        tree.select_tab(&[1, 1], 9);
        match tree.node_at(&[1, 1]) {
            Some(DockNode::Leaf { selected, .. }) => assert_eq!(*selected, 1),
            _ => panic!(),
        }
    }

    #[test]
    fn panel_stays_mounted_in_exactly_one_leaf_after_moves() {
        let mut tree = sample();
        tree.move_panel("world-hierarchy", &[2], DropPosition::Center);
        let mounted = tree.mounted_panels();
        let count = mounted.iter().filter(|p| *p == "world-hierarchy").count();
        assert_eq!(count, 1, "a panel must never be mounted twice");
    }

    #[test]
    fn tree_round_trips_through_toml() {
        let tree = sample();
        let text = toml::to_string(&tree.root).expect("serialize");
        let root: DockNode = toml::from_str(&text).expect("deserialize");
        assert_eq!(
            DockTree::new(root),
            tree,
            "toml round-trip must be lossless"
        );
    }

    #[test]
    fn drop_zone_classifies_center_and_edges() {
        assert_eq!(drop_zone(0.5, 0.5), DropPosition::Center);
        assert_eq!(drop_zone(0.35, 0.4), DropPosition::Center); // inner half
        assert_eq!(drop_zone(0.05, 0.5), DropPosition::Edge(Side::Left));
        assert_eq!(drop_zone(0.95, 0.5), DropPosition::Edge(Side::Right));
        assert_eq!(drop_zone(0.5, 0.05), DropPosition::Edge(Side::Top));
        assert_eq!(drop_zone(0.5, 0.95), DropPosition::Edge(Side::Bottom));
        // A near-corner resolves to the single nearest edge.
        assert_eq!(drop_zone(0.1, 0.2), DropPosition::Edge(Side::Left));
    }
}
