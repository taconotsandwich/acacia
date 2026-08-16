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

use glam::Vec3;
use smallvec::SmallVec;

use crate::aabb::{Aabb3D, Frustum};
use crate::handle::SpatialHandle;

mod octree;
mod query;

use octree::Octree;

/// Configuration governing octree subdivision.
#[derive(Clone, Copy, Debug)]
pub struct SpatialMapConfig {
    /// World-space bounds of the root octant. Elements outside these bounds
    /// are stored at the root (not rejected, just not spatially pruned).
    pub bounds: Aabb3D,
    /// Maximum elements per leaf before subdivision is triggered. Default 16.
    pub max_leaf_elements: u32,
    /// Maximum octree depth. Prevents infinite subdivision for tightly
    /// overlapping elements. Default 8.
    pub max_depth: u32,
}

impl Default for SpatialMapConfig {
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
pub struct SpatialMap<T> {
    inner: Octree<T>,
}

impl<T: Clone> SpatialMap<T> {
    /// Create an empty spatial map with the given configuration.
    pub fn new(config: SpatialMapConfig) -> Self {
        Self {
            inner: Octree::new(config),
        }
    }

    /// Create a spatial map and bulk-insert all elements.
    pub fn from_iter(
        config: SpatialMapConfig,
        elements: impl IntoIterator<Item = (Aabb3D, T)>,
    ) -> Self {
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
        self.inner
            .update(handle.index(), handle.generation(), new_aabb);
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
    pub fn query_frustum<'a>(&'a self, frustum: &Frustum) -> impl Iterator<Item = &'a T> {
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
    pub fn query_sphere_into<'a>(
        &'a self,
        center: Vec3,
        radius: f32,
        out: &mut Vec<&'a T>,
    ) -> usize {
        let before = out.len();
        query::collect_sphere(&self.inner, center, radius, out);
        out.len() - before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube_at(min: Vec3, size: f32) -> Aabb3D {
        Aabb3D::from_min_max(min, min + Vec3::splat(size))
    }

    #[test]
    fn empty_map_is_empty() {
        let map: SpatialMap<u32> = SpatialMap::new(SpatialMapConfig::default());
        assert_eq!(map.len(), 0);
        assert!(map.is_empty());
        let q = Aabb3D::from_min_max(Vec3::splat(-10.0), Vec3::splat(10.0));
        assert_eq!(map.query_aabb(q).count(), 0);
        assert_eq!(map.query_sphere(Vec3::ZERO, 100.0).count(), 0);
    }

    #[test]
    fn insert_then_query_finds_element() {
        let mut map: SpatialMap<u32> = SpatialMap::new(SpatialMapConfig::default());
        let aabb = cube_at(Vec3::new(1.0, 2.0, 3.0), 0.5);
        let _h = map.insert(aabb, 42);
        let mut hits: Vec<u32> = map.query_aabb(aabb).copied().collect();
        hits.sort();
        assert_eq!(hits, vec![42]);
    }

    #[test]
    fn insert_then_remove_clears_element() {
        let mut map: SpatialMap<u32> = SpatialMap::new(SpatialMapConfig::default());
        let aabb = cube_at(Vec3::ZERO, 1.0);
        let h = map.insert(aabb, 7);
        assert_eq!(map.len(), 1);
        assert_eq!(map.remove(h), Some(7));
        assert_eq!(map.len(), 0);
        assert_eq!(map.query_aabb(aabb).count(), 0);
    }

    #[test]
    fn remove_with_stale_handle_returns_none() {
        let mut map: SpatialMap<u32> = SpatialMap::new(SpatialMapConfig::default());
        let aabb = cube_at(Vec3::ZERO, 1.0);
        let h = map.insert(aabb, 7);
        assert_eq!(map.remove(h), Some(7));
        assert_eq!(map.remove(h), None);
    }

    #[test]
    fn remove_with_handle_from_other_map_returns_none() {
        // Two distinct maps. After inserting+removing in `a`, slot 0 in `a`
        // has generation 1. A handle issued by `b` (slot 0, generation 0)
        // refers to a slot index that exists in `a` but with a different
        // generation — `a.remove(h_b)` must return `None`.
        let mut a: SpatialMap<u32> = SpatialMap::new(SpatialMapConfig::default());
        let mut b: SpatialMap<u32> = SpatialMap::new(SpatialMapConfig::default());
        let h_b = b.insert(cube_at(Vec3::ZERO, 1.0), 2);
        let h_a0 = a.insert(cube_at(Vec3::ZERO, 1.0), 1);
        let _ = a.remove(h_a0);
        let _h_a1 = a.insert(cube_at(Vec3::ZERO, 1.0), 99);
        assert_eq!(a.remove(h_b), None);
    }

    #[test]
    fn insert_out_of_bounds_stores_in_root() {
        let mut map: SpatialMap<u32> = SpatialMap::new(SpatialMapConfig::default());
        let aabb = cube_at(Vec3::splat(10_000.0), 5.0);
        let _h = map.insert(aabb, 13);
        assert_eq!(map.len(), 1);
        let hits: Vec<u32> = map.query_aabb(aabb).copied().collect();
        assert_eq!(hits, vec![13]);
    }

    #[test]
    fn zero_volume_query_aabb_finds_containing_element() {
        let mut map: SpatialMap<u32> = SpatialMap::new(SpatialMapConfig::default());
        let elem = Aabb3D::from_min_max(Vec3::splat(-1.0), Vec3::splat(1.0));
        let _h = map.insert(elem, 5);
        let point = Vec3::new(0.25, 0.0, -0.5);
        let degenerate = Aabb3D::from_min_max(point, point);
        let hits: Vec<u32> = map.query_aabb(degenerate).copied().collect();
        assert_eq!(hits, vec![5]);
    }

    #[test]
    fn update_moves_element_to_new_location() {
        let mut map: SpatialMap<u32> = SpatialMap::new(SpatialMapConfig::default());
        let old_aabb = cube_at(Vec3::new(-200.0, -200.0, -200.0), 1.0);
        let new_aabb = cube_at(Vec3::new(300.0, 300.0, 300.0), 1.0);
        let h = map.insert(old_aabb, 4);
        map.update(h, new_aabb);
        let old_hits: Vec<u32> = map.query_aabb(old_aabb).copied().collect();
        let new_hits: Vec<u32> = map.query_aabb(new_aabb).copied().collect();
        assert!(old_hits.is_empty());
        assert_eq!(new_hits, vec![4]);
    }

    #[test]
    fn clear_drops_all_elements() {
        let mut map: SpatialMap<u32> = SpatialMap::new(SpatialMapConfig::default());
        for i in 0..50 {
            map.insert(cube_at(Vec3::splat(i as f32), 0.5), i);
        }
        assert_eq!(map.len(), 50);
        map.clear();
        assert_eq!(map.len(), 0);
        let big = Aabb3D::from_min_max(Vec3::splat(-1024.0), Vec3::splat(1024.0));
        assert_eq!(map.query_aabb(big).count(), 0);
    }

    #[test]
    fn rebuild_preserves_live_elements() {
        let mut map: SpatialMap<u32> = SpatialMap::new(SpatialMapConfig::default());
        let mut handles = Vec::new();
        for i in 0..100u32 {
            let aabb = cube_at(Vec3::new(i as f32, 0.0, 0.0), 0.5);
            handles.push((map.insert(aabb, i), aabb));
        }
        // Remove every second element.
        for (h, _) in handles.iter().step_by(2) {
            assert!(map.remove(*h).is_some());
        }
        assert_eq!(map.len(), 50);
        map.rebuild();
        assert_eq!(map.len(), 50);
        // Every still-live original value must show up in a query at its AABB.
        for (i, (_, aabb)) in handles.iter().enumerate() {
            if i % 2 == 0 {
                continue;
            }
            let hits: Vec<u32> = map.query_aabb(*aabb).copied().collect();
            assert!(
                hits.contains(&(i as u32)),
                "value {} missing from query at {:?}",
                i,
                aabb
            );
        }
    }

    #[test]
    fn query_sphere_matches_containing_element() {
        let mut map: SpatialMap<u32> = SpatialMap::new(SpatialMapConfig::default());
        let aabb = cube_at(Vec3::new(5.0, 0.0, 0.0), 1.0);
        let _h = map.insert(aabb, 11);
        let hits: Vec<u32> = map
            .query_sphere(Vec3::new(5.5, 0.5, 0.5), 0.1)
            .copied()
            .collect();
        assert_eq!(hits, vec![11]);
        assert_eq!(map.query_sphere(Vec3::splat(100.0), 0.1).count(), 0);
    }

    #[test]
    fn query_aabb_into_is_append_mode() {
        let mut map: SpatialMap<u32> = SpatialMap::new(SpatialMapConfig::default());
        let aabb = cube_at(Vec3::ZERO, 1.0);
        map.insert(aabb, 1);
        let sentinel = 999u32;
        let mut out: Vec<&u32> = vec![&sentinel];
        let n = map.query_aabb_into(aabb, &mut out);
        assert_eq!(n, 1);
        assert_eq!(out.len(), 2);
        assert_eq!(*out[0], 999);
        assert_eq!(*out[1], 1);
    }

    #[test]
    fn query_sphere_into_is_append_mode() {
        let mut map: SpatialMap<u32> = SpatialMap::new(SpatialMapConfig::default());
        let aabb = cube_at(Vec3::ZERO, 1.0);
        map.insert(aabb, 7);
        let sentinel = 999u32;
        let mut out: Vec<&u32> = vec![&sentinel];
        let n = map.query_sphere_into(Vec3::new(0.5, 0.5, 0.5), 0.1, &mut out);
        assert_eq!(n, 1);
        assert_eq!(out.len(), 2);
        assert_eq!(*out[1], 7);
    }

    fn box_frustum_at(c: Vec3, r: f32) -> Frustum {
        use crate::aabb::Plane;
        Frustum::new([
            Plane::from_normal_and_point(Vec3::X, c - Vec3::X * r),
            Plane::from_normal_and_point(-Vec3::X, c + Vec3::X * r),
            Plane::from_normal_and_point(Vec3::Y, c - Vec3::Y * r),
            Plane::from_normal_and_point(-Vec3::Y, c + Vec3::Y * r),
            Plane::from_normal_and_point(Vec3::Z, c - Vec3::Z * r),
            Plane::from_normal_and_point(-Vec3::Z, c + Vec3::Z * r),
        ])
    }

    fn box_frustum(r: f32) -> Frustum {
        box_frustum_at(Vec3::ZERO, r)
    }

    #[test]
    fn insert_batch_inserts_all() {
        let mut map: SpatialMap<u32> = SpatialMap::new(SpatialMapConfig::default());
        map.insert_batch((0..5u32).map(|i| (cube_at(Vec3::splat(i as f32), 0.5), i)));
        assert_eq!(map.len(), 5);
    }

    #[test]
    fn query_sphere_negative_radius_is_empty() {
        let mut map: SpatialMap<u32> = SpatialMap::new(SpatialMapConfig::default());
        map.insert(cube_at(Vec3::ZERO, 1.0), 1);
        assert_eq!(map.query_sphere(Vec3::ZERO, -1.0).count(), 0);
    }

    #[test]
    fn queries_skip_dead_slots() {
        // Two elements share the root octant; removing one leaves a dead slot
        // that every query type must skip without yielding it.
        let mut map: SpatialMap<u32> = SpatialMap::new(SpatialMapConfig::default());
        let h = map.insert(cube_at(Vec3::new(0.0, 0.0, 0.0), 0.5), 1);
        map.insert(cube_at(Vec3::new(0.2, 0.0, 0.0), 0.5), 2);
        assert!(map.remove(h).is_some());

        let region = Aabb3D::from_min_max(Vec3::splat(-1.0), Vec3::splat(1.0));
        let aabb_hits: Vec<u32> = map.query_aabb(region).copied().collect();
        assert_eq!(aabb_hits, vec![2]);
        let sphere_hits: Vec<u32> = map.query_sphere(Vec3::ZERO, 2.0).copied().collect();
        assert_eq!(sphere_hits, vec![2]);
        let frustum_hits: Vec<u32> = map.query_frustum(&box_frustum(2.0)).copied().collect();
        assert_eq!(frustum_hits, vec![2]);
    }

    #[test]
    fn query_frustum_culls_and_recurses_on_subdivided_tree() {
        // Spread elements widely so the octree subdivides into children, then a
        // small box frustum near the origin must cull far children, recurse into
        // near ones, and return only elements inside the frustum.
        let mut map: SpatialMap<i32> = SpatialMap::new(SpatialMapConfig::default());
        for x in -5..=5 {
            for y in -5..=5 {
                let id = x * 100 + y;
                let center = Vec3::new(x as f32 * 30.0, y as f32 * 30.0, 0.0);
                map.insert(
                    Aabb3D::from_center_half_extents(center, Vec3::splat(0.5)),
                    id,
                );
            }
        }
        map.insert(
            Aabb3D::from_center_half_extents(Vec3::splat(500.0), Vec3::splat(1.0)),
            7777,
        );
        // A small frustum around the far +++ element: the seven first-level
        // children that span a negative range on some axis are culled; only the
        // +++ child is recursed into.
        let hits: Vec<i32> = map
            .query_frustum(&box_frustum_at(Vec3::splat(500.0), 40.0))
            .copied()
            .collect();
        assert_eq!(hits, vec![7777]);
    }

    #[test]
    fn update_no_op_and_relocate_branches() {
        let mut map: SpatialMap<u32> = SpatialMap::new(SpatialMapConfig::default());
        // Out-of-range handle: `slots.get` is None, silent no-op.
        map.update(
            SpatialHandle::from_raw_parts(9999, 0),
            cube_at(Vec3::ZERO, 1.0),
        );
        // Removed handle: generation mismatch, silent no-op.
        let h = map.insert(cube_at(Vec3::ZERO, 1.0), 1);
        assert!(map.remove(h).is_some());
        map.update(h, cube_at(Vec3::splat(50.0), 1.0));
        assert_eq!(map.len(), 0);

        // Live element relocated far enough to move to a different octant.
        let h2 = map.insert(cube_at(Vec3::ZERO, 0.5), 2);
        for i in 0..40 {
            map.insert(cube_at(Vec3::splat(i as f32 * 8.0), 0.5), 100 + i);
        }
        map.update(h2, cube_at(Vec3::splat(180.0), 0.5));
        let hits: Vec<u32> = map
            .query_aabb(cube_at(Vec3::splat(180.0), 0.5))
            .copied()
            .collect();
        assert!(hits.contains(&2));
    }

    use rand::rngs::StdRng;
    use rand::{RngExt, SeedableRng};

    fn random_aabbs(rng: &mut StdRng, n: usize, world_range: f32, max_size: f32) -> Vec<Aabb3D> {
        (0..n)
            .map(|_| {
                let center = Vec3::new(
                    rng.random_range(-world_range..world_range),
                    rng.random_range(-world_range..world_range),
                    rng.random_range(-world_range..world_range),
                );
                let half = Vec3::new(
                    rng.random_range(0.1..max_size),
                    rng.random_range(0.1..max_size),
                    rng.random_range(0.1..max_size),
                );
                Aabb3D::from_center_half_extents(center, half)
            })
            .collect()
    }

    #[test]
    fn aabb_query_matches_brute_force_on_500_entities() {
        let mut rng = StdRng::seed_from_u64(0xACAC1A_u64);
        let entities = random_aabbs(&mut rng, 500, 500.0, 8.0);
        let map: SpatialMap<usize> = SpatialMap::from_iter(
            SpatialMapConfig::default(),
            entities.iter().copied().zip(0..),
        );

        let queries = random_aabbs(&mut rng, 100, 500.0, 50.0);
        for q in &queries {
            let mut tree_hits: Vec<usize> = map.query_aabb(*q).copied().collect();
            tree_hits.sort();
            let mut brute: Vec<usize> = entities
                .iter()
                .enumerate()
                .filter(|(_, a)| a.intersects(q))
                .map(|(i, _)| i)
                .collect();
            brute.sort();
            assert_eq!(tree_hits, brute, "mismatch on query {:?}", q);
        }
    }

    #[test]
    fn sphere_query_matches_brute_force_on_2000_entities() {
        let mut rng = StdRng::seed_from_u64(0xBEEF_u64);
        let entities = random_aabbs(&mut rng, 2_000, 500.0, 4.0);
        let map: SpatialMap<usize> = SpatialMap::from_iter(
            SpatialMapConfig::default(),
            entities.iter().copied().zip(0..),
        );

        for _ in 0..50 {
            let center = Vec3::new(
                rng.random_range(-500.0..500.0),
                rng.random_range(-500.0..500.0),
                rng.random_range(-500.0..500.0),
            );
            let radius: f32 = rng.random_range(5.0..40.0);
            let mut tree_hits: Vec<usize> = map.query_sphere(center, radius).copied().collect();
            tree_hits.sort();
            let mut brute: Vec<usize> = entities
                .iter()
                .enumerate()
                .filter(|(_, a)| a.intersects_sphere(center, radius))
                .map(|(i, _)| i)
                .collect();
            brute.sort();
            assert_eq!(
                tree_hits, brute,
                "mismatch on sphere center {:?} radius {}",
                center, radius
            );
        }
    }

    use proptest::prelude::*;

    fn arb_aabb() -> impl Strategy<Value = Aabb3D> {
        (
            -100f32..100f32,
            -100f32..100f32,
            -100f32..100f32,
            0.1f32..10f32,
            0.1f32..10f32,
            0.1f32..10f32,
        )
            .prop_map(|(cx, cy, cz, hx, hy, hz)| {
                Aabb3D::from_center_half_extents(Vec3::new(cx, cy, cz), Vec3::new(hx, hy, hz))
            })
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]
        #[test]
        fn aabb_query_completeness(
            elements in prop::collection::vec(arb_aabb(), 0..50),
            query in arb_aabb(),
        ) {
            let config = SpatialMapConfig {
                bounds: Aabb3D::from_min_max(Vec3::splat(-128.0), Vec3::splat(128.0)),
                max_leaf_elements: 4,
                max_depth: 5,
            };
            let map: SpatialMap<usize> =
                SpatialMap::from_iter(config, elements.iter().copied().zip(0..));
            let mut tree_hits: Vec<usize> = map.query_aabb(query).copied().collect();
            tree_hits.sort();
            let mut brute: Vec<usize> = elements
                .iter()
                .enumerate()
                .filter(|(_, a)| a.intersects(&query))
                .map(|(i, _)| i)
                .collect();
            brute.sort();
            prop_assert_eq!(tree_hits, brute);
        }
    }

    fn unit_frustum() -> Frustum {
        use crate::aabb::Plane;
        Frustum::new([
            Plane::from_normal_and_point(Vec3::X, Vec3::new(-1.0, 0.0, 0.0)),
            Plane::from_normal_and_point(Vec3::NEG_X, Vec3::new(1.0, 0.0, 0.0)),
            Plane::from_normal_and_point(Vec3::Y, Vec3::new(0.0, -1.0, 0.0)),
            Plane::from_normal_and_point(Vec3::NEG_Y, Vec3::new(0.0, 1.0, 0.0)),
            Plane::from_normal_and_point(Vec3::Z, Vec3::new(0.0, 0.0, -1.0)),
            Plane::from_normal_and_point(Vec3::NEG_Z, Vec3::new(0.0, 0.0, 1.0)),
        ])
    }

    #[test]
    fn frustum_query_excludes_outside_elements() {
        let mut map: SpatialMap<u32> = SpatialMap::new(SpatialMapConfig::default());
        let inside = cube_at(Vec3::new(-0.25, -0.25, -0.25), 0.1);
        let outside = cube_at(Vec3::new(50.0, 50.0, 50.0), 0.1);
        map.insert(inside, 1);
        map.insert(outside, 2);
        let f = unit_frustum();
        let mut hits: Vec<u32> = map.query_frustum(&f).copied().collect();
        hits.sort();
        assert_eq!(hits, vec![1]);
    }
}
