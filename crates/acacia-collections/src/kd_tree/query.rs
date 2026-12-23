#[cfg(test)]
use alloc::vec;
use alloc::vec::Vec;
use glam::Vec3;
use smallvec::SmallVec;

use super::build::component;
use super::{KdTree3D, NIL, NearestResult3D, Node};

pub(super) fn nearest<'a, T>(tree: &'a KdTree3D<T>, query: Vec3) -> Option<NearestResult3D<'a, T>> {
    if tree.root == NIL {
        return None;
    }
    let mut best: Option<(u32, f32)> = None;
    nearest_recursive(&tree.nodes, tree.root, query, &mut best);
    best.map(|(idx, dist_sq)| {
        let node = &tree.nodes[idx as usize];
        NearestResult3D {
            value: &node.value,
            position: node.position,
            distance_sq: dist_sq,
        }
    })
}

fn nearest_recursive<T>(nodes: &[Node<T>], idx: u32, query: Vec3, best: &mut Option<(u32, f32)>) {
    if idx == NIL {
        return;
    }
    let node = &nodes[idx as usize];
    let d2 = (query - node.position).length_squared();
    if best.is_none_or(|(_, b)| d2 < b) {
        *best = Some((idx, d2));
    }

    let diff = component(query, node.axis) - component(node.position, node.axis);
    let (near, far) = if diff <= 0.0 {
        (node.left, node.right)
    } else {
        (node.right, node.left)
    };

    nearest_recursive(nodes, near, query, best);
    // Pruning: only descend into the far side if the splitting hyperplane
    // is closer than the current best distance. `diff * diff` is the squared
    // distance from the query to the plane along the split axis.
    if best.is_none_or(|(_, b)| diff * diff < b) {
        nearest_recursive(nodes, far, query, best);
    }
}

pub(super) fn k_nearest<'a, T>(
    tree: &'a KdTree3D<T>,
    query: Vec3,
    k: usize,
) -> impl Iterator<Item = NearestResult3D<'a, T>> + 'a {
    // The heap never holds more than the tree, so a huge `k` from a script
    // costs no more than `k == len`.
    let k = k.min(tree.nodes.len());
    let mut sorted = Vec::new();
    if k > 0 && tree.root != NIL {
        // Max-heap keyed by squared distance: the root holds the *farthest*
        // of the current best k, so once the heap is full a new candidate can
        // be rejected by comparing against the root only.
        let mut heap: BoundedMaxHeap = BoundedMaxHeap::new(k);
        k_nearest_recursive(&tree.nodes, tree.root, query, &mut heap);
        sorted = heap.into_sorted_ascending();
    }
    sorted.into_iter().map(move |(idx, d2)| {
        let node = &tree.nodes[idx as usize];
        NearestResult3D {
            value: &node.value,
            position: node.position,
            distance_sq: d2,
        }
    })
}

fn k_nearest_recursive<T>(nodes: &[Node<T>], idx: u32, query: Vec3, heap: &mut BoundedMaxHeap) {
    if idx == NIL {
        return;
    }
    let node = &nodes[idx as usize];
    let d2 = (query - node.position).length_squared();
    heap.try_push(idx, d2);

    let diff = component(query, node.axis) - component(node.position, node.axis);
    let (near, far) = if diff <= 0.0 {
        (node.left, node.right)
    } else {
        (node.right, node.left)
    };

    k_nearest_recursive(nodes, near, query, heap);
    // Pruning: when the heap is full, prune any far subtree whose splitting
    // plane is already farther than our worst current candidate.
    let plane_d2 = diff * diff;
    if !heap.is_full() || plane_d2 < heap.peek_max().unwrap_or(f32::INFINITY) {
        k_nearest_recursive(nodes, far, query, heap);
    }
}

pub(super) fn within_radius_collect<'a, T>(
    tree: &'a KdTree3D<T>,
    query: Vec3,
    radius: f32,
    out: &mut SmallVec<[NearestResult3D<'a, T>; 8]>,
) {
    if tree.root == NIL || radius < 0.0 {
        return;
    }
    let r2 = radius * radius;
    within_radius_recursive_smallvec(&tree.nodes, tree.root, query, r2, out);
}

pub(super) fn within_radius_into_vec<'a, T>(
    tree: &'a KdTree3D<T>,
    query: Vec3,
    radius: f32,
    out: &mut Vec<NearestResult3D<'a, T>>,
) {
    if tree.root == NIL || radius < 0.0 {
        return;
    }
    let r2 = radius * radius;
    within_radius_recursive_vec(&tree.nodes, tree.root, query, r2, out);
}

fn within_radius_recursive_smallvec<'a, T>(
    nodes: &'a [Node<T>],
    idx: u32,
    query: Vec3,
    r2: f32,
    out: &mut SmallVec<[NearestResult3D<'a, T>; 8]>,
) {
    if idx == NIL {
        return;
    }
    let node = &nodes[idx as usize];
    let d2 = (query - node.position).length_squared();
    if d2 <= r2 {
        out.push(NearestResult3D {
            value: &node.value,
            position: node.position,
            distance_sq: d2,
        });
    }
    let diff = component(query, node.axis) - component(node.position, node.axis);
    let plane_d2 = diff * diff;
    if diff <= 0.0 {
        within_radius_recursive_smallvec(nodes, node.left, query, r2, out);
        if plane_d2 <= r2 {
            within_radius_recursive_smallvec(nodes, node.right, query, r2, out);
        }
    } else {
        within_radius_recursive_smallvec(nodes, node.right, query, r2, out);
        if plane_d2 <= r2 {
            within_radius_recursive_smallvec(nodes, node.left, query, r2, out);
        }
    }
}

fn within_radius_recursive_vec<'a, T>(
    nodes: &'a [Node<T>],
    idx: u32,
    query: Vec3,
    r2: f32,
    out: &mut Vec<NearestResult3D<'a, T>>,
) {
    if idx == NIL {
        return;
    }
    let node = &nodes[idx as usize];
    let d2 = (query - node.position).length_squared();
    if d2 <= r2 {
        out.push(NearestResult3D {
            value: &node.value,
            position: node.position,
            distance_sq: d2,
        });
    }
    let diff = component(query, node.axis) - component(node.position, node.axis);
    let plane_d2 = diff * diff;
    if diff <= 0.0 {
        within_radius_recursive_vec(nodes, node.left, query, r2, out);
        if plane_d2 <= r2 {
            within_radius_recursive_vec(nodes, node.right, query, r2, out);
        }
    } else {
        within_radius_recursive_vec(nodes, node.right, query, r2, out);
        if plane_d2 <= r2 {
            within_radius_recursive_vec(nodes, node.left, query, r2, out);
        }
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
