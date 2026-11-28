//! Ray picking against the bounds of the meshes the view draws.

use acacia_core::Entity;
use acacia_ecs::{Active, GlobalTransform3D, World};
use acacia_render3d::components::MeshFilter3D;
use glam::Vec3;

use super::EditorOverlays3D;

#[cfg(test)]
#[path = "../tests/world_view/picking.rs"]
mod tests;

/// The nearest loaded mesh whose world bounds the ray enters, and its
/// distance. The gizmo handles and the ground grid carry meshes too; the
/// editor overlays are never picked.
pub(super) fn nearest_mesh(
    world: &World,
    overlays: &EditorOverlays3D,
    origin: Vec3,
    dir: Vec3,
) -> Option<(f32, Entity)> {
    // Snapshot (entity, local AABB) for every entity with a loaded mesh,
    // releasing the world borrow before we query transforms below.
    let mut candidates = Vec::new();
    world.for_each_instance::<MeshFilter3D>(Active, |entity, filter| {
        if overlays.gizmo_axes.contains(&entity)
            || overlays.gizmo_tips.contains(&entity)
            || entity == overlays.grid
        {
            return;
        }
        if let Some(mesh) = filter.mesh.get() {
            candidates.push((entity, mesh.bounds.min, mesh.bounds.max));
        }
    });

    let mut nearest: Option<(f32, Entity)> = None;
    for (entity, local_min, local_max) in candidates {
        let Some(transform) = world.get_component::<GlobalTransform3D>(entity) else {
            continue;
        };
        if let Some(t) = ray_aabb_world(origin, dir, local_min, local_max, &transform)
            && nearest.is_none_or(|(best, _)| t < best)
        {
            nearest = Some((t, entity));
        }
    }
    nearest
}

/// Intersect a world-space ray with an entity's local-space mesh AABB after
/// transforming it to world space. The 8 local corners are transformed and their
/// world min/max taken, giving a (loose under rotation) enclosing box — tight
/// enough for click picking. Returns the entry distance along the ray.
fn ray_aabb_world(
    origin: Vec3,
    dir: Vec3,
    local_min: [f32; 3],
    local_max: [f32; 3],
    transform: &GlobalTransform3D,
) -> Option<f32> {
    let lmin = Vec3::from(local_min);
    let lmax = Vec3::from(local_max);
    let mut wmin = Vec3::splat(f32::INFINITY);
    let mut wmax = Vec3::splat(f32::NEG_INFINITY);
    for i in 0..8u8 {
        let corner = Vec3::new(
            if i & 1 == 0 { lmin.x } else { lmax.x },
            if i & 2 == 0 { lmin.y } else { lmax.y },
            if i & 4 == 0 { lmin.z } else { lmax.z },
        );
        let world = transform.position + transform.rotation * (corner * transform.scale);
        wmin = wmin.min(world);
        wmax = wmax.max(world);
    }
    ray_aabb(origin, dir, wmin, wmax)
}

/// Slab-method ray vs axis-aligned box. Returns the nearest non-negative entry
/// distance, or `None` if the ray misses or the box lies entirely behind it.
fn ray_aabb(origin: Vec3, dir: Vec3, min: Vec3, max: Vec3) -> Option<f32> {
    // 1/0 -> infinity is intentional: a zero-component direction never enters
    // that slab, and the min/max below collapse it to a clean miss/hit.
    let inv = Vec3::new(
        if dir.x != 0.0 {
            1.0 / dir.x
        } else {
            f32::INFINITY
        },
        if dir.y != 0.0 {
            1.0 / dir.y
        } else {
            f32::INFINITY
        },
        if dir.z != 0.0 {
            1.0 / dir.z
        } else {
            f32::INFINITY
        },
    );
    let t1 = (min - origin) * inv;
    let t2 = (max - origin) * inv;
    let tmin = t1.min(t2);
    let tmax = t1.max(t2);
    let entry = tmin.x.max(tmin.y).max(tmin.z);
    let exit = tmax.x.min(tmax.y).min(tmax.z);
    if exit < 0.0 || entry > exit {
        None
    } else {
        Some(entry.max(0.0))
    }
}
