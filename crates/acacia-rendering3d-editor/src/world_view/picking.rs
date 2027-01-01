//! Ray picking against the bounds of the meshes the view draws, and the
//! triangles of a mesh the selection outline draws.

use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Entity, Ray, ShadowCastingMode};
use acacia_ecs::{Active, World, WorldTransform3D};
use acacia_render3d::{MeshFilter, MeshRenderer};
use glam::Vec3;

use super::EditorOverlays3D;

#[cfg(test)]
#[path = "../tests/world_view/picking.rs"]
mod tests;

/// The nearest loaded mesh whose world bounds the ray enters, and its
/// distance. The ground grid carries a mesh too; the editor overlay is never picked.
pub(super) fn nearest_mesh(
    world: &World,
    overlays: &EditorOverlays3D,
    origin: Vec3,
    dir: Vec3,
) -> Option<(f32, Entity)> {
    // Snapshot (entity, local AABB) for every entity with a loaded mesh,
    // releasing the world borrow before we query transforms below.
    let mut candidates = Vec::new();
    let runtime_meshes = world.get_resource::<acacia_render3d::RuntimeMeshRegistry>();
    world.for_each_instance::<MeshFilter>(Active, |entity, filter| {
        if entity == overlays.grid {
            return;
        }
        if let Some(mesh) = acacia_render3d::engine::mesh_filter_resolve_mesh(filter, runtime_meshes.as_deref()) {
            let bounds = mesh.bounds();
            candidates.push((entity, bounds.min(), bounds.max()));
        }
    });

    let mut nearest: Option<(f32, Entity)> = None;
    for (entity, local_min, local_max) in candidates {
        if world
            .get_component::<MeshRenderer>(entity)
            .is_some_and(|renderer| renderer.shadow_casting_mode() == ShadowCastingMode::ShadowsOnly)
        {
            continue;
        }
        let Some(transform) = world.get_component::<WorldTransform3D>(entity) else {
            continue;
        };
        if let Some(t) = ray_aabb_world(origin, dir, local_min.to_glam(), local_max.to_glam(), &transform)
            && nearest.is_none_or(|(best, _)| t < best)
        {
            nearest = Some((t, entity));
        }
    }
    nearest
}

/// The triangles of a mesh with `positions` and `indices`: every three
/// indices, or every three positions when the mesh has no indices. A
/// triangle naming a missing position is skipped.
pub(super) fn mesh_triangles(positions: &[[f32; 3]], indices: &[u32]) -> Vec<[Vec3; 3]> {
    let corner = |index: u32| positions.get(index as usize).copied().map(Vec3::from);
    if indices.is_empty() {
        return positions
            .as_chunks::<3>()
            .0
            .iter()
            .map(|triangle| triangle.map(Vec3::from))
            .collect();
    }
    indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter_map(|&[a, b, c]| Some([corner(a)?, corner(b)?, corner(c)?]))
        .collect()
}

/// Intersect a world-space ray with an entity's local-space mesh AABB after
/// transforming it to world space. The 8 local corners are transformed and their
/// world min/max taken, giving a (loose under rotation) enclosing box — tight
/// enough for click picking. Returns the entry distance along the ray.
fn ray_aabb_world(origin: Vec3, dir: Vec3, lmin: Vec3, lmax: Vec3, transform: &WorldTransform3D) -> Option<f32> {
    let mut wmin = Vec3::splat(f32::INFINITY);
    let mut wmax = Vec3::splat(f32::NEG_INFINITY);
    for i in 0..8u8 {
        let corner = Vec3::new(
            if i & 1 == 0 { lmin.x } else { lmax.x },
            if i & 2 == 0 { lmin.y } else { lmax.y },
            if i & 4 == 0 { lmin.z } else { lmax.z },
        );
        let world =
            transform.position().to_glam() + transform.rotation().to_glam() * (corner * transform.scale().to_glam());
        wmin = wmin.min(world);
        wmax = wmax.max(world);
    }
    Ray::try_new(origin.to_script(), dir.to_script())?.intersect_aabb(&acacia_core::engine::aabb3d(wmin, wmax))
}
