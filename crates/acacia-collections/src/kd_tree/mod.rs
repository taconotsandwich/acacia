//! Static k-d trees over 2D and 3D points for nearest-neighbor and radius
//! queries.
//!
//! A tree is built once from a fixed point set and is immutable thereafter.
//! Construction uses cyclic-axis median splits (X -> Y -> Z -> X -> ... in 3D,
//! X -> Y -> X -> ... in 2D) so the resulting structure is deterministic given
//! the input order. To update a tree when point positions change, rebuild it
//! with the new point set.

use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Vector2, Vector3};
#[cfg(test)]
use alloc::vec;
use alloc::vec::Vec;
use smallvec::SmallVec;

use crate::space::{Space, Space2D, Space3D};

mod build;
mod query;

/// A point stored in the tree along with its split metadata.
///
/// `left == NIL` / `right == NIL` signal absent children. Using a sentinel
/// rather than `Option<u32>` keeps the node tightly packed (the discriminant
/// of `Option<u32>` adds a word per child link).
pub(crate) struct Node<S: Space, T> {
    pub(crate) position: S::Point,
    pub(crate) value: T,
    pub(crate) left: u32,
    pub(crate) right: u32,
    pub(crate) axis: u8,
}

pub(crate) const NIL: u32 = u32::MAX;

/// A k-d tree over the points of one [`Space`]: an arena of nodes and the
/// root's index, [`NIL`] when empty. `build.rs` fills it and `query.rs`
/// searches it, returning node indices with squared distances.
pub(crate) struct PointTree<S: Space, T> {
    pub(crate) nodes: Vec<Node<S, T>>,
    pub(crate) root: u32,
}

impl<S: Space, T> PointTree<S, T> {
    pub(crate) fn empty() -> Self {
        Self {
            nodes: Vec::new(),
            root: NIL,
        }
    }
}

/// Result of a nearest query in 3D: a k-d tree point, or the closest point
/// of a spatial map or BVH element's bounds.
#[derive(Clone, Debug)]
pub struct NearestResult3D<'a, T> {
    /// Reference to the stored value.
    pub value: &'a T,
    /// Position of the matched point.
    pub position: Vector3,
    /// Squared distance from the query point to `position`.
    pub distance_sq: f32,
}

/// A static k-d tree over 3D points with associated values.
///
/// Built once via [`KdTree3D::build`]; the tree is read-only afterward. Queries
/// take `&self` and may run in parallel.
pub struct KdTree3D<T> {
    inner: PointTree<Space3D, T>,
}

impl<T: Clone> KdTree3D<T> {
    /// Build a k-d tree from a set of positioned values.
    ///
    /// Construction splits at the median along cycling axes (X, Y, Z, X, ...).
    /// The order of input points only affects tie-breaking on the split axis.
    pub fn build(points: impl IntoIterator<Item = (Vector3, T)>) -> Self {
        Self {
            inner: build::build(points.into_iter().map(|(point, value)| (point.to_glam(), value))),
        }
    }

    /// Create an empty tree. Queries return `None` or empty collections.
    pub fn empty() -> Self {
        Self {
            inner: PointTree::empty(),
        }
    }

    /// Number of points stored in the tree.
    pub fn len(&self) -> usize {
        self.inner.nodes.len()
    }

    /// Returns `true` if the tree contains no points.
    pub fn is_empty(&self) -> bool {
        self.inner.nodes.is_empty()
    }

    /// Find the nearest point to `query`. Returns `None` if the tree is empty.
    pub fn nearest(&self, query: Vector3) -> Option<NearestResult3D<'_, T>> {
        query::nearest(&self.inner, query.to_glam()).map(|(idx, d2)| self.result(idx, d2))
    }

    /// Iterate over the `k` nearest points, ordered by ascending squared
    /// distance.
    ///
    /// Yields fewer than `k` results if the tree has fewer than `k` points,
    /// and none when `k == 0`.
    pub fn k_nearest(&self, query: Vector3, k: usize) -> impl Iterator<Item = NearestResult3D<'_, T>> {
        query::k_nearest(&self.inner, query.to_glam(), k)
            .into_iter()
            .map(|(idx, d2)| self.result(idx, d2))
    }

    /// Append the `k` nearest points to `out`, ordered by ascending squared
    /// distance, keeping what `out` already holds. Returns the number of
    /// results appended by this call.
    pub fn k_nearest_into<'a>(&'a self, query: Vector3, k: usize, out: &mut Vec<NearestResult3D<'a, T>>) -> usize {
        let before = out.len();
        out.extend(self.k_nearest(query, k));
        out.len() - before
    }

    /// Iterate over all points within `radius` of `query`, unordered.
    ///
    /// For zero-allocation hot paths prefer [`KdTree3D::within_radius_into`].
    pub fn within_radius<'a>(&'a self, query: Vector3, radius: f32) -> impl Iterator<Item = NearestResult3D<'a, T>> {
        let mut buf: SmallVec<[NearestResult3D<'a, T>; 8]> = SmallVec::new();
        query::within_radius(&self.inner, query.to_glam(), radius, &mut |idx, d2| {
            buf.push(self.result(idx, d2))
        });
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
        query: Vector3,
        radius: f32,
        out: &mut Vec<NearestResult3D<'a, T>>,
    ) -> usize {
        let before = out.len();
        query::within_radius(&self.inner, query.to_glam(), radius, &mut |idx, d2| {
            out.push(self.result(idx, d2))
        });
        out.len() - before
    }

    fn result(&self, idx: u32, distance_sq: f32) -> NearestResult3D<'_, T> {
        let node = &self.inner.nodes[idx as usize];
        NearestResult3D {
            value: &node.value,
            position: node.position.to_script(),
            distance_sq,
        }
    }
}

/// Result of a nearest query in 2D: a k-d tree point, or the closest point
/// of a spatial map or BVH element's bounds.
#[derive(Clone, Debug)]
pub struct NearestResult2D<'a, T> {
    /// Reference to the stored value.
    pub value: &'a T,
    /// Position of the matched point.
    pub position: Vector2,
    /// Squared distance from the query point to `position`.
    pub distance_sq: f32,
}

/// A static k-d tree over 2D points with associated values.
///
/// Built once via [`KdTree2D::build`]; the tree is read-only afterward. Queries
/// take `&self` and may run in parallel.
pub struct KdTree2D<T> {
    inner: PointTree<Space2D, T>,
}

impl<T: Clone> KdTree2D<T> {
    /// Build a k-d tree from a set of positioned values.
    ///
    /// Construction splits at the median along alternating axes (X, Y, X, ...).
    /// The order of input points only affects tie-breaking on the split axis.
    pub fn build(points: impl IntoIterator<Item = (Vector2, T)>) -> Self {
        Self {
            inner: build::build(points.into_iter().map(|(point, value)| (point.to_glam(), value))),
        }
    }

    /// Create an empty tree. Queries return `None` or empty collections.
    pub fn empty() -> Self {
        Self {
            inner: PointTree::empty(),
        }
    }

    /// Number of points stored in the tree.
    pub fn len(&self) -> usize {
        self.inner.nodes.len()
    }

    /// Returns `true` if the tree contains no points.
    pub fn is_empty(&self) -> bool {
        self.inner.nodes.is_empty()
    }

    /// Find the nearest point to `query`. Returns `None` if the tree is empty.
    pub fn nearest(&self, query: Vector2) -> Option<NearestResult2D<'_, T>> {
        query::nearest(&self.inner, query.to_glam()).map(|(idx, d2)| self.result(idx, d2))
    }

    /// Iterate over the `k` nearest points, ordered by ascending squared
    /// distance.
    ///
    /// Yields fewer than `k` results if the tree has fewer than `k` points,
    /// and none when `k == 0`.
    pub fn k_nearest(&self, query: Vector2, k: usize) -> impl Iterator<Item = NearestResult2D<'_, T>> {
        query::k_nearest(&self.inner, query.to_glam(), k)
            .into_iter()
            .map(|(idx, d2)| self.result(idx, d2))
    }

    /// Append the `k` nearest points to `out`, ordered by ascending squared
    /// distance, keeping what `out` already holds. Returns the number of
    /// results appended by this call.
    pub fn k_nearest_into<'a>(&'a self, query: Vector2, k: usize, out: &mut Vec<NearestResult2D<'a, T>>) -> usize {
        let before = out.len();
        out.extend(self.k_nearest(query, k));
        out.len() - before
    }

    /// Iterate over all points within `radius` of `query`, unordered.
    ///
    /// For zero-allocation hot paths prefer [`KdTree2D::within_radius_into`].
    pub fn within_radius<'a>(&'a self, query: Vector2, radius: f32) -> impl Iterator<Item = NearestResult2D<'a, T>> {
        let mut buf: SmallVec<[NearestResult2D<'a, T>; 8]> = SmallVec::new();
        query::within_radius(&self.inner, query.to_glam(), radius, &mut |idx, d2| {
            buf.push(self.result(idx, d2))
        });
        buf.into_iter()
    }

    /// Append all points within `radius` of `query` to `out`, keeping what
    /// `out` already holds. Returns the number of results appended by this
    /// call.
    pub fn within_radius_into<'a>(
        &'a self,
        query: Vector2,
        radius: f32,
        out: &mut Vec<NearestResult2D<'a, T>>,
    ) -> usize {
        let before = out.len();
        query::within_radius(&self.inner, query.to_glam(), radius, &mut |idx, d2| {
            out.push(self.result(idx, d2))
        });
        out.len() - before
    }

    fn result(&self, idx: u32, distance_sq: f32) -> NearestResult2D<'_, T> {
        let node = &self.inner.nodes[idx as usize];
        NearestResult2D {
            value: &node.value,
            position: node.position.to_script(),
            distance_sq,
        }
    }
}

#[cfg(test)]
#[path = "../tests/kd_tree/mod.rs"]
mod tests;
