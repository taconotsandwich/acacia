use alloc::vec::Vec;
use smallvec::SmallVec;

use super::tree::{ROOT, RegionTree};
use crate::space::Space;

/// Push every live element whose bounds `overlaps` accepts onto `out`,
/// skipping each node whose bounds it rejects.
///
/// `overlaps` must accept a node's bounds whenever it accepts the bounds of
/// anything inside them, as box, ball and frustum overlap all do.
pub(super) fn collect<'a, S: Space, T>(
    tree: &'a RegionTree<S, T>,
    overlaps: &impl Fn(&S::Bounds) -> bool,
    out: &mut Vec<&'a T>,
) {
    // The root may hold elements reaching past its own bounds, so it is never
    // skipped.
    visit(tree, ROOT, overlaps, out, true);
}

fn visit<'a, S: Space, T>(
    tree: &'a RegionTree<S, T>,
    node_idx: u32,
    overlaps: &impl Fn(&S::Bounds) -> bool,
    out: &mut Vec<&'a T>,
    is_root: bool,
) {
    let node = &tree.nodes[node_idx as usize];
    if !is_root && !overlaps(&node.bounds) {
        return;
    }
    for &slot_idx in &node.element_slots {
        let slot = &tree.slots[slot_idx as usize];
        if slot.alive
            && overlaps(&slot.bounds)
            && let Some(v) = slot.value.as_ref()
        {
            out.push(v);
        }
    }
    for child in node.children() {
        visit(tree, child, overlaps, out, false);
    }
}

/// The live element with the lowest `cost`, as its bounds, value and that
/// cost, among those whose cost is at most `max_cost`; the first one found
/// wins a tie. `None` from `cost` rules an element out.
///
/// `cost` must never be higher on a node's bounds than on the bounds of
/// anything inside them, as distance to a point and ray entry distance both
/// are, so a node that cannot beat the best so far is skipped.
pub(super) fn cheapest<'a, S: Space, T>(
    tree: &'a RegionTree<S, T>,
    cost: &impl Fn(&S::Bounds) -> Option<f32>,
    max_cost: f32,
) -> Option<(&'a S::Bounds, &'a T, f32)> {
    let mut best = None;
    // The root may hold elements reaching past its own bounds, so it is never
    // skipped.
    visit_cheapest(tree, ROOT, cost, max_cost, &mut best, true);
    best
}

fn visit_cheapest<'a, S: Space, T>(
    tree: &'a RegionTree<S, T>,
    node_idx: u32,
    cost: &impl Fn(&S::Bounds) -> Option<f32>,
    max_cost: f32,
    best: &mut Option<(&'a S::Bounds, &'a T, f32)>,
    is_root: bool,
) {
    let beats = |c: f32, best: &Option<(&S::Bounds, &T, f32)>| match best {
        Some((_, _, lowest)) => c < *lowest,
        None => c <= max_cost,
    };
    let node = &tree.nodes[node_idx as usize];
    if !is_root && !cost(&node.bounds).is_some_and(|c| beats(c, best)) {
        return;
    }
    for &slot_idx in &node.element_slots {
        let slot = &tree.slots[slot_idx as usize];
        if slot.alive
            && let Some(value) = slot.value.as_ref()
            && let Some(c) = cost(&slot.bounds)
            && beats(c, best)
        {
            *best = Some((&slot.bounds, value, c));
        }
    }
    for child in node.children() {
        visit_cheapest(tree, child, cost, max_cost, best, false);
    }
}

/// [`collect`] into an inline-backed buffer for the iterator-returning
/// queries.
pub(super) fn collect_smallvec<'a, S: Space, T>(
    tree: &'a RegionTree<S, T>,
    overlaps: &impl Fn(&S::Bounds) -> bool,
) -> SmallVec<[&'a T; 8]> {
    let mut buf: Vec<&T> = Vec::new();
    collect(tree, overlaps, &mut buf);
    SmallVec::from_vec(buf)
}
