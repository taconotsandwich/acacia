//! Traversal helpers for `BvhTree3D`.
//!
//! Each free function consumes a `BvhTree3D<T>` reference, drives parry's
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
use parry3d::query::{PointProjection, Ray};
use smallvec::SmallVec;

use acacia_core::Aabb3D;

use super::BvhTree3D;
use crate::kd_tree::NearestResult3D;

/// A raycast hit from a BVH or spatial map: the element's value and the
/// distance along the ray, in multiples of its direction, at which it entered
/// the element's bounds; 0 when it started inside.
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
pub(super) fn collect_aabb<'a, T: Clone>(tree: &'a BvhTree3D<T>, query: Aabb3D, out: &mut Vec<&'a T>) {
    if tree.is_empty() {
        return;
    }
    let q = to_parry_aabb(&query);
    for leaf_idx in tree.bvh.intersect_aabb(&q) {
        if let Some(slot) = tree.leaf_slot(leaf_idx)
            && let Some(v) = slot.value.as_ref()
        {
            out.push(v);
        }
    }
}

pub(super) fn collect_aabb_smallvec<'a, T: Clone>(tree: &'a BvhTree3D<T>, query: Aabb3D) -> SmallVec<[&'a T; 8]> {
    let mut out: SmallVec<[&'a T; 8]> = SmallVec::new();
    if tree.is_empty() {
        return out;
    }
    let q = to_parry_aabb(&query);
    for leaf_idx in tree.bvh.intersect_aabb(&q) {
        if let Some(slot) = tree.leaf_slot(leaf_idx)
            && let Some(v) = slot.value.as_ref()
        {
            out.push(v);
        }
    }
    out
}

/// Sphere query: first prune branches with parry's AABB traversal (using the
/// sphere's bounding box) so we share the BVH's pruning; then per-leaf check
/// the tighter sphere-vs-AABB predicate via our own `Aabb3D::intersects_sphere`.
pub(super) fn collect_sphere_smallvec<'a, T: Clone>(
    tree: &'a BvhTree3D<T>,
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

/// Every element the ray hits, by ascending entry distance.
pub(super) fn raycast_hits<'a, T: Clone>(
    tree: &'a BvhTree3D<T>,
    origin: Vec3,
    direction: Vec3,
    max_distance: f32,
) -> impl Iterator<Item = RayHit<'a, T>> + 'a {
    let hits = sorted_ray_hits(tree, origin, direction, max_distance);
    hits.into_iter().filter_map(move |(d, idx)| {
        tree.leaf_slot(idx)
            .and_then(|s| s.value.as_ref())
            .map(|v| RayHit { value: v, distance: d })
    })
}

/// The element the ray enters soonest, through parry's best-first ray cast
/// with each leaf's entry distance taken against our own AABB.
pub(super) fn first_ray_hit<T: Clone>(
    tree: &BvhTree3D<T>,
    origin: Vec3,
    direction: Vec3,
    max_distance: f32,
) -> Option<RayHit<'_, T>> {
    if tree.is_empty() || direction.length_squared() == 0.0 || max_distance <= 0.0 {
        return None;
    }
    let ray = Ray::new(vec3_to_parry(origin), vec3_to_parry(direction));
    let probe = acacia_core::Ray::new(origin, direction);
    let (leaf_idx, distance) = tree.bvh.cast_ray(&ray, max_distance, |leaf_idx, _| {
        tree.leaf_slot(leaf_idx)
            .and_then(|slot| probe.intersect_aabb(&slot.aabb))
    })?;
    let value = tree.leaf_slot(leaf_idx)?.value.as_ref()?;
    Some(RayHit { value, distance })
}

/// The element whose AABB comes closest to `point`, through parry's
/// best-first point projection onto each leaf's AABB.
pub(super) fn nearest<T: Clone>(tree: &BvhTree3D<T>, point: Vec3) -> Option<NearestResult3D<'_, T>> {
    if tree.is_empty() {
        return None;
    }
    let (leaf_idx, _) = tree
        .bvh
        .project_point(vec3_to_parry(point), f32::INFINITY, |leaf_idx, _| {
            let slot = tree.leaf_slot(leaf_idx)?;
            let closest = slot.aabb.closest_point(point);
            Some(PointProjection::new(
                slot.aabb.contains_point(point),
                vec3_to_parry(closest),
            ))
        })?;
    let slot = tree.leaf_slot(leaf_idx)?;
    let position = slot.aabb.closest_point(point);
    Some(NearestResult3D {
        value: slot.value.as_ref()?,
        position,
        distance_sq: position.distance_squared(point),
    })
}

/// Every hit leaf as `(entry distance, leaf key)`, by ascending distance.
///
/// Drives parry's traversal manually, pruning by node AABB ray-hit, then for
/// each live leaf computes the slab-method entry distance against **our**
/// AABB (so we never depend on parry's leaf AABB rounding).
fn sorted_ray_hits<T: Clone>(tree: &BvhTree3D<T>, origin: Vec3, direction: Vec3, max_distance: f32) -> Vec<(f32, u32)> {
    // Zero-length direction: empty result.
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
            if let Some(leaf_idx) = node.leaf_data()
                && let Some(slot) = tree.leaf_slot(leaf_idx)
            {
                // Use the slot's own AABB to recompute the entry distance.
                if let Some(d) = acacia_core::Ray::new(origin, direction)
                    .intersect_aabb(&slot.aabb)
                    .filter(|d| *d <= max)
                {
                    hits.push((d, leaf_idx));
                }
            }
            return TraversalAction::Continue;
        }
        TraversalAction::Continue
    });

    hits.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(core::cmp::Ordering::Equal));
    hits
}

#[cfg(test)]
#[path = "../tests/bvh_tree/query/mod.rs"]
mod tests;
