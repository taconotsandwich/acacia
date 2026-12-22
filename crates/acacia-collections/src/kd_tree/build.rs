use alloc::vec::Vec;

use super::{NIL, Node, PointTree};
use crate::space::Space;

pub(super) fn build<S: Space, T: Clone>(points: impl IntoIterator<Item = (S::Point, T)>) -> PointTree<S, T> {
    let mut work: Vec<(S::Point, T)> = points.into_iter().collect();
    // Indices map 1:1 once nodes are emitted in recursion order, so the arena
    // cannot be pre-filled with placeholders and indexed in place; instead
    // nodes are pushed during recursion and parents link to their children.
    let mut nodes: Vec<Node<S, T>> = Vec::with_capacity(work.len());
    let root = build_recursive(&mut nodes, &mut work, 0);
    PointTree { nodes, root }
}

/// Build the subtree spanning `slice`, choose the median as the node, recurse
/// on the two halves with the next axis. Returns the arena index of the chosen
/// node, or [`NIL`] if `slice` is empty.
fn build_recursive<S: Space, T: Clone>(nodes: &mut Vec<Node<S, T>>, slice: &mut [(S::Point, T)], axis: u8) -> u32 {
    if slice.is_empty() {
        return NIL;
    }
    if slice.len() == 1 {
        let (position, value) = slice[0].clone();
        let idx = nodes.len() as u32;
        nodes.push(Node {
            position,
            value,
            left: NIL,
            right: NIL,
            axis,
        });
        return idx;
    }

    let mid = slice.len() / 2;
    // Partial median selection in expected O(n); much cheaper than a full sort
    // and stable enough for our deterministic tests because tie-breaking
    // depends only on slice contents.
    slice.select_nth_unstable_by(mid, |a, b| {
        S::coordinate(a.0, axis as usize)
            .partial_cmp(&S::coordinate(b.0, axis as usize))
            .unwrap_or(core::cmp::Ordering::Equal)
    });

    let next_axis = (axis + 1) % S::AXES as u8;
    let (left_slice, rest) = slice.split_at_mut(mid);
    let (median_slot, right_slice) = rest.split_at_mut(1);

    let left = build_recursive(nodes, left_slice, next_axis);
    let right = build_recursive(nodes, right_slice, next_axis);

    let (position, value) = median_slot[0].clone();
    let idx = nodes.len() as u32;
    nodes.push(Node {
        position,
        value,
        left,
        right,
        axis,
    });
    idx
}

#[cfg(test)]
#[path = "../tests/kd_tree/build/mod.rs"]
mod tests;
