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
