#[cfg(test)]
use alloc::vec;
use alloc::vec::Vec;

use super::{NIL, Node, PointTree};
use crate::space::Space;

/// The node nearest `query` and its squared distance, or `None` when the tree
/// is empty.
pub(super) fn nearest<S: Space, T>(tree: &PointTree<S, T>, query: S::Point) -> Option<(u32, f32)> {
    let mut best: Option<(u32, f32)> = None;
    nearest_recursive(&tree.nodes, tree.root, query, &mut best);
    best
}

/// The signed distance from `query` to the splitting plane of `node`, and
/// the node's children nearest and farthest from `query`.
fn split<S: Space, T>(node: &Node<S, T>, query: S::Point) -> (f32, u32, u32) {
    let axis = node.axis as usize;
    let diff = S::coordinate(query, axis) - S::coordinate(node.position, axis);
    if diff <= 0.0 {
        (diff, node.left, node.right)
    } else {
        (diff, node.right, node.left)
    }
}

fn nearest_recursive<S: Space, T>(nodes: &[Node<S, T>], idx: u32, query: S::Point, best: &mut Option<(u32, f32)>) {
    if idx == NIL {
        return;
    }
    let node = &nodes[idx as usize];
    let d2 = S::distance_sq(query, node.position);
    if best.is_none_or(|(_, b)| d2 < b) {
        *best = Some((idx, d2));
    }

    let (diff, near, far) = split(node, query);
    nearest_recursive(nodes, near, query, best);
    // Pruning: only descend into the far side if the splitting hyperplane
    // is closer than the current best distance. `diff * diff` is the squared
    // distance from the query to the plane along the split axis.
    if best.is_none_or(|(_, b)| diff * diff < b) {
        nearest_recursive(nodes, far, query, best);
    }
}

/// The `k` nodes nearest `query` with their squared distances, by ascending
/// distance.
pub(super) fn k_nearest<S: Space, T>(tree: &PointTree<S, T>, query: S::Point, k: usize) -> Vec<(u32, f32)> {
    // The heap never holds more than the tree, so a huge `k` from a script
    // costs no more than `k == len`.
    let k = k.min(tree.nodes.len());
    if k == 0 {
        return Vec::new();
    }
    // Max-heap keyed by squared distance: the root holds the *farthest* of
    // the current best k, so once the heap is full a new candidate can be
    // rejected by comparing against the root only.
    let mut heap = BoundedMaxHeap::new(k);
    k_nearest_recursive(&tree.nodes, tree.root, query, &mut heap);
    heap.into_sorted_ascending()
}

fn k_nearest_recursive<S: Space, T>(nodes: &[Node<S, T>], idx: u32, query: S::Point, heap: &mut BoundedMaxHeap) {
    if idx == NIL {
        return;
    }
    let node = &nodes[idx as usize];
    heap.try_push(idx, S::distance_sq(query, node.position));

    let (diff, near, far) = split(node, query);
    k_nearest_recursive(nodes, near, query, heap);
    // Pruning: when the heap is full, prune any far subtree whose splitting
    // plane is already farther than our worst current candidate.
    let plane_d2 = diff * diff;
    if !heap.is_full() || plane_d2 < heap.peek_max().unwrap_or(f32::INFINITY) {
        k_nearest_recursive(nodes, far, query, heap);
    }
}

/// Hand every node within `radius` of `query` to `found` with its squared
/// distance, unordered. A negative radius finds nothing.
pub(super) fn within_radius<S: Space, T>(
    tree: &PointTree<S, T>,
    query: S::Point,
    radius: f32,
    found: &mut impl FnMut(u32, f32),
) {
    if radius < 0.0 {
        return;
    }
    within_radius_recursive(&tree.nodes, tree.root, query, radius * radius, found);
}

fn within_radius_recursive<S: Space, T>(
    nodes: &[Node<S, T>],
    idx: u32,
    query: S::Point,
    r2: f32,
    found: &mut impl FnMut(u32, f32),
) {
    if idx == NIL {
        return;
    }
    let node = &nodes[idx as usize];
    let d2 = S::distance_sq(query, node.position);
    if d2 <= r2 {
        found(idx, d2);
    }
    let (diff, near, far) = split(node, query);
    within_radius_recursive(nodes, near, query, r2, found);
    if diff * diff <= r2 {
        within_radius_recursive(nodes, far, query, r2, found);
    }
}

/// Bounded max-heap of `(node_index, distance_sq)` keyed by `distance_sq`.
///
/// Capacity `k` is fixed at construction. While not full, every push grows the
/// heap; once full, a push must beat the current max to replace it.
struct BoundedMaxHeap {
    data: Vec<(u32, f32)>,
    cap: usize,
}

impl BoundedMaxHeap {
    fn new(cap: usize) -> Self {
        Self {
            data: Vec::with_capacity(cap),
            cap,
        }
    }

    fn is_full(&self) -> bool {
        self.data.len() == self.cap
    }

    fn peek_max(&self) -> Option<f32> {
        self.data.first().map(|(_, d)| *d)
    }

    fn try_push(&mut self, idx: u32, dist_sq: f32) {
        if self.data.len() < self.cap {
            self.data.push((idx, dist_sq));
            self.sift_up(self.data.len() - 1);
        } else if let Some((_, top)) = self.data.first()
            && dist_sq < *top
        {
            self.data[0] = (idx, dist_sq);
            self.sift_down(0);
        }
    }

    fn sift_up(&mut self, mut i: usize) {
        while i > 0 {
            let parent = (i - 1) / 2;
            if self.data[i].1 > self.data[parent].1 {
                self.data.swap(i, parent);
                i = parent;
            } else {
                break;
            }
        }
    }

    fn sift_down(&mut self, mut i: usize) {
        let n = self.data.len();
        loop {
            let l = 2 * i + 1;
            let r = 2 * i + 2;
            let mut largest = i;
            if l < n && self.data[l].1 > self.data[largest].1 {
                largest = l;
            }
            if r < n && self.data[r].1 > self.data[largest].1 {
                largest = r;
            }
            if largest == i {
                break;
            }
            self.data.swap(i, largest);
            i = largest;
        }
    }

    fn into_sorted_ascending(mut self) -> Vec<(u32, f32)> {
        self.data
            .sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(core::cmp::Ordering::Equal));
        self.data
    }
}

#[cfg(test)]
#[path = "../tests/kd_tree/query/mod.rs"]
mod tests;
