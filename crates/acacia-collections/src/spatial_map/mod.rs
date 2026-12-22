//! Octree-backed spatial map for AABB, sphere, and frustum range queries.
//!
//! The store keeps two parallel tables:
//!
//! - A slot table indexed by stable `u32`s — the indices `SpatialHandle`
//!   refers to. Each slot owns the element's AABB, value, generation, and the
//!   octant currently holding it.
//! - An octant table where every entry knows its bounds, depth, optional 8
//!   children, and the slot indices it currently holds.
//!
//! Insertion descends from the root and stops at the deepest octant whose
//! single child fully contains the element. This is the standard non-loose
//! octree placement strategy; elements straddling the center plane stay at the
//! parent.

#[cfg(test)]
use alloc::vec;
use alloc::vec::Vec;
use glam::Vec3;
use smallvec::SmallVec;

use crate::handle::SpatialHandle;
use acacia_core::{Aabb3D, Frustum};

mod octree;
mod query;

use octree::Octree;

/// Configuration governing octree subdivision.
#[derive(Clone, Copy, Debug)]
pub struct SpatialMapConfig3D {
    /// World-space bounds of the root octant. Elements outside these bounds
    /// are stored at the root (not rejected, just not spatially pruned).
    pub bounds: Aabb3D,
    /// Maximum elements per leaf before subdivision is triggered. Default 16.
    pub max_leaf_elements: u32,
    /// Maximum octree depth. Prevents infinite subdivision for tightly
    /// overlapping elements. Default 8.
    pub max_depth: u32,
}

impl Default for SpatialMapConfig3D {
    fn default() -> Self {
        Self {
            bounds: Aabb3D::from_min_max(Vec3::splat(-1024.0), Vec3::splat(1024.0)),
            max_leaf_elements: 16,
            max_depth: 8,
        }
    }
}

/// An octree-backed spatial map.
///
/// Elements are stored with an AABB and queried by AABB overlap, sphere
/// overlap, or frustum containment. Handles are generational: a removed
/// element's slot may be reused later, and stale handles return `None` from
/// `remove` (or are silently ignored by `update`).
///
/// `rebuild` invalidates all outstanding handles by clearing and re-inserting
/// every element.
pub struct SpatialMap3D<T> {
    inner: Octree<T>,
}

impl<T: Clone> SpatialMap3D<T> {
    /// Create an empty spatial map with the given configuration.
    pub fn new(config: SpatialMapConfig3D) -> Self {
        Self {
            inner: Octree::new(config),
        }
    }

    /// Create a spatial map and bulk-insert all elements.
    pub fn from_iter(config: SpatialMapConfig3D, elements: impl IntoIterator<Item = (Aabb3D, T)>) -> Self {
        let mut map = Self::new(config);
        for (aabb, value) in elements {
            map.insert(aabb, value);
        }
        map
    }

    /// Insert a single element. Returns a stable handle that can be used to
    /// remove or update the element.
    pub fn insert(&mut self, aabb: Aabb3D, value: T) -> SpatialHandle {
        let (index, generation) = self.inner.insert(aabb, value);
        SpatialHandle::new(index, generation)
    }

    /// Insert a batch of elements. Equivalent to calling `insert` repeatedly.
    pub fn insert_batch(&mut self, elements: impl IntoIterator<Item = (Aabb3D, T)>) {
        for (aabb, value) in elements {
            self.insert(aabb, value);
        }
    }

    /// Remove the element identified by `handle`. Returns the value, or `None`
    /// if the handle is stale.
    pub fn remove(&mut self, handle: SpatialHandle) -> Option<T> {
        self.inner.remove(handle.index(), handle.generation())
    }

    /// Update the AABB of an existing element. Silent no-op for stale handles.
    pub fn update(&mut self, handle: SpatialHandle, new_aabb: Aabb3D) {
        self.inner.update(handle.index(), handle.generation(), new_aabb);
    }

    /// Remove all elements and reset the tree to a single root octant.
    pub fn clear(&mut self) {
        self.inner.clear();
    }

    /// Rebuild the entire octree from the current element set.
    ///
    /// Invalidates **all** outstanding handles — collected `(aabb, value)`
    /// pairs are re-inserted into a fresh tree, so slot indices and
    /// generations are reassigned from scratch.
    pub fn rebuild(&mut self) {
        let config = self.inner.config;
        let mut pairs: Vec<(Aabb3D, T)> = Vec::with_capacity(self.inner.len());
        for slot in &self.inner.slots {
            if !slot.alive {
                continue;
            }
            if let Some(v) = slot.value.as_ref() {
                pairs.push((slot.aabb, v.clone()));
            }
        }
        let mut fresh = Octree::new(config);
        for (aabb, value) in pairs {
            fresh.insert(aabb, value);
        }
        self.inner = fresh;
    }

    /// Number of elements currently stored.
    pub fn len(&self) -> usize {
        self.inner.len()
    }

    /// Returns `true` when the map contains no elements.
    pub fn is_empty(&self) -> bool {
        self.inner.len() == 0
    }

    /// Iterate over all elements whose AABBs overlap `query`.
    pub fn query_aabb(&self, query: Aabb3D) -> impl Iterator<Item = &T> + '_ {
        let buf: SmallVec<[&T; 8]> = query::collect_aabb_smallvec(&self.inner, query);
        buf.into_iter()
    }

    /// Iterate over all elements whose AABBs overlap a sphere.
    pub fn query_sphere(&self, center: Vec3, radius: f32) -> impl Iterator<Item = &T> + '_ {
        let buf: SmallVec<[&T; 8]> = query::collect_sphere_smallvec(&self.inner, center, radius);
        buf.into_iter()
    }

    /// Iterate over all elements whose AABBs intersect `frustum`.
    pub fn query_frustum<'a>(&'a self, frustum: &Frustum) -> impl Iterator<Item = &'a T> + use<'a, T> {
        let buf: SmallVec<[&'a T; 8]> = query::collect_frustum_smallvec(&self.inner, frustum);
        buf.into_iter()
    }

    /// Append AABB-query results to `out`. Returns the number of results
    /// appended by this call (not the final length of `out`).
    pub fn query_aabb_into<'a>(&'a self, query: Aabb3D, out: &mut Vec<&'a T>) -> usize {
        let before = out.len();
        query::collect_aabb(&self.inner, query, out);
        out.len() - before
    }

    /// Append sphere-query results to `out`. Returns the number of results
    /// appended by this call.
    pub fn query_sphere_into<'a>(&'a self, center: Vec3, radius: f32, out: &mut Vec<&'a T>) -> usize {
        let before = out.len();
        query::collect_sphere(&self.inner, center, radius, out);
        out.len() - before
    }

    /// Append frustum-query results to `out`. Returns the number of results
    /// appended by this call.
    pub fn query_frustum_into<'a>(&'a self, frustum: &Frustum, out: &mut Vec<&'a T>) -> usize {
        let before = out.len();
        query::collect_frustum(&self.inner, frustum, out);
        out.len() - before
    }
}

#[cfg(test)]
#[path = "../tests/spatial_map/mod.rs"]
mod tests;
