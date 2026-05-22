use glam::Vec3;

use super::{KdTree, Node, NIL};

pub(super) fn build<T: Clone>(points: impl IntoIterator<Item = (Vec3, T)>) -> KdTree<T> {
    let items: Vec<(Vec3, T)> = points.into_iter().collect();
    if items.is_empty() {
        return KdTree::empty();
    }

    let n = items.len();
    // Pre-allocate the node arena. Indices map 1:1 once we emit nodes in
    // recursion order, so we cannot pre-fill the arena with placeholders and
    // index in place; instead we push during recursion and back-patch parents.
    let mut nodes: Vec<Node<T>> = Vec::with_capacity(n);
    let mut work: Vec<(Vec3, T)> = items;

    let root = build_recursive(&mut nodes, &mut work, 0);

    KdTree { nodes, root }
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
            .unwrap_or(std::cmp::Ordering::Equal)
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
mod tests {
    use super::*;

    #[test]
    fn build_two_points_does_not_panic() {
        let tree = KdTree::build([
            (Vec3::new(0.0, 0.0, 0.0), 1u32),
            (Vec3::new(1.0, 0.0, 0.0), 2),
        ]);
        assert_eq!(tree.len(), 2);
    }

    #[test]
    fn build_collinear_points_does_not_panic() {
        let pts: Vec<(Vec3, u32)> = (0..10)
            .map(|i| (Vec3::new(i as f32, 0.0, 0.0), i as u32))
            .collect();
        let tree = KdTree::build(pts);
        assert_eq!(tree.len(), 10);
        let r = tree.nearest(Vec3::new(4.2, 0.0, 0.0)).unwrap();
        assert_eq!(*r.value, 4);
    }

    #[test]
    fn build_all_duplicate_points_does_not_panic() {
        let p = Vec3::new(2.0, 3.0, 4.0);
        let pts: Vec<(Vec3, u32)> = (0..16).map(|i| (p, i)).collect();
        let tree = KdTree::build(pts);
        assert_eq!(tree.len(), 16);
        let r = tree.nearest(Vec3::ZERO).unwrap();
        assert_eq!(r.position, p);
    }
}
