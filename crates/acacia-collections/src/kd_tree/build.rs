use alloc::vec::Vec;
use glam::Vec3;

use super::{KdTree3D, NIL, Node};

pub(super) fn build<T: Clone>(points: impl IntoIterator<Item = (Vec3, T)>) -> KdTree3D<T> {
    let items: Vec<(Vec3, T)> = points.into_iter().collect();
    if items.is_empty() {
        return KdTree3D::empty();
    }

    let n = items.len();
    // Pre-allocate the node arena. Indices map 1:1 once we emit nodes in
    // recursion order, so we cannot pre-fill the arena with placeholders and
    // index in place; instead we push during recursion and back-patch parents.
    let mut nodes: Vec<Node<T>> = Vec::with_capacity(n);
    let mut work: Vec<(Vec3, T)> = items;

    let root = build_recursive(&mut nodes, &mut work, 0);

    KdTree3D { nodes, root }
}

/// Build the subtree spanning `slice`, choose the median as the node, recurse
/// on the two halves with the next axis. Returns the arena index of the chosen
/// node, or [`NIL`] if `slice` is empty.
fn build_recursive<T: Clone>(nodes: &mut Vec<Node<T>>, slice: &mut [(Vec3, T)], axis: u8) -> u32 {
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
        component(a.0, axis)
            .partial_cmp(&component(b.0, axis))
            .unwrap_or(core::cmp::Ordering::Equal)
    });

    let next_axis = (axis + 1) % 3;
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

#[inline]
pub(super) fn component(v: Vec3, axis: u8) -> f32 {
    match axis {
        0 => v.x,
        1 => v.y,
        _ => v.z,
    }
}

#[cfg(test)]
#[path = "../tests/kd_tree/build/mod.rs"]
mod tests;
