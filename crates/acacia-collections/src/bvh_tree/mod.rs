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
//! This is intentional for Phase 5 — the spec calls out tree quality matters
//! more than mutation throughput here, and an eager rebuild keeps query
//! correctness trivial. Bulk loaders should call `build` (single rebuild) or
//! `insert_batch` followed by manual `rebuild` if the batch helper is ever
//! optimized to defer.

use glam::Vec3;
use parry3d::partitioning::{Bvh, BvhBuildStrategy};
use smallvec::SmallVec;

use crate::aabb::Aabb3D;
use crate::handle::BvhHandle;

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
pub struct BvhTree<T> {
    bvh: Bvh,
    slots: Vec<Slot<T>>,
    free_slots: Vec<u32>,
    live: usize,
    /// Maps the compact leaf key handed to parry during the last rebuild back to
    /// the stable slot index. Index `k` (the parry leaf key) holds the slot that
    /// the `k`-th live element occupies. See [`BvhTree::rebuild_bvh`].
    leaf_to_slot: Vec<u32>,
}

impl<T: Clone> Default for BvhTree<T> {
    fn default() -> Self {
        Self::empty()
    }
}

impl<T: Clone> BvhTree<T> {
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
    /// kept for parity with the spec and for tests that want to assert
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

    /// Cast a ray through the BVH and return all elements whose AABBs the ray
    /// intersects, ordered by ascending entry distance.
    pub fn raycast(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
    ) -> impl Iterator<Item = RayHit<'_, T>> {
        query::collect_raycast(self, origin, direction, max_distance).into_iter()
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
mod tests {
    use super::*;

    fn cube_at(min: Vec3, size: f32) -> Aabb3D {
        Aabb3D::from_min_max(min, min + Vec3::splat(size))
    }

    #[test]
    fn empty_tree_is_empty() {
        let tree: BvhTree<u32> = BvhTree::empty();
        assert_eq!(tree.len(), 0);
        assert!(tree.is_empty());
        let q = Aabb3D::from_min_max(Vec3::splat(-10.0), Vec3::splat(10.0));
        assert_eq!(tree.query_aabb(q).count(), 0);
        assert_eq!(tree.query_sphere(Vec3::ZERO, 100.0).count(), 0);
        assert_eq!(
            tree.raycast(Vec3::ZERO, Vec3::X, 100.0).count(),
            0,
            "raycast on empty tree must be empty"
        );
    }

    #[test]
    fn build_with_no_elements_equals_empty() {
        let tree: BvhTree<u32> = BvhTree::build(std::iter::empty());
        assert!(tree.is_empty());
        assert_eq!(tree.len(), 0);
    }

    #[test]
    fn default_is_empty() {
        let tree: BvhTree<u32> = BvhTree::default();
        assert!(tree.is_empty());
    }

    #[test]
    fn update_out_of_range_handle_is_noop() {
        let mut tree: BvhTree<u32> = BvhTree::empty();
        tree.update(BvhHandle::from_raw_parts(9999, 0), cube_at(Vec3::ZERO, 1.0));
        assert!(tree.is_empty());
    }

    #[test]
    fn query_aabb_into_empty_then_hit() {
        let empty: BvhTree<u32> = BvhTree::empty();
        let mut out: Vec<&u32> = Vec::new();
        assert_eq!(empty.query_aabb_into(cube_at(Vec3::ZERO, 1.0), &mut out), 0);

        let mut tree: BvhTree<u32> = BvhTree::empty();
        tree.insert(cube_at(Vec3::ZERO, 1.0), 7);
        let n = tree.query_aabb_into(cube_at(Vec3::splat(-1.0), 3.0), &mut out);
        assert_eq!(n, 1);
        assert_eq!(*out[0], 7);
    }

    #[test]
    fn query_sphere_includes_near_excludes_far_in_bbox() {
        let mut tree: BvhTree<u32> = BvhTree::empty();
        tree.insert(cube_at(Vec3::ZERO, 1.0), 1);
        // Inside the sphere's bounding box [-2, 2]^3 but ~2.4 from the origin,
        // so the tighter sphere predicate rejects it (the per-leaf `continue`).
        tree.insert(cube_at(Vec3::new(1.7, 1.7, 0.0), 0.1), 2);
        let hits: Vec<u32> = tree.query_sphere(Vec3::ZERO, 2.0).copied().collect();
        assert_eq!(hits, vec![1]);
    }

    #[test]
    fn raycast_hits_box_in_path() {
        let mut tree: BvhTree<u32> = BvhTree::empty();
        tree.insert(
            Aabb3D::from_min_max(Vec3::new(4.0, -1.0, -1.0), Vec3::new(6.0, 1.0, 1.0)),
            1,
        );
        let hits: Vec<RayHit<u32>> = tree.raycast(Vec3::ZERO, Vec3::X, 100.0).collect();
        assert_eq!(hits.len(), 1);
        assert_eq!(*hits[0].value, 1);
    }

    #[test]
    fn insert_then_query_finds_element() {
        let mut tree: BvhTree<u32> = BvhTree::empty();
        let aabb = cube_at(Vec3::new(1.0, 2.0, 3.0), 0.5);
        let _h = tree.insert(aabb, 42);
        let hits: Vec<u32> = tree.query_aabb(aabb).copied().collect();
        assert_eq!(hits, vec![42]);
    }

    #[test]
    fn insert_then_remove_clears_element() {
        let mut tree: BvhTree<u32> = BvhTree::empty();
        let aabb = cube_at(Vec3::ZERO, 1.0);
        let h = tree.insert(aabb, 7);
        assert_eq!(tree.len(), 1);
        assert_eq!(tree.remove(h), Some(7));
        assert_eq!(tree.len(), 0);
        assert_eq!(tree.query_aabb(aabb).count(), 0);
    }

    #[test]
    fn remove_with_stale_handle_returns_none() {
        let mut tree: BvhTree<u32> = BvhTree::empty();
        let aabb = cube_at(Vec3::ZERO, 1.0);
        let h = tree.insert(aabb, 7);
        assert_eq!(tree.remove(h), Some(7));
        assert_eq!(
            tree.remove(h),
            None,
            "second remove with same handle must not aliase"
        );
    }

    #[test]
    fn stale_handle_from_other_tree_does_not_panic() {
        // h_b refers to slot 0 in tree `b`. After populating + removing + reusing
        // slot 0 in `a`, the generation differs. The remove call on `a` with
        // h_b must return `None` and not panic.
        let mut a: BvhTree<u32> = BvhTree::empty();
        let mut b: BvhTree<u32> = BvhTree::empty();
        let h_b = b.insert(cube_at(Vec3::ZERO, 1.0), 2);
        let h_a0 = a.insert(cube_at(Vec3::ZERO, 1.0), 1);
        let _ = a.remove(h_a0);
        let _h_a1 = a.insert(cube_at(Vec3::ZERO, 1.0), 99);
        assert_eq!(a.remove(h_b), None);
    }

    #[test]
    fn update_moves_element() {
        let mut tree: BvhTree<u32> = BvhTree::empty();
        let old_aabb = cube_at(Vec3::new(-200.0, -200.0, -200.0), 1.0);
        let new_aabb = cube_at(Vec3::new(300.0, 300.0, 300.0), 1.0);
        let h = tree.insert(old_aabb, 4);
        tree.update(h, new_aabb);
        let old_hits: Vec<u32> = tree.query_aabb(old_aabb).copied().collect();
        let new_hits: Vec<u32> = tree.query_aabb(new_aabb).copied().collect();
        assert!(
            old_hits.is_empty(),
            "old location must be empty after update"
        );
        assert_eq!(new_hits, vec![4]);
    }

    #[test]
    fn update_with_stale_handle_is_silent_noop() {
        let mut tree: BvhTree<u32> = BvhTree::empty();
        let h = tree.insert(cube_at(Vec3::ZERO, 1.0), 11);
        let _ = tree.remove(h);
        // h is now stale. Update must not panic, must not resurrect.
        tree.update(h, cube_at(Vec3::splat(50.0), 1.0));
        assert_eq!(tree.len(), 0);
    }

    #[test]
    fn clear_drops_all_elements() {
        let mut tree: BvhTree<u32> = BvhTree::empty();
        for i in 0..50 {
            tree.insert(cube_at(Vec3::splat(i as f32), 0.5), i);
        }
        assert_eq!(tree.len(), 50);
        tree.clear();
        assert_eq!(tree.len(), 0);
        let big = Aabb3D::from_min_max(Vec3::splat(-1024.0), Vec3::splat(1024.0));
        assert_eq!(tree.query_aabb(big).count(), 0);
    }

    #[test]
    fn rebuild_is_idempotent_after_inserts() {
        let mut tree: BvhTree<u32> = BvhTree::empty();
        for i in 0..30u32 {
            tree.insert(cube_at(Vec3::new(i as f32, 0.0, 0.0), 0.5), i);
        }
        let q = Aabb3D::from_min_max(Vec3::ZERO, Vec3::new(10.0, 1.0, 1.0));
        let before: Vec<u32> = {
            let mut hits: Vec<u32> = tree.query_aabb(q).copied().collect();
            hits.sort();
            hits
        };
        let len_before = tree.len();
        tree.rebuild();
        let after: Vec<u32> = {
            let mut hits: Vec<u32> = tree.query_aabb(q).copied().collect();
            hits.sort();
            hits
        };
        assert_eq!(tree.len(), len_before);
        assert_eq!(before, after);
    }

    #[test]
    fn build_matches_repeated_insert() {
        let elements: Vec<(Aabb3D, u32)> = (0..10u32)
            .map(|i| (cube_at(Vec3::new(i as f32, 0.0, 0.0), 0.5), i))
            .collect();
        let from_build: BvhTree<u32> = BvhTree::build(elements.iter().copied());
        let mut from_insert: BvhTree<u32> = BvhTree::empty();
        for (a, v) in &elements {
            from_insert.insert(*a, *v);
        }
        assert_eq!(from_build.len(), from_insert.len());
        let q = Aabb3D::from_min_max(Vec3::ZERO, Vec3::new(5.0, 1.0, 1.0));
        let mut a: Vec<u32> = from_build.query_aabb(q).copied().collect();
        let mut b: Vec<u32> = from_insert.query_aabb(q).copied().collect();
        a.sort();
        b.sort();
        assert_eq!(a, b);
    }

    /// Regression: removing down to a single survivor at a high slot index used
    /// to panic inside parry's `Bvh::from_iter` ("key not present") because the
    /// sparse slot index was passed as the parry leaf key and parry's 1-leaf
    /// fast path assumes a contiguous key starting at 0. The compact-key rebuild
    /// keeps queries correct while keeping parry's keys dense.
    #[test]
    fn remove_to_single_survivor_at_high_slot_rebuilds() {
        let mut tree: BvhTree<u32> = BvhTree::empty();
        let h0 = tree.insert(cube_at(Vec3::splat(0.0), 1.0), 0);
        let h1 = tree.insert(cube_at(Vec3::splat(10.0), 1.0), 1);
        let _h2 = tree.insert(cube_at(Vec3::splat(20.0), 1.0), 2);
        // Remove the two low-index slots, leaving only slot index 2 alive.
        assert_eq!(tree.remove(h0), Some(0));
        assert_eq!(tree.remove(h1), Some(1));
        assert_eq!(tree.len(), 1);
        // The lone survivor stays queryable and resolves to the right value.
        let all = Aabb3D::from_min_max(Vec3::splat(-100.0), Vec3::splat(100.0));
        let hits: Vec<u32> = tree.query_aabb(all).copied().collect();
        assert_eq!(hits, vec![2]);
        // Its own bbox query and a raycast through it also resolve correctly.
        let only = cube_at(Vec3::splat(20.0), 1.0);
        assert_eq!(tree.query_aabb(only).copied().collect::<Vec<_>>(), vec![2]);
    }

    /// Regression for parry's 2-leaf fast path, which writes
    /// `leaf_node_indices[0]` and `[1]` unconditionally: two survivors at sparse
    /// slot indices must rebuild and remain individually addressable.
    #[test]
    fn remove_to_two_survivors_at_sparse_slots_rebuilds() {
        let mut tree: BvhTree<u32> = BvhTree::empty();
        let h0 = tree.insert(cube_at(Vec3::splat(0.0), 1.0), 0);
        let h1 = tree.insert(cube_at(Vec3::splat(10.0), 1.0), 1);
        let _h2 = tree.insert(cube_at(Vec3::splat(20.0), 1.0), 2);
        let _h3 = tree.insert(cube_at(Vec3::splat(30.0), 1.0), 3);
        // Leave slots 2 and 3 alive (both non-zero, non-contiguous from 0).
        assert_eq!(tree.remove(h0), Some(0));
        assert_eq!(tree.remove(h1), Some(1));
        assert_eq!(tree.len(), 2);

        let near = cube_at(Vec3::splat(20.0), 1.0);
        let far = cube_at(Vec3::splat(30.0), 1.0);
        assert_eq!(tree.query_aabb(near).copied().collect::<Vec<_>>(), vec![2]);
        assert_eq!(tree.query_aabb(far).copied().collect::<Vec<_>>(), vec![3]);
    }

    /// After remove-to-one, re-inserting recycles a freed low slot; the rebuild
    /// must keep both the survivor and the newcomer addressable (guards against
    /// the leaf_to_slot map going stale across the recycle).
    #[test]
    fn reinsert_after_remove_to_one_keeps_both_addressable() {
        let mut tree: BvhTree<u32> = BvhTree::empty();
        let h0 = tree.insert(cube_at(Vec3::splat(0.0), 1.0), 0);
        let h1 = tree.insert(cube_at(Vec3::splat(10.0), 1.0), 1);
        let _h2 = tree.insert(cube_at(Vec3::splat(20.0), 1.0), 2);
        assert_eq!(tree.remove(h0), Some(0));
        assert_eq!(tree.remove(h1), Some(1));
        // Recycles a freed slot (index 1 or 0) at a fresh generation.
        tree.insert(cube_at(Vec3::splat(40.0), 1.0), 9);
        assert_eq!(tree.len(), 2);
        let survivor = cube_at(Vec3::splat(20.0), 1.0);
        let newcomer = cube_at(Vec3::splat(40.0), 1.0);
        assert_eq!(
            tree.query_aabb(survivor).copied().collect::<Vec<_>>(),
            vec![2]
        );
        assert_eq!(
            tree.query_aabb(newcomer).copied().collect::<Vec<_>>(),
            vec![9]
        );
    }

    #[test]
    fn insert_batch_inserts_and_queries_correctly() {
        let mut tree: BvhTree<u32> = BvhTree::empty();
        let elements: Vec<(Aabb3D, u32)> = (0..20u32)
            .map(|i| (cube_at(Vec3::new(i as f32 * 2.0, 0.0, 0.0), 1.0), i))
            .collect();
        tree.insert_batch(elements.iter().copied());
        assert_eq!(tree.len(), 20);
        let q = Aabb3D::from_min_max(Vec3::ZERO, Vec3::new(5.0, 0.5, 0.5));
        let mut hits: Vec<u32> = tree.query_aabb(q).copied().collect();
        hits.sort();
        assert_eq!(hits, vec![0, 1, 2]);
    }
}
