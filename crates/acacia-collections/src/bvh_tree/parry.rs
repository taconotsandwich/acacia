//! The bridge from a [`Space`] to its parry BVH, `parry3d`'s for 3D.
//!
//! A dimension converts its points and bounds here, and the store and
//! queries are written over [`BvhSpace`]. Leaves are the compact keys the
//! store hands to [`BvhSpace::build_bvh`].

use alloc::vec::Vec;
use glam::Vec3;

use crate::space::{Space, Space3D};
use acacia_core::Aabb3D;

/// A dimension whose bounds a parry BVH indexes.
pub(crate) trait BvhSpace: Space {
    /// The parry BVH of this dimension; its default is the empty tree.
    type Bvh: Default;

    /// A BVH over `leaves`, each a compact leaf key and its bounds.
    fn build_bvh(leaves: Vec<(usize, Self::Bounds)>) -> Self::Bvh;

    /// Calls `visit` with every leaf whose bounds overlap `query`, faces
    /// included.
    fn for_each_overlapping(bvh: &Self::Bvh, query: &Self::Bounds, visit: impl FnMut(u32));

    /// Calls `visit` with every leaf whose node bounds the ray enters within
    /// `max_distance`, in multiples of `direction`, pruning each subtree it
    /// misses.
    fn for_each_on_ray(
        bvh: &Self::Bvh,
        origin: Self::Point,
        direction: Self::Point,
        max_distance: f32,
        visit: impl FnMut(u32),
    );

    /// The leaf with the lowest `entry` distance below `max_distance`, and
    /// that distance, searched best first. `None` from `entry` rules a leaf
    /// out.
    fn first_on_ray(
        bvh: &Self::Bvh,
        origin: Self::Point,
        direction: Self::Point,
        max_distance: f32,
        entry: impl Fn(u32) -> Option<f32>,
    ) -> Option<(u32, f32)>;

    /// The leaf whose `closest` point comes nearest `point`, searched best
    /// first. `None` from `closest` rules a leaf out.
    fn nearest_leaf(bvh: &Self::Bvh, point: Self::Point, closest: impl Fn(u32) -> Option<Self::Point>) -> Option<u32>;
}

/// `parry3d`'s vector, from the glam major that parry depends on.
fn vec3_to_parry(v: Vec3) -> parry3d::math::Vector {
    parry3d::math::Vector::new(v.x, v.y, v.z)
}

impl BvhSpace for Space3D {
    type Bvh = parry3d::partitioning::Bvh;

    fn build_bvh(leaves: Vec<(usize, Aabb3D)>) -> Self::Bvh {
        let leaves = leaves.into_iter().map(|(key, aabb)| (key, aabb_to_parry(&aabb)));
        parry3d::partitioning::Bvh::from_iter(parry3d::partitioning::BvhBuildStrategy::default(), leaves)
    }

    fn for_each_overlapping(bvh: &Self::Bvh, query: &Aabb3D, visit: impl FnMut(u32)) {
        bvh.intersect_aabb(&aabb_to_parry(query)).for_each(visit);
    }

    fn for_each_on_ray(bvh: &Self::Bvh, origin: Vec3, direction: Vec3, max_distance: f32, mut visit: impl FnMut(u32)) {
        use parry3d::partitioning::{BvhNode, TraversalAction};
        let ray = parry3d::query::Ray::new(vec3_to_parry(origin), vec3_to_parry(direction));
        bvh.traverse(|node: &BvhNode| {
            if node.cast_ray(&ray, max_distance) >= max_distance {
                return TraversalAction::Prune;
            }
            if let Some(leaf) = node.leaf_data() {
                visit(leaf);
            }
            TraversalAction::Continue
        });
    }

    fn first_on_ray(
        bvh: &Self::Bvh,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        entry: impl Fn(u32) -> Option<f32>,
    ) -> Option<(u32, f32)> {
        let ray = parry3d::query::Ray::new(vec3_to_parry(origin), vec3_to_parry(direction));
        bvh.cast_ray(&ray, max_distance, |leaf, _| entry(leaf))
    }

    fn nearest_leaf(bvh: &Self::Bvh, point: Vec3, closest: impl Fn(u32) -> Option<Vec3>) -> Option<u32> {
        let (leaf, _) = bvh.project_point(vec3_to_parry(point), f32::INFINITY, |leaf, _| {
            let closest = closest(leaf)?;
            Some(parry3d::query::PointProjection::new(
                closest == point,
                vec3_to_parry(closest),
            ))
        })?;
        Some(leaf)
    }
}

/// `parry3d`'s box for an `Aabb3D`: the same corners.
fn aabb_to_parry(a: &Aabb3D) -> parry3d::bounding_volume::Aabb {
    parry3d::bounding_volume::Aabb::new(vec3_to_parry(a.min), vec3_to_parry(a.max))
}
