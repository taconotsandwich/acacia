//! Traversal helpers for `BvhTree`.
//!
//! Each free function consumes a `BvhTree<T>` reference, drives parry's
//! depth-first traversal with a geometric predicate, fetches the live element
//! behind each hit leaf via the slot table, and appends to a caller-owned
//! buffer (or returns a `SmallVec` for the borrowing iterator helpers).

#[cfg(test)]
use alloc::vec;
use alloc::vec::Vec;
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
/// the only difference is the field names and the vector type (`parry3d::math::Vector`
/// is `glam::Vec3` from the older glam major that glamx depends on).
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

    hits.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(core::cmp::Ordering::Equal));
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
                core::mem::swap(&mut t1, &mut t2);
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
#[path = "../tests/bvh_tree/query/mod.rs"]
mod tests;
