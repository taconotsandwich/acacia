//! Traversal helpers for `BvhTree`.
//!
//! Each free function consumes a `BvhTree<T>` reference, drives parry's
//! depth-first traversal with a geometric predicate, fetches the live element
//! behind each hit leaf via the slot table, and appends to a caller-owned
//! buffer (or returns a `SmallVec` for the borrowing iterator helpers).

use glam::Vec3;
use parry3d::bounding_volume::Aabb as ParryAabb;
use parry3d::math::Vector;
use parry3d::partitioning::{BvhNode, TraversalAction};
use parry3d::query::Ray;
use smallvec::SmallVec;

use crate::aabb::Aabb3D;

use super::BvhTree;

/// Result of a BVH raycast query.
#[derive(Clone, Debug)]
pub struct RayHit<'a, T> {
    pub value: &'a T,
    pub distance: f32,
}

/// Convert our `Aabb3D` into parry's `Aabb`. Both store `min`/`max` as f32 3-vectors;
/// the only difference is the field names and the vector type (which is just
/// `glam::Vec3` re-exported through `parry3d::math::Vector`).
pub(super) fn to_parry_aabb(a: &Aabb3D) -> ParryAabb {
    ParryAabb::new(
        Vector::new(a.min.x, a.min.y, a.min.z),
        Vector::new(a.max.x, a.max.y, a.max.z),
    )
}

fn vec3_to_parry(v: Vec3) -> Vector {
    Vector::new(v.x, v.y, v.z)
}

/// Walk parry's BVH for every leaf whose AABB intersects `query`. Refuses dead
/// leaves defensively even though the rebuild path should have already
/// excluded them.
pub(super) fn collect_aabb<'a, T: Clone>(
    tree: &'a BvhTree<T>,
    query: Aabb3D,
    out: &mut Vec<&'a T>,
) {
    if tree.is_empty() {
        return;
    }
    let q = to_parry_aabb(&query);
    for leaf_idx in tree.bvh.intersect_aabb(&q) {
        if let Some(slot) = tree.leaf_slot(leaf_idx) {
            if let Some(v) = slot.value.as_ref() {
                out.push(v);
            }
        }
    }
}

pub(super) fn collect_aabb_smallvec<'a, T: Clone>(
    tree: &'a BvhTree<T>,
    query: Aabb3D,
) -> SmallVec<[&'a T; 8]> {
    let mut out: SmallVec<[&'a T; 8]> = SmallVec::new();
    if tree.is_empty() {
        return out;
    }
    let q = to_parry_aabb(&query);
    for leaf_idx in tree.bvh.intersect_aabb(&q) {
        if let Some(slot) = tree.leaf_slot(leaf_idx) {
            if let Some(v) = slot.value.as_ref() {
                out.push(v);
            }
        }
    }
    out
}

/// Sphere query: first prune branches with parry's AABB traversal (using the
/// sphere's bounding box) so we share the BVH's pruning; then per-leaf check
/// the tighter sphere-vs-AABB predicate via our own `Aabb3D::intersects_sphere`.
pub(super) fn collect_sphere_smallvec<'a, T: Clone>(
    tree: &'a BvhTree<T>,
    center: Vec3,
    radius: f32,
) -> SmallVec<[&'a T; 8]> {
    let mut out: SmallVec<[&'a T; 8]> = SmallVec::new();
    if tree.is_empty() || radius < 0.0 {
        return out;
    }
    let r = radius.max(0.0);
    let sphere_aabb = Aabb3D::from_min_max(center - Vec3::splat(r), center + Vec3::splat(r));
    let q = to_parry_aabb(&sphere_aabb);
    for leaf_idx in tree.bvh.intersect_aabb(&q) {
        if let Some(slot) = tree.leaf_slot(leaf_idx) {
            if !slot.aabb.intersects_sphere(center, r) {
                continue;
            }
            if let Some(v) = slot.value.as_ref() {
                out.push(v);
            }
        }
    }
    out
}

/// Raycast: drive parry's traversal manually, prune by node AABB ray-hit,
/// then for each live leaf compute the slab-method entry distance against
/// **our** AABB (so we never depend on parry's leaf AABB rounding). Sort the
/// hit list by ascending distance to satisfy the raycast-ordering property.
pub(super) fn collect_raycast<'a, T: Clone>(
    tree: &'a BvhTree<T>,
    origin: Vec3,
    direction: Vec3,
    max_distance: f32,
) -> Vec<RayHit<'a, T>> {
    // Zero-length direction: empty result per the failure-mode spec.
    if tree.is_empty() || direction.length_squared() == 0.0 || max_distance <= 0.0 {
        return Vec::new();
    }
    let ray = Ray::new(vec3_to_parry(origin), vec3_to_parry(direction));
    let max = max_distance;

    let mut hits: Vec<(f32, u32)> = Vec::new();
    tree.bvh.traverse(|node: &BvhNode| {
        // Prune any subtree whose AABB does not intersect the ray in range.
        let toi = node.cast_ray(&ray, max);
        if toi >= max {
            return TraversalAction::Prune;
        }
        if node.is_leaf() {
            if let Some(leaf_idx) = node.leaf_data() {
                if let Some(slot) = tree.leaf_slot(leaf_idx) {
                    // Use the slot's own AABB to recompute the entry distance.
                    if let Some(d) = ray_aabb_entry(&slot.aabb, origin, direction, max) {
                        hits.push((d, leaf_idx));
                    }
                }
            }
            return TraversalAction::Continue;
        }
        TraversalAction::Continue
    });

    hits.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    hits.into_iter()
        .filter_map(|(d, idx)| {
            tree.leaf_slot(idx)
                .and_then(|s| s.value.as_ref())
                .map(|v| RayHit {
                    value: v,
                    distance: d,
                })
        })
        .collect()
}

/// Slab-method ray/AABB entry distance.
///
/// Returns the smallest non-negative `t` with `origin + t*direction` on the
/// AABB surface, provided `t <= max_distance` and the ray actually enters the
/// box. Rays starting inside the box return `0.0`.
fn ray_aabb_entry(aabb: &Aabb3D, origin: Vec3, direction: Vec3, max_distance: f32) -> Option<f32> {
    let mut t_min: f32 = 0.0;
    let mut t_max: f32 = max_distance;
    for axis in 0..3 {
        let (o, d, mn, mx) = match axis {
            0 => (origin.x, direction.x, aabb.min.x, aabb.max.x),
            1 => (origin.y, direction.y, aabb.min.y, aabb.max.y),
            _ => (origin.z, direction.z, aabb.min.z, aabb.max.z),
        };
        if d.abs() < f32::EPSILON {
            // Parallel to this slab: no hit unless the origin lies between the planes.
            if o < mn || o > mx {
                return None;
            }
        } else {
            let inv = 1.0 / d;
            let mut t1 = (mn - o) * inv;
            let mut t2 = (mx - o) * inv;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            if t1 > t_min {
                t_min = t1;
            }
            if t2 < t_max {
                t_max = t2;
            }
            if t_min > t_max {
                return None;
            }
        }
    }
    Some(t_min)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handle::BvhHandle;
    use rand::rngs::StdRng;
    use rand::{RngExt, SeedableRng};

    fn cube_at(min: Vec3, size: f32) -> Aabb3D {
        Aabb3D::from_min_max(min, min + Vec3::splat(size))
    }

    #[test]
    fn raycast_axis_aligned_hits_single_box() {
        let mut tree: BvhTree<u32> = BvhTree::empty();
        let aabb = Aabb3D::from_min_max(Vec3::new(5.0, -0.5, -0.5), Vec3::new(6.0, 0.5, 0.5));
        tree.insert(aabb, 7);
        let hits: Vec<_> = tree.raycast(Vec3::ZERO, Vec3::X, 100.0).collect();
        assert_eq!(hits.len(), 1);
        assert_eq!(*hits[0].value, 7);
        assert!((hits[0].distance - 5.0).abs() < 1e-4);
    }

    #[test]
    fn raycast_zero_direction_is_empty() {
        let mut tree: BvhTree<u32> = BvhTree::empty();
        tree.insert(cube_at(Vec3::ZERO, 1.0), 1);
        assert_eq!(tree.raycast(Vec3::ZERO, Vec3::ZERO, 10.0).count(), 0);
    }

    #[test]
    fn raycast_respects_max_distance() {
        let mut tree: BvhTree<u32> = BvhTree::empty();
        let near = Aabb3D::from_min_max(Vec3::new(1.0, -0.5, -0.5), Vec3::new(2.0, 0.5, 0.5));
        let far = Aabb3D::from_min_max(Vec3::new(50.0, -0.5, -0.5), Vec3::new(51.0, 0.5, 0.5));
        tree.insert(near, 1);
        tree.insert(far, 2);
        let hits: Vec<u32> = tree
            .raycast(Vec3::ZERO, Vec3::X, 10.0)
            .map(|h| *h.value)
            .collect();
        assert_eq!(hits, vec![1]);
    }

    #[test]
    fn query_aabb_into_appends() {
        let mut tree: BvhTree<u32> = BvhTree::empty();
        let aabb = cube_at(Vec3::ZERO, 1.0);
        tree.insert(aabb, 1);
        let sentinel = 999u32;
        let mut out: Vec<&u32> = vec![&sentinel];
        let n = tree.query_aabb_into(aabb, &mut out);
        assert_eq!(n, 1);
        assert_eq!(out.len(), 2);
        assert_eq!(*out[0], 999);
        assert_eq!(*out[1], 1);
    }

    #[test]
    fn query_sphere_finds_containing_aabb() {
        let mut tree: BvhTree<u32> = BvhTree::empty();
        let aabb = cube_at(Vec3::new(5.0, 0.0, 0.0), 1.0);
        tree.insert(aabb, 11);
        let hits: Vec<u32> = tree
            .query_sphere(Vec3::new(5.5, 0.5, 0.5), 0.1)
            .copied()
            .collect();
        assert_eq!(hits, vec![11]);
        assert_eq!(tree.query_sphere(Vec3::splat(100.0), 0.5).count(), 0);
    }

    /// Spec §13 Integration Test #4 — overlap parity vs brute force.
    #[test]
    fn aabb_query_matches_brute_force_on_1000_entities() {
        let mut rng = StdRng::seed_from_u64(0xACAC1A_u64);
        let entities: Vec<Aabb3D> = (0..1000)
            .map(|_| {
                let center = Vec3::new(
                    rng.random_range(-200.0..200.0),
                    rng.random_range(-200.0..200.0),
                    rng.random_range(-200.0..200.0),
                );
                let half = Vec3::new(
                    rng.random_range(0.1..5.0),
                    rng.random_range(0.1..5.0),
                    rng.random_range(0.1..5.0),
                );
                Aabb3D::from_center_half_extents(center, half)
            })
            .collect();
        // Use indices as values so we can compare brute-force vs tree-walk by
        // the same key.
        let tree: BvhTree<usize> = BvhTree::build(entities.iter().copied().zip(0..));

        for _ in 0..200 {
            let center = Vec3::new(
                rng.random_range(-200.0..200.0),
                rng.random_range(-200.0..200.0),
                rng.random_range(-200.0..200.0),
            );
            let half = Vec3::new(
                rng.random_range(0.5..30.0),
                rng.random_range(0.5..30.0),
                rng.random_range(0.5..30.0),
            );
            let q = Aabb3D::from_center_half_extents(center, half);
            let mut tree_hits: Vec<usize> = tree.query_aabb(q).copied().collect();
            tree_hits.sort();
            let mut brute: Vec<usize> = entities
                .iter()
                .enumerate()
                .filter(|(_, a)| a.intersects(&q))
                .map(|(i, _)| i)
                .collect();
            brute.sort();
            assert_eq!(tree_hits, brute, "mismatch on query {:?}", q);
        }
    }

    /// Spec §13 Integration Test #7 — raycast results are non-decreasing in
    /// distance and contain every brute-force hit.
    #[test]
    fn raycast_results_ordered_and_complete() {
        // 50 boxes along +X, every 2 units, centered on the X axis.
        let mut tree: BvhTree<u32> = BvhTree::empty();
        let entities: Vec<Aabb3D> = (0..50u32)
            .map(|i| {
                let x = i as f32 * 2.0;
                Aabb3D::from_min_max(Vec3::new(x, -0.1, -0.1), Vec3::new(x + 1.0, 0.1, 0.1))
            })
            .collect();
        let mut handles: Vec<BvhHandle> = Vec::new();
        for (i, aabb) in entities.iter().enumerate() {
            handles.push(tree.insert(*aabb, i as u32));
        }

        let mut rng = StdRng::seed_from_u64(0xBEEF);
        for _ in 0..100 {
            let oy = rng.random_range(-0.05..0.05);
            let oz = rng.random_range(-0.05..0.05);
            let ox = rng.random_range(-10.0..30.0);
            let max = rng.random_range(5.0..120.0);
            let origin = Vec3::new(ox, oy, oz);
            let hits: Vec<RayHit<u32>> = tree.raycast(origin, Vec3::X, max).collect();

            // Non-decreasing distance ordering.
            for w in hits.windows(2) {
                assert!(
                    w[0].distance <= w[1].distance + 1e-5,
                    "raycast hits not ordered: {} > {}",
                    w[0].distance,
                    w[1].distance
                );
            }

            // Brute force: same predicate plus same max bound.
            let mut brute: Vec<u32> = entities
                .iter()
                .enumerate()
                .filter_map(|(i, a)| ray_aabb_entry(a, origin, Vec3::X, max).map(|_| i as u32))
                .collect();
            brute.sort();
            let mut tree_set: Vec<u32> = hits.iter().map(|h| *h.value).collect();
            tree_set.sort();
            assert_eq!(tree_set, brute);
        }
    }
}
