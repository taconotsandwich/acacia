//! Traversals for `BvhTree2D` and `BvhTree3D`, written once over
//! [`BvhSpace`].
//!
//! Each function drives the dimension's parry BVH through [`BvhSpace`] and
//! resolves every leaf it reaches to the live element behind it through the
//! store's slot table. Ray entry distances, closest points and ball overlaps
//! come from the geometry the public tree passes in, measured against the
//! store's own bounds, so they never depend on parry's rounding.

#[cfg(test)]
use alloc::vec;
use alloc::vec::Vec;

use super::parry::BvhSpace;
use super::store::BvhStore;

/// A raycast hit from a BVH or spatial map: the element's value and the
/// distance along the ray, in multiples of its direction, at which it entered
/// the element's bounds; 0 when it started inside.
#[derive(Clone, Debug)]
pub struct RayHit<'a, T> {
    pub value: &'a T,
    pub distance: f32,
}

/// Extends `out` with every element whose bounds overlap `query` and pass
/// `keep`, which may refine the box test, as a ball's exact overlap does
/// after parry prunes by the ball's bounding box.
pub(super) fn overlapping<'a, S: BvhSpace, T>(
    store: &'a BvhStore<S, T>,
    query: &S::Bounds,
    keep: impl Fn(&S::Bounds) -> bool,
    out: &mut impl Extend<&'a T>,
) {
    if store.is_empty() {
        return;
    }
    S::for_each_overlapping(&store.bvh, query, |leaf| {
        if let Some((bounds, value)) = store.leaf(leaf)
            && keep(bounds)
        {
            out.extend([value]);
        }
    });
}

/// Every element whose `entry` distance is at most `max_distance`, by
/// ascending distance. Empty when `direction` is zero or `max_distance` is
/// not positive.
pub(super) fn ray_hits<'a, S: BvhSpace, T>(
    store: &'a BvhStore<S, T>,
    origin: S::Point,
    direction: S::Point,
    max_distance: f32,
    entry: impl Fn(&S::Bounds) -> Option<f32>,
) -> Vec<RayHit<'a, T>> {
    let mut hits = Vec::new();
    if !casts(store, direction, max_distance) {
        return hits;
    }
    S::for_each_on_ray(&store.bvh, origin, direction, max_distance, |leaf| {
        if let Some((bounds, value)) = store.leaf(leaf)
            && let Some(distance) = entry(bounds).filter(|d| *d <= max_distance)
        {
            hits.push(RayHit { value, distance });
        }
    });
    hits.sort_by(|a, b| {
        a.distance
            .partial_cmp(&b.distance)
            .unwrap_or(core::cmp::Ordering::Equal)
    });
    hits
}

/// The element with the lowest `entry` distance within `max_distance`,
/// through parry's best-first ray cast. `None` when `direction` is zero or
/// `max_distance` is not positive.
pub(super) fn first_ray_hit<'a, S: BvhSpace, T>(
    store: &'a BvhStore<S, T>,
    origin: S::Point,
    direction: S::Point,
    max_distance: f32,
    entry: impl Fn(&S::Bounds) -> Option<f32>,
) -> Option<RayHit<'a, T>> {
    if !casts(store, direction, max_distance) {
        return None;
    }
    let (leaf, distance) = S::first_on_ray(&store.bvh, origin, direction, max_distance, |leaf| {
        store.leaf(leaf).and_then(|(bounds, _)| entry(bounds))
    })?;
    let (_, value) = store.leaf(leaf)?;
    Some(RayHit { value, distance })
}

/// The element whose bounds come closest to `point`, with the `closest`
/// point of those bounds and its squared distance, through parry's
/// best-first point projection. `None` when the store is empty.
pub(super) fn nearest<S: BvhSpace, T>(
    store: &BvhStore<S, T>,
    point: S::Point,
    closest: impl Fn(&S::Bounds) -> S::Point,
) -> Option<(&T, S::Point, f32)> {
    if store.is_empty() {
        return None;
    }
    let leaf = S::nearest_leaf(&store.bvh, point, |leaf| {
        store.leaf(leaf).map(|(bounds, _)| closest(bounds))
    })?;
    let (bounds, value) = store.leaf(leaf)?;
    let position = closest(bounds);
    Some((value, position, S::distance_sq(position, point)))
}

/// Whether a ray can hit anything: the store holds an element, `direction`
/// is not zero and `max_distance` is positive.
fn casts<S: BvhSpace, T>(store: &BvhStore<S, T>, direction: S::Point, max_distance: f32) -> bool {
    let zero = S::point(|_| 0.0);
    !store.is_empty() && S::distance_sq(direction, zero) != 0.0 && max_distance > 0.0
}

#[cfg(test)]
#[path = "../tests/bvh_tree/query/mod.rs"]
mod tests;
