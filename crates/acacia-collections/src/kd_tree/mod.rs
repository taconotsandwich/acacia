//! Static k-d tree for nearest-neighbor and radius queries.
//!
//! The tree is built once from a fixed point set and is immutable thereafter.
//! Construction uses cyclic-axis median splits (X -> Y -> Z -> X -> ...) so the
//! resulting structure is deterministic given the input order. To update a tree
//! when point positions change, rebuild it with the new point set.

use glam::Vec3;
use smallvec::SmallVec;

mod build;
mod query;

/// A point stored in the tree along with its split metadata.
///
/// `left == NIL` / `right == NIL` signal absent children. Using a sentinel
/// rather than `Option<u32>` keeps the node tightly packed (the discriminant
/// of `Option<u32>` adds a word per child link).
#[derive(Clone, Debug)]
pub(crate) struct Node<T> {
    pub(crate) position: Vec3,
    pub(crate) value: T,
    pub(crate) left: u32,
    pub(crate) right: u32,
    pub(crate) axis: u8,
}

pub(crate) const NIL: u32 = u32::MAX;

/// Result of a nearest-neighbor query.
#[derive(Clone, Debug)]
pub struct NearestResult<'a, T> {
    /// Reference to the stored value.
    pub value: &'a T,
    /// Position of the matched point.
    pub position: Vec3,
    /// Squared distance from the query point to `position`.
    pub distance_sq: f32,
}

/// A static k-d tree over 3D points with associated values.
///
/// Built once via [`KdTree::build`]; the tree is read-only afterward. Queries
/// take `&self` and may run in parallel.
pub struct KdTree<T> {
    pub(crate) nodes: Vec<Node<T>>,
    pub(crate) root: u32,
}

impl<T: Clone> KdTree<T> {
    /// Build a k-d tree from a set of positioned values.
    ///
    /// Construction splits at the median along cycling axes (X, Y, Z, X, ...).
    /// The order of input points only affects tie-breaking on the split axis.
    pub fn build(points: impl IntoIterator<Item = (Vec3, T)>) -> Self {
        build::build(points)
    }

    /// Create an empty tree. Queries return `None` or empty collections.
    pub fn empty() -> Self {
        Self {
            nodes: Vec::new(),
            root: NIL,
        }
    }

    /// Number of points stored in the tree.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Returns `true` if the tree contains no points.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Find the nearest point to `query`. Returns `None` if the tree is empty.
    pub fn nearest(&self, query: Vec3) -> Option<NearestResult<'_, T>> {
        query::nearest(self, query)
    }

    /// Find the `k` nearest points, ordered by ascending squared distance.
    ///
    /// Returns fewer than `k` results if the tree has fewer than `k` points.
    /// Returns an empty result when `k == 0`.
    pub fn k_nearest(&self, query: Vec3, k: usize) -> SmallVec<[NearestResult<'_, T>; 8]> {
        query::k_nearest(self, query, k)
    }

    /// Iterate over all points within `radius` of `query`, unordered.
    ///
    /// For zero-allocation hot paths prefer [`KdTree::within_radius_into`].
    pub fn within_radius<'a>(
        &'a self,
        query: Vec3,
        radius: f32,
    ) -> impl Iterator<Item = NearestResult<'a, T>> {
        let mut buf: SmallVec<[NearestResult<'a, T>; 8]> = SmallVec::new();
        query::within_radius_collect(self, query, radius, &mut buf);
        buf.into_iter()
    }

    /// Append all points within `radius` of `query` to `out`. Returns the
    /// number of results appended by this call.
    ///
    /// This method does **not** clear `out` first; existing contents are
    /// preserved. Callers that want a fresh result list must clear the buffer
    /// before calling.
    pub fn within_radius_into<'a>(
        &'a self,
        query: Vec3,
        radius: f32,
        out: &mut Vec<NearestResult<'a, T>>,
    ) -> usize {
        let before = out.len();
        query::within_radius_into_vec(self, query, radius, out);
        out.len() - before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_tree_has_zero_len() {
        let tree: KdTree<u32> = KdTree::empty();
        assert_eq!(tree.len(), 0);
        assert!(tree.is_empty());
        assert!(tree.nearest(Vec3::ZERO).is_none());
        assert!(tree.k_nearest(Vec3::ZERO, 5).is_empty());
        let mut out = Vec::new();
        let n = tree.within_radius_into(Vec3::ZERO, 100.0, &mut out);
        assert_eq!(n, 0);
        assert!(out.is_empty());
    }

    #[test]
    fn within_radius_empty_and_negative_radius() {
        let empty: KdTree<u32> = KdTree::empty();
        assert_eq!(empty.within_radius(Vec3::ZERO, 1.0).count(), 0);

        let tree = KdTree::build([(Vec3::ZERO, 1u32)]);
        assert_eq!(tree.within_radius(Vec3::ZERO, -1.0).count(), 0);
        let mut out = Vec::new();
        assert_eq!(tree.within_radius_into(Vec3::ZERO, -1.0, &mut out), 0);
    }

    #[test]
    fn within_radius_recurses_both_sides_of_split() {
        let tree = KdTree::build((0..7).map(|i| (Vec3::new(i as f32, 0.0, 0.0), i as u32)));
        let q = Vec3::new(5.0, 0.0, 0.0);

        let mut hits: Vec<u32> = tree.within_radius(q, 3.0).map(|r| *r.value).collect();
        hits.sort();
        assert!(hits.contains(&5));
        assert!(hits.contains(&3)); // point on the far side of the split, within radius

        let mut out = Vec::new();
        let n = tree.within_radius_into(q, 3.0, &mut out);
        assert_eq!(n, hits.len());
    }

    #[test]
    fn k_nearest_replaces_in_bounded_heap() {
        let tree = KdTree::build((0..10).map(|i| (Vec3::new(i as f32, 0.0, 0.0), i as u32)));
        let got = tree.k_nearest(Vec3::new(5.0, 0.0, 0.0), 3);
        assert_eq!(got.len(), 3);
        let mut vals: Vec<u32> = got.iter().map(|r| *r.value).collect();
        vals.sort();
        assert_eq!(vals, vec![4, 5, 6]);
    }

    #[test]
    fn build_from_empty_iter_equals_empty() {
        let tree: KdTree<u32> = KdTree::build(std::iter::empty());
        assert!(tree.is_empty());
        assert_eq!(tree.len(), 0);
        assert!(tree.nearest(Vec3::new(1.0, 2.0, 3.0)).is_none());
    }

    #[test]
    fn single_point_nearest_returns_it() {
        let p = Vec3::new(1.0, 2.0, 3.0);
        let tree = KdTree::build([(p, 42u32)]);
        assert_eq!(tree.len(), 1);
        let r = tree.nearest(Vec3::ZERO).unwrap();
        assert_eq!(*r.value, 42);
        assert_eq!(r.position, p);
        assert!((r.distance_sq - p.length_squared()).abs() < 1e-6);
    }

    #[test]
    fn single_point_k_nearest_one() {
        let p = Vec3::new(5.0, 0.0, 0.0);
        let tree = KdTree::build([(p, 7u32)]);
        let r = tree.k_nearest(Vec3::ZERO, 1);
        assert_eq!(r.len(), 1);
        assert_eq!(*r[0].value, 7);
    }

    #[test]
    fn single_point_k_nearest_more_than_len() {
        let p = Vec3::new(5.0, 0.0, 0.0);
        let tree = KdTree::build([(p, 7u32)]);
        let r = tree.k_nearest(Vec3::ZERO, 3);
        assert_eq!(r.len(), 1);
    }
}
