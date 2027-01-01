//! Region-tree spatial maps: a quadtree for rectangle and circle queries in
//! 2D, an octree for AABB, sphere and frustum queries in 3D, both with point,
//! first-hit ray and nearest-element queries.
//!
//! The store keeps two parallel tables:
//!
//! - A slot table indexed by stable `u32`s — the indices `SpatialHandle`
//!   refers to. Each slot owns the element's bounds, value, generation, and
//!   the node currently holding it.
//! - A node table where every entry knows its bounds, depth, optional
//!   children, and the slot indices it currently holds.
//!
//! Insertion descends from the root and stops at the deepest node whose
//! single child fully contains the element. This is the standard non-loose
//! quadtree and octree placement strategy; elements straddling a center line
//! or plane stay at the parent. The tree in `tree.rs` is written once over
//! [`crate::space::Space`] and both maps wrap it.

#[cfg(test)]
use alloc::vec;
use alloc::vec::Vec;
use core::num::NonZeroU32;
use glam::{Vec2, Vec3};
use smallvec::SmallVec;

use crate::bvh_tree::RayHit;
use crate::handle::SpatialHandle;
use crate::kd_tree::{NearestResult2D, NearestResult3D};
use crate::space::{Space2D, Space3D};
use acacia_core::{Aabb3D, Frustum, Ray, Ray2D, Rect, Vector2, Vector3};

mod query;
mod tree;

use tree::RegionTree;

/// How many elements a leaf holds before it subdivides, unless told otherwise.
const DEFAULT_MAX_LEAF_ELEMENTS: NonZeroU32 = NonZeroU32::new(16).unwrap();

/// Configuration governing octree subdivision.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct SpatialMapConfig3D {
    /// World-space bounds of the root octant. Elements outside these bounds
    /// are stored at the root (not rejected, just not spatially pruned).
    pub bounds: Aabb3D,
    /// Maximum elements per leaf before subdivision is triggered. Default 16.
    pub max_leaf_elements: NonZeroU32,
    /// Maximum octree depth. Prevents infinite subdivision for tightly
    /// overlapping elements. Default 8.
    pub max_depth: u32,
}

impl SpatialMapConfig3D {
    /// This configuration with `bounds` as the root bounds.
    #[must_use]
    pub fn with_bounds(mut self, bounds: Aabb3D) -> Self {
        self.bounds = bounds;
        self
    }

    /// This configuration with leaves that hold `max_leaf_elements` elements
    /// before they subdivide.
    #[must_use]
    pub fn with_max_leaf_elements(mut self, max_leaf_elements: NonZeroU32) -> Self {
        self.max_leaf_elements = max_leaf_elements;
        self
    }

    /// This configuration with a tree at most `max_depth` levels deep.
    #[must_use]
    pub fn with_max_depth(mut self, max_depth: u32) -> Self {
        self.max_depth = max_depth;
        self
    }
}

impl Default for SpatialMapConfig3D {
    fn default() -> Self {
        Self {
            bounds: acacia_core::engine::aabb3d(Vec3::splat(-1024.0), Vec3::splat(1024.0)),
            max_leaf_elements: DEFAULT_MAX_LEAF_ELEMENTS,
            max_depth: 8,
        }
    }
}

/// An octree-backed spatial map.
///
/// Elements are stored with an AABB and queried by AABB overlap, sphere
/// overlap, or frustum containment. Handles are generational: a removed
/// element's slot may be reused later, and a stale handle gets `None` from
/// `remove` and `false` from `update`. `clear` makes every handle stale and
/// `rebuild` keeps them all.
pub struct SpatialMap3D<T> {
    inner: RegionTree<Space3D, T>,
}

impl<T: Clone> SpatialMap3D<T> {
    /// Create an empty spatial map with the given configuration.
    pub fn new(config: SpatialMapConfig3D) -> Self {
        Self {
            inner: RegionTree::new(config.bounds, config.max_leaf_elements.get(), config.max_depth),
        }
    }

    /// Create a spatial map holding `elements`.
    pub fn build(config: SpatialMapConfig3D, elements: impl IntoIterator<Item = (Aabb3D, T)>) -> Self {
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

    /// Update the AABB of an existing element. Returns whether the element was
    /// found: `false` for a stale handle, which changes nothing.
    pub fn update(&mut self, handle: SpatialHandle, new_aabb: Aabb3D) -> bool {
        self.inner.update(handle.index(), handle.generation(), new_aabb)
    }

    /// Remove all elements and reset the tree to a single root octant.
    /// Every handle from before is stale.
    pub fn clear(&mut self) {
        self.inner.clear();
    }

    /// Rebuild the entire octree from the current element set. Every handle
    /// stays good.
    pub fn rebuild(&mut self) {
        self.inner.rebuild();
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
        let buf: SmallVec<[&T; 8]> = query::collect_smallvec(&self.inner, &|b: &Aabb3D| b.intersects(&query));
        buf.into_iter()
    }

    /// Iterate over all elements whose AABBs overlap a sphere.
    pub fn query_sphere(&self, center: Vector3, radius: f32) -> impl Iterator<Item = &T> + '_ {
        let mut buf: SmallVec<[&T; 8]> = SmallVec::new();
        if radius >= 0.0 {
            buf = query::collect_smallvec(&self.inner, &|b: &Aabb3D| b.intersects_sphere(center, radius));
        }
        buf.into_iter()
    }

    /// Iterate over all elements whose AABBs intersect `frustum`.
    pub fn query_frustum<'a>(&'a self, frustum: &Frustum) -> impl Iterator<Item = &'a T> + use<'a, T> {
        let buf: SmallVec<[&'a T; 8]> = query::collect_smallvec(&self.inner, &|b: &Aabb3D| frustum.intersects_aabb(b));
        buf.into_iter()
    }

    /// Clear `out` and fill it with the AABB-query results. Returns how many there are.
    pub fn query_aabb_into<'a>(&'a self, query: Aabb3D, out: &mut Vec<&'a T>) -> usize {
        out.clear();
        query::collect(&self.inner, &|b: &Aabb3D| b.intersects(&query), out);
        out.len()
    }

    /// Clear `out` and fill it with the sphere-query results. Returns how many there are.
    pub fn query_sphere_into<'a>(&'a self, center: Vector3, radius: f32, out: &mut Vec<&'a T>) -> usize {
        out.clear();
        if radius >= 0.0 {
            query::collect(&self.inner, &|b: &Aabb3D| b.intersects_sphere(center, radius), out);
        }
        out.len()
    }

    /// Clear `out` and fill it with the frustum-query results. Returns how many there are.
    pub fn query_frustum_into<'a>(&'a self, frustum: &Frustum, out: &mut Vec<&'a T>) -> usize {
        out.clear();
        query::collect(&self.inner, &|b: &Aabb3D| frustum.intersects_aabb(b), out);
        out.len()
    }

    /// Iterate over all elements whose AABBs contain `point`, faces included.
    pub fn query_point(&self, point: Vector3) -> impl Iterator<Item = &T> + '_ {
        let buf: SmallVec<[&T; 8]> = query::collect_smallvec(&self.inner, &|b: &Aabb3D| b.contains_point(point));
        buf.into_iter()
    }

    /// Clear `out` and fill it with the point-query results. Returns how many there are.
    pub fn query_point_into<'a>(&'a self, point: Vector3, out: &mut Vec<&'a T>) -> usize {
        out.clear();
        query::collect(&self.inner, &|b: &Aabb3D| b.contains_point(point), out);
        out.len()
    }

    /// The first element a ray hits: the one whose AABB it enters soonest,
    /// within `max_distance`, 0 when it starts inside. `None` when it hits
    /// nothing, `direction` is zero or `max_distance` is not positive.
    pub fn raycast(&self, origin: Vector3, direction: Vector3, max_distance: f32) -> Option<RayHit<'_, T>> {
        if max_distance <= 0.0 {
            return None;
        }
        let ray = Ray::try_new(origin, direction)?;
        let (_, value, distance) = query::cheapest(&self.inner, &|b: &Aabb3D| ray.intersect_aabb(b), max_distance)?;
        Some(RayHit { value, distance })
    }

    /// The element nearest `point`: the one whose AABB comes closest, with
    /// the closest point of that AABB and its squared distance, 0 when the
    /// AABB contains `point`. `None` when the map is empty.
    pub fn nearest(&self, point: Vector3) -> Option<NearestResult3D<'_, T>> {
        let distance_sq = |b: &Aabb3D| Some(b.closest_point(point).distance_squared(point));
        let (bounds, value, distance_sq) = query::cheapest(&self.inner, &distance_sq, f32::INFINITY)?;
        Some(NearestResult3D {
            value,
            position: bounds.closest_point(point),
            distance_sq,
        })
    }
}

/// Configuration governing quadtree subdivision.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct SpatialMapConfig2D {
    /// World-space bounds of the root quadrant. Elements outside these bounds
    /// are stored at the root (not rejected, just not spatially pruned).
    pub bounds: Rect,
    /// Maximum elements per leaf before subdivision is triggered. Default 16.
    pub max_leaf_elements: NonZeroU32,
    /// Maximum quadtree depth. Prevents infinite subdivision for tightly
    /// overlapping elements. Default 8.
    pub max_depth: u32,
}

impl SpatialMapConfig2D {
    /// This configuration with `bounds` as the root bounds.
    #[must_use]
    pub fn with_bounds(mut self, bounds: Rect) -> Self {
        self.bounds = bounds;
        self
    }

    /// This configuration with leaves that hold `max_leaf_elements` elements
    /// before they subdivide.
    #[must_use]
    pub fn with_max_leaf_elements(mut self, max_leaf_elements: NonZeroU32) -> Self {
        self.max_leaf_elements = max_leaf_elements;
        self
    }

    /// This configuration with a tree at most `max_depth` levels deep.
    #[must_use]
    pub fn with_max_depth(mut self, max_depth: u32) -> Self {
        self.max_depth = max_depth;
        self
    }
}

impl Default for SpatialMapConfig2D {
    fn default() -> Self {
        Self {
            bounds: acacia_core::engine::rect_between(Vec2::splat(-1024.0), Vec2::splat(1024.0)),
            max_leaf_elements: DEFAULT_MAX_LEAF_ELEMENTS,
            max_depth: 8,
        }
    }
}

/// A quadtree-backed spatial map.
///
/// Elements are stored with a rectangle and queried by rectangle or circle
/// overlap. Handles are generational: a removed element's slot may be reused
/// later, and a stale handle gets `None` from `remove` and `false` from
/// `update`. `clear` makes every handle stale and `rebuild` keeps them all.
pub struct SpatialMap2D<T> {
    inner: RegionTree<Space2D, T>,
}

impl<T: Clone> SpatialMap2D<T> {
    /// Create an empty spatial map with the given configuration.
    pub fn new(config: SpatialMapConfig2D) -> Self {
        Self {
            inner: RegionTree::new(config.bounds, config.max_leaf_elements.get(), config.max_depth),
        }
    }

    /// Create a spatial map holding `elements`.
    pub fn build(config: SpatialMapConfig2D, elements: impl IntoIterator<Item = (Rect, T)>) -> Self {
        let mut map = Self::new(config);
        map.insert_batch(elements);
        map
    }

    /// Insert a single element. Returns a stable handle that can be used to
    /// remove or update the element.
    pub fn insert(&mut self, rect: Rect, value: T) -> SpatialHandle {
        let (index, generation) = self.inner.insert(rect, value);
        SpatialHandle::new(index, generation)
    }

    /// Insert a batch of elements. Equivalent to calling `insert` repeatedly.
    pub fn insert_batch(&mut self, elements: impl IntoIterator<Item = (Rect, T)>) {
        for (rect, value) in elements {
            self.insert(rect, value);
        }
    }

    /// Remove the element identified by `handle`. Returns the value, or `None`
    /// if the handle is stale.
    pub fn remove(&mut self, handle: SpatialHandle) -> Option<T> {
        self.inner.remove(handle.index(), handle.generation())
    }

    /// Update the rectangle of an existing element. Returns whether the
    /// element was found: `false` for a stale handle, which changes nothing.
    pub fn update(&mut self, handle: SpatialHandle, new_rect: Rect) -> bool {
        self.inner.update(handle.index(), handle.generation(), new_rect)
    }

    /// Remove all elements and reset the tree to a single root quadrant.
    /// Every handle from before is stale.
    pub fn clear(&mut self) {
        self.inner.clear();
    }

    /// Rebuild the entire quadtree from the current element set. Every handle
    /// stays good.
    pub fn rebuild(&mut self) {
        self.inner.rebuild();
    }

    /// Number of elements currently stored.
    pub fn len(&self) -> usize {
        self.inner.len()
    }

    /// Returns `true` when the map contains no elements.
    pub fn is_empty(&self) -> bool {
        self.inner.len() == 0
    }

    /// Iterate over all elements whose rectangles overlap `query`.
    pub fn query_rect(&self, query: Rect) -> impl Iterator<Item = &T> + '_ {
        let buf: SmallVec<[&T; 8]> = query::collect_smallvec(&self.inner, &|b: &Rect| b.intersects(query));
        buf.into_iter()
    }

    /// Iterate over all elements whose rectangles overlap a circle.
    pub fn query_circle(&self, center: Vector2, radius: f32) -> impl Iterator<Item = &T> + '_ {
        let mut buf: SmallVec<[&T; 8]> = SmallVec::new();
        if radius >= 0.0 {
            buf = query::collect_smallvec(&self.inner, &|b: &Rect| b.intersects_circle(center, radius));
        }
        buf.into_iter()
    }

    /// Clear `out` and fill it with the rectangle-query results. Returns how many there are.
    pub fn query_rect_into<'a>(&'a self, query: Rect, out: &mut Vec<&'a T>) -> usize {
        out.clear();
        query::collect(&self.inner, &|b: &Rect| b.intersects(query), out);
        out.len()
    }

    /// Clear `out` and fill it with the circle-query results. Returns how many there are.
    pub fn query_circle_into<'a>(&'a self, center: Vector2, radius: f32, out: &mut Vec<&'a T>) -> usize {
        out.clear();
        if radius >= 0.0 {
            query::collect(&self.inner, &|b: &Rect| b.intersects_circle(center, radius), out);
        }
        out.len()
    }

    /// Iterate over all elements whose rectangles contain `point`, edges
    /// included.
    pub fn query_point(&self, point: Vector2) -> impl Iterator<Item = &T> + '_ {
        let buf: SmallVec<[&T; 8]> = query::collect_smallvec(&self.inner, &|b: &Rect| b.contains(point));
        buf.into_iter()
    }

    /// Clear `out` and fill it with the point-query results. Returns how many there are.
    pub fn query_point_into<'a>(&'a self, point: Vector2, out: &mut Vec<&'a T>) -> usize {
        out.clear();
        query::collect(&self.inner, &|b: &Rect| b.contains(point), out);
        out.len()
    }

    /// The first element a ray hits: the one whose rectangle it enters
    /// soonest, within `max_distance`, 0 when it starts inside. `None` when it
    /// hits nothing, `direction` is zero or `max_distance` is not positive.
    pub fn raycast(&self, origin: Vector2, direction: Vector2, max_distance: f32) -> Option<RayHit<'_, T>> {
        if max_distance <= 0.0 {
            return None;
        }
        let ray = Ray2D::try_new(origin, direction)?;
        let (_, value, distance) = query::cheapest(&self.inner, &|b: &Rect| ray.intersect_rect(b), max_distance)?;
        Some(RayHit { value, distance })
    }

    /// The element nearest `point`: the one whose rectangle comes closest,
    /// with the closest point of that rectangle and its squared distance, 0
    /// when the rectangle contains `point`. `None` when the map is empty.
    pub fn nearest(&self, point: Vector2) -> Option<NearestResult2D<'_, T>> {
        let distance_sq = |b: &Rect| Some(b.closest_point(point).distance_squared(point));
        let (bounds, value, distance_sq) = query::cheapest(&self.inner, &distance_sq, f32::INFINITY)?;
        Some(NearestResult2D {
            value,
            position: bounds.closest_point(point),
            distance_sq,
        })
    }
}

#[cfg(test)]
#[path = "../tests/spatial_map/mod.rs"]
mod tests;
