use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{BodyType, Entity, Quaternion, Vector3};
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::query::filter::With;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, Transform3D, WorldTransform3D};
use acacia_physics_core::inspection::{PhysicsDimension, PhysicsInspectionState, PhysicsPhase, PhysicsPhaseGuard};
use glam::Affine3A;
use hashbrown::HashSet;

use crate::components::Rigidbody3D;
use crate::resources::{PhysicsParentTransformCache3D, PhysicsWorld3D};

type WritebackQuery<'w> = Query<
    'w,
    (
        Entity,
        &'static Rigidbody3D,
        &'static mut Transform3D,
        &'static mut WorldTransform3D,
        Option<&'static Parent>,
    ),
    Active,
>;

pub fn physics_writeback_3d(
    mut query: WritebackQuery<'_>,
    physics_world: Res<PhysicsWorld3D>,
    parent_transforms: Res<PhysicsParentTransformCache3D>,
    inspection: Option<Res<PhysicsInspectionState>>,
) {
    let _phase = PhysicsPhaseGuard::begin(inspection.as_deref(), PhysicsDimension::Dim3, PhysicsPhase::Writeback);
    for (entity, rb, mut transform, mut global_transform, maybe_parent) in query.iter_mut() {
        if rb.body_type() == BodyType::Static {
            continue;
        }
        let Some((world_pos, world_rot)) = physics_world.body_pose(entity) else {
            continue;
        };

        // For child entities, convert the world-space body pose into
        // parent-relative local space. Prefer the parent body pose when
        // available, otherwise use the transform snapshot captured before
        // writeback. A root's local pose is its world pose.
        let parent = maybe_parent.map(|parent| parent.0);
        let (local_pos, local_rot) =
            if let Some((parent_pos, parent_rot)) = parent.and_then(|parent| physics_world.body_pose(parent)) {
                let inv_parent_rot = parent_rot.inverse();
                (
                    (world_pos - parent_pos).transform_by_quaternion(inv_parent_rot),
                    inv_parent_rot * world_rot,
                )
            } else if let Some(parent_global) = parent.and_then(|parent| parent_transforms.get(parent)) {
                local_from_parent_global(parent_global, world_pos, world_rot)
            } else {
                (world_pos, world_rot)
            };

        // A body that did not move keeps both rows unmarked, so propagation
        // and change filters pass it by. Propagation starts from local
        // changes, so a moved body writes its local pose with its world pose.
        let gp = global_transform.position();
        let gr = global_transform.rotation();
        let tp = transform.local_position();
        let tr = transform.local_rotation();
        if acacia_physics_core::f32_slice_bits_equal(
            [gp.x, gp.y, gp.z, gr.x, gr.y, gr.z, gr.w],
            [
                world_pos.x,
                world_pos.y,
                world_pos.z,
                world_rot.x,
                world_rot.y,
                world_rot.z,
                world_rot.w,
            ],
        ) && acacia_physics_core::f32_slice_bits_equal(
            [tp.x, tp.y, tp.z, tr.x, tr.y, tr.z, tr.w],
            [
                local_pos.x,
                local_pos.y,
                local_pos.z,
                local_rot.x,
                local_rot.y,
                local_rot.z,
                local_rot.w,
            ],
        ) {
            continue;
        }

        // Update WorldTransform3D with the world-space position from
        // Rapier so that physics_sync_3d sees the current position.
        *global_transform = acacia_ecs::engine::world_transform_3d(
            world_pos.to_glam(),
            world_rot.to_glam(),
            global_transform.scale().to_glam(),
        );
        transform.set_local_position(local_pos);
        transform.set_local_rotation(local_rot);
    }
}

/// Keeps the world transform of every parent of a rigidbody for the
/// writeback, which asks for no other. A world without a parented body keeps
/// none and reads no transform.
pub fn cache_parent_transforms(
    body_parents: Query<&'static Parent, Active, With<Rigidbody3D>>,
    globals: Query<(Entity, &'static WorldTransform3D), Active>,
    mut cache: ResMut<PhysicsParentTransformCache3D>,
) {
    cache.clear();
    let parents: HashSet<Entity> = body_parents.iter().map(|parent| parent.0).collect();
    if parents.is_empty() {
        return;
    }
    for (entity, transform) in globals.iter() {
        if parents.contains(&entity) {
            cache.insert(entity, *transform);
        }
    }
}

fn local_from_parent_global(
    parent: &WorldTransform3D,
    world_pos: Vector3,
    world_rot: Quaternion,
) -> (Vector3, Quaternion) {
    let parent_affine = Affine3A::from_scale_rotation_translation(
        parent.scale().to_glam(),
        parent.rotation().to_glam(),
        parent.position().to_glam(),
    );
    (
        parent_affine
            .inverse()
            .transform_point3(world_pos.to_glam())
            .to_script(),
        parent.rotation().inverse() * world_rot,
    )
}

#[cfg(test)]
#[path = "../tests/systems/writeback/mod.rs"]
mod tests;
