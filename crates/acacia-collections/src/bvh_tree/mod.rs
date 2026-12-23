//! Bounding volume hierarchy backed by `parry3d::partitioning::Bvh`.
//!
//! Storage layout mirrors the other collections in this crate: a slot table is
//! indexed by stable `u32`s — the indices that `BvhHandle` wraps. Each slot
//! owns the element's AABB, value, generation, and a live/dead flag. Free
//! slots are recycled via a LIFO free list; reuse bumps the generation so a
//! stale handle never aliases the new occupant.
//!
//! Build once, query many: every `insert`, `remove`, and `update` triggers a
//! full rebuild of the underlying parry BVH. Queries can then assume the BVH
//! is in sync with the slot table and walk it without any extra bookkeeping.
//! This is intentional — tree quality matters more than mutation throughput
//! here, and an eager rebuild keeps query correctness trivial. Bulk loaders
//! should call `build` (single rebuild) or `insert_batch` followed by manual
//! `rebuild` if the batch helper is ever optimized to defer.

#[cfg(test)]
use alloc::vec;
use alloc::vec::Vec;
use glam::Vec3;
use parry3d::partitioning::{Bvh, BvhBuildStrategy};
use smallvec::SmallVec;

use crate::handle::BvhHandle;
use crate::kd_tree::NearestResult3D;
use acacia_core::Aabb3D;

mod query;

pub use query::RayHit;

/// One stored element. Slots are addressed by stable `u32` indices so that
/// `BvhHandle` survives reuse of unrelated slots.
pub(crate) struct Slot<T> {
    pub(crate) aabb: Aabb3D,
    pub(crate) value: Option<T>,
    pub(crate) generation: u32,
    pub(crate) alive: bool,
}

/// Bounding volume hierarchy specialized for AABB / sphere / raycast queries.
///
/// Wraps `parry3d::partitioning::Bvh` and exposes a slot-and-handle interface
/// so games can mutate the tree without juggling parry's internal indices.
/// Mutating methods rebuild the underlying BVH eagerly; see the module-level
/// docs for the rationale.
pub struct BvhTree3D<T> {
    bvh: Bvh,
    slots: Vec<Slot<T>>,
    free_slots: Vec<u32>,
    live: usize,
    /// Maps the compact leaf key handed to parry during the last rebuild back to
    /// the stable slot index. Index `k` (the parry leaf key) holds the slot that
    /// the `k`-th live element occupies. See [`BvhTree3D::rebuild_bvh`].
    leaf_to_slot: Vec<u32>,
}

impl<T: Clone> Default for BvhTree3D<T> {
    fn default() -> Self {
        Self::empty()
    }
}

impl<T: Clone> BvhTree3D<T> {
    /// Build a BVH from a set of AABB-tagged elements.
    pub fn build(elements: impl IntoIterator<Item = (Aabb3D, T)>) -> Self {
        let mut tree = Self::empty();
        for (aabb, value) in elements {
            tree.push_slot(aabb, value);
        }
        tree.rebuild_bvh();
        tree
    }

    /// Create an empty BVH. Queries return empty results.
    pub fn empty() -> Self {
        Self {
            bvh: Bvh::new(),
            slots: Vec::new(),
            free_slots: Vec::new(),
            live: 0,
            leaf_to_slot: Vec::new(),
        }
    }

    /// Rebuild the underlying parry BVH from the current live slots.
    ///
    /// All mutating methods already do this eagerly; the public method is
    /// kept for tests that want to assert
    /// rebuilds are idempotent.
    pub fn rebuild(&mut self) {
        self.rebuild_bvh();
    }

    /// Insert a single element. Eagerly rebuilds the BVH.
    pub fn insert(&mut self, aabb: Aabb3D, value: T) -> BvhHandle {
        let (index, generation) = self.push_slot(aabb, value);
        self.rebuild_bvh();
        BvhHandle::new(index, generation)
    }

    /// Insert a batch of elements. Equivalent to `insert` per element but only
    /// rebuilds once at the end.
    pub fn insert_batch(&mut self, elements: impl IntoIterator<Item = (Aabb3D, T)>) {
        let mut any = false;
        for (aabb, value) in elements {
            self.push_slot(aabb, value);
            any = true;
        }
        if any {
            self.rebuild_bvh();
        }
    }

    /// Remove the element identified by `handle`. Returns the value or `None`
    /// if the handle is stale. Eagerly rebuilds the BVH on success.
    pub fn remove(&mut self, handle: BvhHandle) -> Option<T> {
        let idx = handle.index() as usize;
        let slot = self.slots.get_mut(idx)?;
        if !slot.alive || slot.generation != handle.generation() {
            return None;
        }
        let value = slot.value.take();
        slot.alive = false;
        self.free_slots.push(handle.index());
        self.live -= 1;
        self.rebuild_bvh();
        value
    }

    /// Update the AABB of an existing element. Silent no-op for stale handles.
    /// Eagerly rebuilds the BVH when the handle is valid.
    pub fn update(&mut self, handle: BvhHandle, new_aabb: Aabb3D) {
        let idx = handle.index() as usize;
        let Some(slot) = self.slots.get_mut(idx) else {
            return;
        };
        if !slot.alive || slot.generation != handle.generation() {
            return;
        }
        slot.aabb = new_aabb;
        self.rebuild_bvh();
    }

    /// Remove all elements.
    pub fn clear(&mut self) {
        self.slots.clear();
        self.free_slots.clear();
        self.live = 0;
        self.bvh = Bvh::new();
        self.leaf_to_slot.clear();
    }

    /// Number of elements currently stored.
    pub fn len(&self) -> usize {
        self.live
    }

    /// Returns `true` when the tree contains no elements.
    pub fn is_empty(&self) -> bool {
        self.live == 0
    }

    /// Iterate over all elements whose AABBs overlap the query AABB.
    pub fn query_aabb(&self, query: Aabb3D) -> impl Iterator<Item = &T> + '_ {
        let buf: SmallVec<[&T; 8]> = query::collect_aabb_smallvec(self, query);
        buf.into_iter()
    }

    /// Iterate over all elements whose AABBs overlap the query sphere.
    pub fn query_sphere(&self, center: Vec3, radius: f32) -> impl Iterator<Item = &T> + '_ {
        let buf: SmallVec<[&T; 8]> = query::collect_sphere_smallvec(self, center, radius);
        buf.into_iter()
    }

    /// Append AABB-query results to `out`. Returns the number of results
    /// appended by this call.
    pub fn query_aabb_into<'a>(&'a self, query: Aabb3D, out: &mut Vec<&'a T>) -> usize {
        let before = out.len();
        query::collect_aabb(self, query, out);
        out.len() - before
    }

    /// Append sphere-query results to `out`. Returns the number of results
    /// appended by this call.
    pub fn query_sphere_into<'a>(&'a self, center: Vec3, radius: f32, out: &mut Vec<&'a T>) -> usize {
        let before = out.len();
        out.extend(query::collect_sphere_smallvec(self, center, radius));
        out.len() - before
    }

    /// Iterate over all elements whose AABBs contain `point`, faces included.
    pub fn query_point(&self, point: Vec3) -> impl Iterator<Item = &T> + '_ {
        self.query_aabb(Aabb3D::from_min_max(point, point))
    }

    /// Append point-query results to `out`. Returns the number of results
    /// appended by this call.
    pub fn query_point_into<'a>(&'a self, point: Vec3, out: &mut Vec<&'a T>) -> usize {
        self.query_aabb_into(Aabb3D::from_min_max(point, point), out)
    }

    /// The first element a ray hits: the one whose AABB it enters soonest,
    /// within `max_distance` in multiples of `direction`, 0 when it starts
    /// inside. `None` when it hits nothing, `direction` is zero or
    /// `max_distance` is not positive.
    pub fn raycast(&self, origin: Vec3, direction: Vec3, max_distance: f32) -> Option<RayHit<'_, T>> {
        query::first_ray_hit(self, origin, direction, max_distance)
    }

    /// Cast a ray through the BVH and return all elements whose AABBs the ray
    /// intersects, ordered by ascending entry distance.
    pub fn raycast_all(&self, origin: Vec3, direction: Vec3, max_distance: f32) -> impl Iterator<Item = RayHit<'_, T>> {
        query::raycast_hits(self, origin, direction, max_distance)
    }

    /// Append every element whose AABB the ray intersects to `out`, ordered
    /// by ascending entry distance, keeping what `out` already holds. Returns
    /// the number of hits appended by this call.
    pub fn raycast_all_into<'a>(
        &'a self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        out: &mut Vec<RayHit<'a, T>>,
    ) -> usize {
        let before = out.len();
        out.extend(query::raycast_hits(self, origin, direction, max_distance));
        out.len() - before
    }

    /// The element nearest `point`: the one whose AABB comes closest, with
    /// the closest point of that AABB and its squared distance, 0 when the
    /// AABB contains `point`. `None` when the tree is empty.
    pub fn nearest(&self, point: Vec3) -> Option<NearestResult3D<'_, T>> {
        query::nearest(self, point)
    }

    // ----- internal helpers shared with the query module -------------------

    /// Allocate a slot (recycling a free one when available) and stash the
    /// AABB/value. Returns `(index, generation)`. Does **not** rebuild the
    /// BVH — the caller is responsible for that.
    fn push_slot(&mut self, aabb: Aabb3D, value: T) -> (u32, u32) {
        self.live += 1;
        if let Some(idx) = self.free_slots.pop() {
            let slot = &mut self.slots[idx as usize];
            slot.generation = slot.generation.wrapping_add(1);
            slot.aabb = aabb;
            slot.value = Some(value);
            slot.alive = true;
            (idx, slot.generation)
        } else {
            let idx = self.slots.len() as u32;
            self.slots.push(Slot {
                aabb,
                value: Some(value),
                generation: 0,
                alive: true,
            });
            (idx, 0)
        }
    }

    fn rebuild_bvh(&mut self) {
        if self.live == 0 {
            self.bvh = Bvh::new();
            self.leaf_to_slot.clear();
            return;
        }
        // Feed parry *compact* leaf keys `0..live`, not the sparse slot indices.
        // `Bvh::from_iter`'s 1- and 2-leaf fast paths assume contiguous keys
        // starting at 0 (they write `leaf_node_indices[0]`/`[1]` regardless of
        // the keys actually inserted), and parry sizes its internal `VecMap` by
        // the maximum key. Passing a sparse slot index there panics ("key not
        // present") when only one or two elements survive, and bloats the map
        // otherwise. `leaf_to_slot` records key -> slot so queries can recover
        // the stable slot the element lives in.
        let mut leaf_to_slot: Vec<u32> = Vec::with_capacity(self.live);
        let mut leaves = Vec::with_capacity(self.live);
        for (slot_idx, slot) in self.slots.iter().enumerate() {
            if slot.alive {
                leaves.push((leaf_to_slot.len(), query::to_parry_aabb(&slot.aabb)));
                leaf_to_slot.push(slot_idx as u32);
            }
        }
        self.bvh = Bvh::from_iter(BvhBuildStrategy::default(), leaves);
        self.leaf_to_slot = leaf_to_slot;
    }

    /// Resolve a parry leaf key (compact, assigned during the last rebuild) to
    /// its live slot. Returns `None` if the key is outside the current rebuild
    /// or the slot is no longer alive.
    pub(super) fn leaf_slot(&self, leaf_key: u32) -> Option<&Slot<T>> {
        let slot_idx = *self.leaf_to_slot.get(leaf_key as usize)?;
        self.slots.get(slot_idx as usize).filter(|s| s.alive)
    }
}

#[cfg(test)]
#[path = "../tests/bvh_tree/mod.rs"]
mod tests;
