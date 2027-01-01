//! Bounding volume hierarchies over rectangles in 2D and boxes in 3D, backed
//! by the `Bvh` of `parry2d` and `parry3d`.
//!
//! Storage layout mirrors the other collections in this crate: a slot table is
//! indexed by stable `u32`s — the indices that `BvhHandle` wraps. Each slot
//! owns the element's bounds, value, generation, and a live/dead flag. Free
//! slots are recycled via a LIFO free list; reuse bumps the generation so a
//! stale handle never aliases the new occupant. The store in `store.rs` and
//! the traversals in `query.rs` are written once over the private
//! `BvhSpace` in `parry.rs`, and both trees wrap them.
//!
//! Build once, query many: every `insert`, `remove`, and `update` triggers a
//! full rebuild of the underlying parry BVH. Queries can then assume the BVH
//! is in sync with the slot table and walk it without any extra bookkeeping.
//! This is intentional — tree quality matters more than mutation throughput
//! here, and an eager rebuild keeps query correctness trivial. Bulk loaders
//! should call `build` or `insert_batch`, which rebuild once.

use acacia_core::engine::{ToGlam, ToScript};
#[cfg(test)]
use alloc::vec;
use alloc::vec::Vec;
use glam::{Vec2, Vec3};
use smallvec::SmallVec;

use crate::handle::BvhHandle;
use crate::kd_tree::{NearestResult2D, NearestResult3D};
use crate::space::{Space2D, Space3D};
use acacia_core::{Aabb3D, Ray, Ray2D, Rect, Vector2, Vector3};

mod parry;
mod query;
mod store;

pub use query::RayHit;
use store::BvhStore;

/// Bounding volume hierarchy specialized for AABB / sphere / raycast queries.
///
/// Wraps `parry3d::partitioning::Bvh` and exposes a slot-and-handle interface
/// so games can mutate the tree without juggling parry's internal indices.
/// Mutating methods rebuild the underlying BVH eagerly; see the module-level
/// docs for the rationale.
pub struct BvhTree3D<T> {
    inner: BvhStore<Space3D, T>,
}

impl<T: Clone> Default for BvhTree3D<T> {
    fn default() -> Self {
        Self::empty()
    }
}

impl<T: Clone> BvhTree3D<T> {
    /// Build a BVH from a set of AABB-tagged elements.
    pub fn build(elements: impl IntoIterator<Item = (Aabb3D, T)>) -> Self {
        Self {
            inner: BvhStore::build(elements),
        }
    }

    /// Create an empty BVH. Queries return empty results.
    pub fn empty() -> Self {
        Self {
            inner: BvhStore::empty(),
        }
    }

    /// Rebuild the underlying parry BVH from the current live slots.
    ///
    /// All mutating methods already do this eagerly; the public method is
    /// kept for tests that want to assert
    /// rebuilds are idempotent.
    pub fn rebuild(&mut self) {
        self.inner.rebuild();
    }

    /// Insert a single element. Eagerly rebuilds the BVH.
    pub fn insert(&mut self, aabb: Aabb3D, value: T) -> BvhHandle {
        self.inner.insert(aabb, value)
    }

    /// Insert a batch of elements. Equivalent to `insert` per element but only
    /// rebuilds once at the end.
    pub fn insert_batch(&mut self, elements: impl IntoIterator<Item = (Aabb3D, T)>) {
        self.inner.insert_batch(elements);
    }

    /// Remove the element identified by `handle`. Returns the value or `None`
    /// if the handle is stale. Eagerly rebuilds the BVH on success.
    pub fn remove(&mut self, handle: BvhHandle) -> Option<T> {
        self.inner.remove(handle)
    }

    /// Update the AABB of an existing element. Silent no-op for stale handles.
    /// Eagerly rebuilds the BVH when the handle is valid.
    pub fn update(&mut self, handle: BvhHandle, new_aabb: Aabb3D) {
        self.inner.update(handle, new_aabb);
    }

    /// Remove all elements.
    pub fn clear(&mut self) {
        self.inner.clear();
    }

    /// Number of elements currently stored.
    pub fn len(&self) -> usize {
        self.inner.len()
    }

    /// Returns `true` when the tree contains no elements.
    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    /// Iterate over all elements whose AABBs overlap the query AABB.
    pub fn query_aabb(&self, query: Aabb3D) -> impl Iterator<Item = &T> + '_ {
        let mut buf: SmallVec<[&T; 8]> = SmallVec::new();
        query::overlapping(&self.inner, &query, |_| true, &mut buf);
        buf.into_iter()
    }

    /// Iterate over all elements whose AABBs overlap the query sphere.
    pub fn query_sphere(&self, center: Vector3, radius: f32) -> impl Iterator<Item = &T> + '_ {
        let mut buf: SmallVec<[&T; 8]> = SmallVec::new();
        self.collect_sphere(center.to_glam(), radius, &mut buf);
        buf.into_iter()
    }

    /// Append AABB-query results to `out`. Returns the number of results
    /// appended by this call.
    pub fn query_aabb_into<'a>(&'a self, query: Aabb3D, out: &mut Vec<&'a T>) -> usize {
        let before = out.len();
        query::overlapping(&self.inner, &query, |_| true, out);
        out.len() - before
    }

    /// Append sphere-query results to `out`. Returns the number of results
    /// appended by this call.
    pub fn query_sphere_into<'a>(&'a self, center: Vector3, radius: f32, out: &mut Vec<&'a T>) -> usize {
        let before = out.len();
        self.collect_sphere(center.to_glam(), radius, out);
        out.len() - before
    }

    /// Iterate over all elements whose AABBs contain `point`, faces included.
    pub fn query_point(&self, point: Vector3) -> impl Iterator<Item = &T> + '_ {
        self.query_aabb(acacia_core::engine::aabb3d(point.to_glam(), point.to_glam()))
    }

    /// Append point-query results to `out`. Returns the number of results
    /// appended by this call.
    pub fn query_point_into<'a>(&'a self, point: Vector3, out: &mut Vec<&'a T>) -> usize {
        self.query_aabb_into(acacia_core::engine::aabb3d(point.to_glam(), point.to_glam()), out)
    }

    /// The first element a ray hits: the one whose AABB it enters soonest,
    /// within `max_distance`, 0 when it starts inside. `None` when it hits
    /// nothing, `direction` is zero or `max_distance` is not positive.
    pub fn raycast(&self, origin: Vector3, direction: Vector3, max_distance: f32) -> Option<RayHit<'_, T>> {
        let ray = Ray::try_new(origin, direction)?;
        query::first_ray_hit(
            &self.inner,
            origin.to_glam(),
            ray.direction().to_glam(),
            max_distance,
            |b: &Aabb3D| ray.intersect_aabb(b),
        )
    }

    /// Cast a ray through the BVH and return all elements whose AABBs the ray
    /// intersects, ordered by ascending entry distance.
    pub fn raycast_all(
        &self,
        origin: Vector3,
        direction: Vector3,
        max_distance: f32,
    ) -> impl Iterator<Item = RayHit<'_, T>> {
        self.ray_hits(origin.to_glam(), direction.to_glam(), max_distance)
            .into_iter()
    }

    /// Append every element whose AABB the ray intersects to `out`, ordered
    /// by ascending entry distance, keeping what `out` already holds. Returns
    /// the number of hits appended by this call.
    pub fn raycast_all_into<'a>(
        &'a self,
        origin: Vector3,
        direction: Vector3,
        max_distance: f32,
        out: &mut Vec<RayHit<'a, T>>,
    ) -> usize {
        let before = out.len();
        out.extend(self.ray_hits(origin.to_glam(), direction.to_glam(), max_distance));
        out.len() - before
    }

    /// The element nearest `point`: the one whose AABB comes closest, with
    /// the closest point of that AABB and its squared distance, 0 when the
    /// AABB contains `point`. `None` when the tree is empty.
    pub fn nearest(&self, point: Vector3) -> Option<NearestResult3D<'_, T>> {
        let (value, position, distance_sq) = query::nearest(&self.inner, point.to_glam(), |b: &Aabb3D| {
            b.closest_point(point).to_glam()
        })?;
        Some(NearestResult3D {
            value,
            position: position.to_script(),
            distance_sq,
        })
    }

    /// Sphere query: parry prunes by the sphere's bounding box, then each
    /// element passes the exact sphere-against-box test. A negative radius
    /// finds nothing, and a NaN radius counts as 0.
    fn collect_sphere<'a>(&'a self, center: Vec3, radius: f32, out: &mut impl Extend<&'a T>) {
        if radius < 0.0 {
            return;
        }
        let r = radius.max(0.0);
        let bounds = acacia_core::engine::aabb3d(center - Vec3::splat(r), center + Vec3::splat(r));
        query::overlapping(
            &self.inner,
            &bounds,
            |b: &Aabb3D| b.intersects_sphere(center.to_script(), r),
            out,
        );
    }

    fn ray_hits(&self, origin: Vec3, direction: Vec3, max_distance: f32) -> Vec<RayHit<'_, T>> {
        let Some(ray) = Ray::try_new(origin.to_script(), direction.to_script()) else {
            return Vec::new();
        };
        query::ray_hits(
            &self.inner,
            origin,
            ray.direction().to_glam(),
            max_distance,
            |b: &Aabb3D| ray.intersect_aabb(b),
        )
    }
}

/// Bounding volume hierarchy over rectangles for rectangle, circle, point,
/// raycast and nearest queries.
///
/// Wraps `parry2d::partitioning::Bvh` with the slot-and-handle interface of
/// [`BvhTree3D`]. Mutating methods rebuild the underlying BVH eagerly; see
/// the module-level docs for the rationale.
pub struct BvhTree2D<T> {
    inner: BvhStore<Space2D, T>,
}

impl<T: Clone> Default for BvhTree2D<T> {
    fn default() -> Self {
        Self::empty()
    }
}

impl<T: Clone> BvhTree2D<T> {
    /// Build a BVH from a set of rectangle-tagged elements.
    pub fn build(elements: impl IntoIterator<Item = (Rect, T)>) -> Self {
        Self {
            inner: BvhStore::build(elements),
        }
    }

    /// Create an empty BVH. Queries return empty results.
    pub fn empty() -> Self {
        Self {
            inner: BvhStore::empty(),
        }
    }

    /// Rebuild the underlying parry BVH from the current live slots.
    ///
    /// All mutating methods already do this eagerly; the public method is
    /// kept for tests that want to assert rebuilds are idempotent.
    pub fn rebuild(&mut self) {
        self.inner.rebuild();
    }

    /// Insert a single element. Eagerly rebuilds the BVH.
    pub fn insert(&mut self, rect: Rect, value: T) -> BvhHandle {
        self.inner.insert(rect, value)
    }

    /// Insert a batch of elements. Equivalent to `insert` per element but only
    /// rebuilds once at the end.
    pub fn insert_batch(&mut self, elements: impl IntoIterator<Item = (Rect, T)>) {
        self.inner.insert_batch(elements);
    }

    /// Remove the element identified by `handle`. Returns the value or `None`
    /// if the handle is stale. Eagerly rebuilds the BVH on success.
    pub fn remove(&mut self, handle: BvhHandle) -> Option<T> {
        self.inner.remove(handle)
    }

    /// Update the rectangle of an existing element. Silent no-op for stale
    /// handles. Eagerly rebuilds the BVH when the handle is valid.
    pub fn update(&mut self, handle: BvhHandle, new_rect: Rect) {
        self.inner.update(handle, new_rect);
    }

    /// Remove all elements.
    pub fn clear(&mut self) {
        self.inner.clear();
    }

    /// Number of elements currently stored.
    pub fn len(&self) -> usize {
        self.inner.len()
    }

    /// Returns `true` when the tree contains no elements.
    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    /// Iterate over all elements whose rectangles overlap `query`.
    pub fn query_rect(&self, query: Rect) -> impl Iterator<Item = &T> + '_ {
        let mut buf: SmallVec<[&T; 8]> = SmallVec::new();
        query::overlapping(&self.inner, &query, |_| true, &mut buf);
        buf.into_iter()
    }

    /// Iterate over all elements whose rectangles overlap a circle.
    pub fn query_circle(&self, center: Vector2, radius: f32) -> impl Iterator<Item = &T> + '_ {
        let mut buf: SmallVec<[&T; 8]> = SmallVec::new();
        self.collect_circle(center.to_glam(), radius, &mut buf);
        buf.into_iter()
    }

    /// Append rectangle-query results to `out`. Returns the number of
    /// results appended by this call.
    pub fn query_rect_into<'a>(&'a self, query: Rect, out: &mut Vec<&'a T>) -> usize {
        let before = out.len();
        query::overlapping(&self.inner, &query, |_| true, out);
        out.len() - before
    }

    /// Append circle-query results to `out`. Returns the number of results
    /// appended by this call.
    pub fn query_circle_into<'a>(&'a self, center: Vector2, radius: f32, out: &mut Vec<&'a T>) -> usize {
        let before = out.len();
        self.collect_circle(center.to_glam(), radius, out);
        out.len() - before
    }

    /// Iterate over all elements whose rectangles contain `point`, edges
    /// included.
    pub fn query_point(&self, point: Vector2) -> impl Iterator<Item = &T> + '_ {
        self.query_rect(acacia_core::engine::rect_between(point.to_glam(), point.to_glam()))
    }

    /// Append point-query results to `out`. Returns the number of results
    /// appended by this call.
    pub fn query_point_into<'a>(&'a self, point: Vector2, out: &mut Vec<&'a T>) -> usize {
        self.query_rect_into(acacia_core::engine::rect_between(point.to_glam(), point.to_glam()), out)
    }

    /// The first element a ray hits: the one whose rectangle it enters
    /// soonest, within `max_distance`, 0 when it starts inside. `None` when it
    /// hits nothing, `direction` is zero or `max_distance` is not positive.
    pub fn raycast(&self, origin: Vector2, direction: Vector2, max_distance: f32) -> Option<RayHit<'_, T>> {
        let ray = Ray2D::try_new(origin, direction)?;
        query::first_ray_hit(
            &self.inner,
            origin.to_glam(),
            ray.direction().to_glam(),
            max_distance,
            |b: &Rect| ray.intersect_rect(b),
        )
    }

    /// Cast a ray through the BVH and return all elements whose rectangles
    /// the ray intersects, ordered by ascending entry distance.
    pub fn raycast_all(
        &self,
        origin: Vector2,
        direction: Vector2,
        max_distance: f32,
    ) -> impl Iterator<Item = RayHit<'_, T>> {
        self.ray_hits(origin.to_glam(), direction.to_glam(), max_distance)
            .into_iter()
    }

    /// Append every element whose rectangle the ray intersects to `out`,
    /// ordered by ascending entry distance, keeping what `out` already holds.
    /// Returns the number of hits appended by this call.
    pub fn raycast_all_into<'a>(
        &'a self,
        origin: Vector2,
        direction: Vector2,
        max_distance: f32,
        out: &mut Vec<RayHit<'a, T>>,
    ) -> usize {
        let before = out.len();
        out.extend(self.ray_hits(origin.to_glam(), direction.to_glam(), max_distance));
        out.len() - before
    }

    /// The element nearest `point`: the one whose rectangle comes closest,
    /// with the closest point of that rectangle and its squared distance, 0
    /// when the rectangle contains `point`. `None` when the tree is empty.
    pub fn nearest(&self, point: Vector2) -> Option<NearestResult2D<'_, T>> {
        let (value, position, distance_sq) = query::nearest(&self.inner, point.to_glam(), |b: &Rect| {
            b.closest_point(point).to_glam()
        })?;
        Some(NearestResult2D {
            value,
            position: position.to_script(),
            distance_sq,
        })
    }

    /// Circle query: parry prunes by the circle's bounding rectangle, then
    /// each element passes the exact circle-against-rectangle test. A
    /// negative radius finds nothing, and a NaN radius counts as 0.
    fn collect_circle<'a>(&'a self, center: Vec2, radius: f32, out: &mut impl Extend<&'a T>) {
        if radius < 0.0 {
            return;
        }
        let r = radius.max(0.0);
        let bounds = acacia_core::engine::rect_between(center - Vec2::splat(r), center + Vec2::splat(r));
        query::overlapping(
            &self.inner,
            &bounds,
            |b: &Rect| b.intersects_circle(center.to_script(), r),
            out,
        );
    }

    fn ray_hits(&self, origin: Vec2, direction: Vec2, max_distance: f32) -> Vec<RayHit<'_, T>> {
        let Some(ray) = Ray2D::try_new(origin.to_script(), direction.to_script()) else {
            return Vec::new();
        };
        query::ray_hits(
            &self.inner,
            origin,
            ray.direction().to_glam(),
            max_distance,
            |b: &Rect| ray.intersect_rect(b),
        )
    }
}

#[cfg(test)]
#[path = "../tests/bvh_tree/mod.rs"]
mod tests;
