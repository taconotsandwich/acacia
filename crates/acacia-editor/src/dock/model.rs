//! The dock layout tree and its mutators.
//!
//! The layout is a recursive tree of [`DockNode`]s: a `Split` divides its area
//! among weighted children (along one axis), and a `Leaf` is a tab stack of
//! panels. The tree is the single source of truth for "what is docked where";
//! [`super::solve`] turns it into pixel rectangles for the frontend, and
//! the frontend bindings thread commands back in.
//!
//! Nodes are addressed by **path** (a list of child indices from the root). The
//! frontend never sees paths — it sees flat, solve-order indices and resolves
//! them back to paths through the table [`super::solve`] produces. Mutators here
//! are pure and panel-id based where possible, so they are unit-testable with no
//! frontend or GPU in the loop.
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
            children: children.into_iter().map(|node| DockChild { weight, node }).collect(),
        }
    }
}

/// Fraction bounds applied to the two children on either side of a splitter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplitBounds {
    pub min_before: f32,
    pub min_after: f32,
    pub max_before: Option<f32>,
    pub max_after: Option<f32>,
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
        if let Some(DockNode::Leaf { tabs, selected }) = self.node_at_mut(path)
            && index < tabs.len()
        {
            *selected = index;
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
    /// pair's combined weight constant and clamping both sides to their minimum
    /// and maximum fractions. Absolute (not incremental) so it tracks the
    /// cursor without drift as the handle re-solves under it.
    pub fn set_split_boundary(&mut self, split_path: &[usize], gutter: usize, fraction: f32, bounds: SplitBounds) {
        if let Some(DockNode::Split { children, .. }) = self.node_at_mut(split_path) {
            if gutter + 1 >= children.len() {
                return;
            }
            let total: f32 = children.iter().map(|c| c.weight).sum::<f32>().max(f32::EPSILON);
            let cum_before: f32 = children[..gutter].iter().map(|c| c.weight).sum();
            let pair = children[gutter].weight + children[gutter + 1].weight;
            let raw_min_before = bounds.min_before.max(0.0) * total;
            let raw_min_after = bounds.min_after.max(0.0) * total;
            let (min_before, min_after) =
                if raw_min_before + raw_min_after > pair && raw_min_before + raw_min_after > f32::EPSILON {
                    let scale = pair / (raw_min_before + raw_min_after);
                    (raw_min_before * scale, raw_min_after * scale)
                } else {
                    (raw_min_before, raw_min_after)
                };
            let mut low = min_before;
            let mut high = (pair - min_after).max(min_before);
            if let Some(max_after) = bounds.max_after.filter(|value| value.is_finite() && *value > 0.0) {
                let min_from_after_max = (pair - max_after * total).max(0.0);
                if min_from_after_max <= high {
                    low = low.max(min_from_after_max);
                }
            }
            if let Some(max_before) = bounds.max_before.filter(|value| value.is_finite() && *value > 0.0) {
                let max_from_before_max = (max_before * total).min(pair);
                if max_from_before_max >= low {
                    high = high.min(max_from_before_max);
                }
            }
            let desired_a = fraction * total - cum_before;
            let new_a = desired_a.clamp(low, high.max(low));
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
        if position == DropPosition::Center
            && let Some((home, _)) = self.find_panel(panel)
            && home == target_path
            && let Some(DockNode::Leaf { tabs, .. }) = self.node_at(target_path)
            && tabs.len() == 1
        {
            return;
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
    /// or the frontend's region-based panel-opening heuristic.
    pub fn move_panel_to_index(&mut self, panel: &str, target_path: &[usize], tab_index: usize) -> bool {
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
            DockNode::Split { orientation, children } if *orientation == desired => {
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
        let Some(DockNode::Split { orientation, children }) = self.node_at_mut(parent_path) else {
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
    vec![DockChild { weight: 0.5, node: a }, DockChild { weight: 0.5, node: b }]
}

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
        DockNode::Split { orientation, children } => {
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
                        let total: f32 = grandchildren.iter().map(|g| g.weight).sum::<f32>().max(f32::EPSILON);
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
pub(super) fn renormalize(children: &mut [DockChild]) {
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
#[path = "../tests/dock/model/mod.rs"]
mod tests;
