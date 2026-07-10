use glam::Vec3;
use smallvec::SmallVec;

use super::build::component;
use super::{KdTree, NearestResult, Node, NIL};

pub(super) fn nearest<'a, T>(tree: &'a KdTree<T>, query: Vec3) -> Option<NearestResult<'a, T>> {
    if tree.root == NIL {
        return None;
    }
    let mut best: Option<(u32, f32)> = None;
    nearest_recursive(&tree.nodes, tree.root, query, &mut best);
    best.map(|(idx, dist_sq)| {
        let node = &tree.nodes[idx as usize];
        NearestResult {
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
    if best.map_or(true, |(_, b)| d2 < b) {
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
    if best.map_or(true, |(_, b)| diff * diff < b) {
        nearest_recursive(nodes, far, query, best);
    }
}

pub(super) fn k_nearest<'a, T>(
    tree: &'a KdTree<T>,
    query: Vec3,
    k: usize,
) -> SmallVec<[NearestResult<'a, T>; 8]> {
    if k == 0 || tree.root == NIL {
        return SmallVec::new();
    }
    // Max-heap keyed by squared distance: the root holds the *farthest* of
    // the current best k, so once the heap is full a new candidate can be
    // rejected by comparing against the root only.
    let mut heap: BoundedMaxHeap = BoundedMaxHeap::new(k);
    k_nearest_recursive(&tree.nodes, tree.root, query, &mut heap);

    let mut sorted = heap.into_sorted_ascending();
    let mut out: SmallVec<[NearestResult<'a, T>; 8]> = SmallVec::with_capacity(sorted.len());
    for (idx, d2) in sorted.drain(..) {
        let node = &tree.nodes[idx as usize];
        out.push(NearestResult {
            value: &node.value,
            position: node.position,
            distance_sq: d2,
        });
    }
    out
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
    tree: &'a KdTree<T>,
    query: Vec3,
    radius: f32,
    out: &mut SmallVec<[NearestResult<'a, T>; 8]>,
) {
    if tree.root == NIL || radius < 0.0 {
        return;
    }
    let r2 = radius * radius;
    within_radius_recursive_smallvec(&tree.nodes, tree.root, query, r2, out);
}

pub(super) fn within_radius_into_vec<'a, T>(
    tree: &'a KdTree<T>,
    query: Vec3,
    radius: f32,
    out: &mut Vec<NearestResult<'a, T>>,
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
    out: &mut SmallVec<[NearestResult<'a, T>; 8]>,
) {
    if idx == NIL {
        return;
    }
    let node = &nodes[idx as usize];
    let d2 = (query - node.position).length_squared();
    if d2 <= r2 {
        out.push(NearestResult {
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
    out: &mut Vec<NearestResult<'a, T>>,
) {
    if idx == NIL {
        return;
    }
    let node = &nodes[idx as usize];
    let d2 = (query - node.position).length_squared();
    if d2 <= r2 {
        out.push(NearestResult {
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
        } else if let Some((_, top)) = self.data.first() {
            if dist_sq < *top {
                self.data[0] = (idx, dist_sq);
                self.sift_down(0);
            }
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
            .sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
        self.data
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small_tree() -> KdTree<u32> {
        KdTree::build([
            (Vec3::new(0.0, 0.0, 0.0), 0u32),
            (Vec3::new(1.0, 0.0, 0.0), 1),
            (Vec3::new(0.0, 1.0, 0.0), 2),
            (Vec3::new(0.0, 0.0, 1.0), 3),
            (Vec3::new(5.0, 5.0, 5.0), 4),
        ])
    }

    #[test]
    fn k_zero_returns_empty() {
        let tree = small_tree();
        assert!(tree.k_nearest(Vec3::ZERO, 0).is_empty());
    }

    #[test]
    fn k_nearest_orders_ascending() {
        let tree = small_tree();
        let r = tree.k_nearest(Vec3::ZERO, 3);
        assert_eq!(r.len(), 3);
        let d: Vec<f32> = r.iter().map(|x| x.distance_sq).collect();
        assert!(d[0] <= d[1] && d[1] <= d[2]);
        assert_eq!(*r[0].value, 0);
    }

    #[test]
    fn within_radius_zero_returns_only_query_position() {
        let p = Vec3::new(2.0, 3.0, 4.0);
        let tree = KdTree::build([
            (p, 1u32),
            (Vec3::new(2.0, 3.0, 4.001), 2),
            (Vec3::new(0.0, 0.0, 0.0), 3),
        ]);
        let mut out = Vec::new();
        let n = tree.within_radius_into(p, 0.0, &mut out);
        assert_eq!(n, 1);
        assert_eq!(*out[0].value, 1);
    }

    #[test]
    fn within_radius_into_is_append_mode() {
        let tree = small_tree();
        let stash = NearestResult {
            value: &99u32,
            position: Vec3::ZERO,
            distance_sq: 0.0,
        };
        let mut out = vec![stash.clone()];
        let n = tree.within_radius_into(Vec3::ZERO, 0.5, &mut out);
        assert_eq!(n, 1);
        assert_eq!(out.len(), 2);
        assert_eq!(*out[0].value, 99);
        assert_eq!(*out[1].value, 0);
    }

    #[test]
    fn within_radius_iter_collects_all_within() {
        let tree = small_tree();
        let mut vals: Vec<u32> = tree
            .within_radius(Vec3::ZERO, 1.01)
            .map(|r| *r.value)
            .collect();
        vals.sort();
        assert_eq!(vals, vec![0, 1, 2, 3]);
    }

    use rand::rngs::StdRng;
    use rand::{RngExt, SeedableRng};

    fn random_points(rng: &mut StdRng, n: usize, range: f32) -> Vec<Vec3> {
        (0..n)
            .map(|_| {
                Vec3::new(
                    rng.random_range(-range..range),
                    rng.random_range(-range..range),
                    rng.random_range(-range..range),
                )
            })
            .collect()
    }

    fn brute_force_nearest(points: &[Vec3], query: Vec3) -> (usize, f32) {
        let mut best = (0usize, f32::INFINITY);
        for (i, p) in points.iter().enumerate() {
            let d = (*p - query).length_squared();
            if d < best.1 {
                best = (i, d);
            }
        }
        best
    }

    #[test]
    fn nearest_matches_brute_force_on_random_points() {
        let mut rng = StdRng::seed_from_u64(0xACAC1A_u64);
        let points = random_points(&mut rng, 10_000, 100.0);
        let tree = KdTree::build(points.iter().copied().enumerate().map(|(i, p)| (p, i)));

        let queries = random_points(&mut rng, 1_000, 120.0);
        for q in &queries {
            let bf = brute_force_nearest(&points, *q);
            let got = tree.nearest(*q).unwrap();
            assert!(
                (got.distance_sq - bf.1).abs() <= 1e-4_f32.max(bf.1 * 1e-6),
                "distance mismatch at query {:?}: tree={} brute={}",
                q,
                got.distance_sq,
                bf.1
            );
        }
    }

    #[test]
    fn k_nearest_matches_brute_force_on_random_points() {
        let mut rng = StdRng::seed_from_u64(0xACAC1A_u64 ^ 0xBEEF);
        let points = random_points(&mut rng, 5_000, 100.0);
        let tree = KdTree::build(points.iter().copied().enumerate().map(|(i, p)| (p, i)));

        let queries = random_points(&mut rng, 500, 120.0);
        let k = 10;
        for q in &queries {
            let mut bf: Vec<f32> = points.iter().map(|p| (*p - *q).length_squared()).collect();
            bf.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let bf_top: Vec<f32> = bf.into_iter().take(k).collect();

            let got = tree.k_nearest(*q, k);
            assert_eq!(got.len(), k);
            let got_d: Vec<f32> = got.iter().map(|r| r.distance_sq).collect();
            for i in 0..k {
                let tol = 1e-4_f32.max(bf_top[i] * 1e-6);
                assert!(
                    (got_d[i] - bf_top[i]).abs() <= tol,
                    "k-nearest distance mismatch at position {} for query {:?}: tree={} brute={}",
                    i,
                    q,
                    got_d[i],
                    bf_top[i]
                );
            }
        }
    }
}
