//! Static k-d tree for nearest-neighbor and radius queries.
//!
//! The tree is built once from a fixed point set and is immutable thereafter.
//! Construction uses cyclic-axis median splits (X -> Y -> Z -> X -> ...) so the
//! resulting structure is deterministic given the input order. To update a tree
//! when point positions change, rebuild it with the new point set.

#[cfg(test)]
use alloc::vec;
use alloc::vec::Vec;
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
pub struct NearestResult3D<'a, T> {
    /// Reference to the stored value.
    pub value: &'a T,
    /// Position of the matched point.
    pub position: Vec3,
    /// Squared distance from the query point to `position`.
    pub distance_sq: f32,
}

/// A static k-d tree over 3D points with associated values.
///
/// Built once via [`KdTree3D::build`]; the tree is read-only afterward. Queries
/// take `&self` and may run in parallel.
pub struct KdTree3D<T> {
    pub(crate) nodes: Vec<Node<T>>,
    pub(crate) root: u32,
}

impl<T: Clone> KdTree3D<T> {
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
    pub fn nearest(&self, query: Vec3) -> Option<NearestResult3D<'_, T>> {
        query::nearest(self, query)
    }

    /// Iterate over the `k` nearest points, ordered by ascending squared
    /// distance.
    ///
    /// Yields fewer than `k` results if the tree has fewer than `k` points,
    /// and none when `k == 0`.
    pub fn k_nearest(&self, query: Vec3, k: usize) -> impl Iterator<Item = NearestResult3D<'_, T>> {
        query::k_nearest(self, query, k)
    }

    /// Append the `k` nearest points to `out`, ordered by ascending squared
    /// distance, keeping what `out` already holds. Returns the number of
    /// results appended by this call.
    pub fn k_nearest_into<'a>(&'a self, query: Vec3, k: usize, out: &mut Vec<NearestResult3D<'a, T>>) -> usize {
        let before = out.len();
        out.extend(query::k_nearest(self, query, k));
        out.len() - before
    }

    /// Iterate over all points within `radius` of `query`, unordered.
    ///
    /// For zero-allocation hot paths prefer [`KdTree3D::within_radius_into`].
    pub fn within_radius<'a>(&'a self, query: Vec3, radius: f32) -> impl Iterator<Item = NearestResult3D<'a, T>> {
        let mut buf: SmallVec<[NearestResult3D<'a, T>; 8]> = SmallVec::new();
        query::within_radius_collect(self, query, radius, &mut buf);
        buf.into_iter()
    }

    /// Append all points within `radius` of `query` to `out`. Returns the
    /// number of results appended by this call.
    ///
    /// This method does **not** clear `out` first; existing contents are
    /// preserved. Callers that want a fresh result list must clear the buffer
    /// before calling.
    pub fn within_radius_into<'a>(&'a self, query: Vec3, radius: f32, out: &mut Vec<NearestResult3D<'a, T>>) -> usize {
        let before = out.len();
        query::within_radius_into_vec(self, query, radius, out);
        out.len() - before
    }
}

#[cfg(test)]
#[path = "../tests/kd_tree/mod.rs"]
mod tests;
