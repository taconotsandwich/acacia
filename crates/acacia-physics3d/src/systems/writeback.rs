use acacia_core::Entity;
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, GlobalTransform3D, LocalTransform3D};
use glam::{Affine3A, Quat, Vec3};

use crate::components::{BodyType3D, Rigidbody3D};
use crate::resources::{PhysicsParentTransformCache3D, PhysicsWorld3D};

pub fn physics_writeback(
    mut query: Query<
        (
            Entity,
            &Rigidbody3D,
            &mut LocalTransform3D,
            &mut GlobalTransform3D,
            Option<&Parent>,
        ),
        Active,
    >,
    physics_world: Res<PhysicsWorld3D>,
    parent_transforms: Res<PhysicsParentTransformCache3D>,
) {
    for (entity, rb, transform, global_transform, maybe_parent) in query.iter_mut() {
        if rb.body_type == BodyType3D::Static {
            continue;
        }

        if let Some((world_pos, world_rot)) = physics_world.body_pose(entity) {
            // Update GlobalTransform3D with the world-space position from
            // Rapier so that physics_sync sees the current position.
            global_transform.position = world_pos;
            global_transform.rotation = world_rot;

            // For child entities, convert the world-space body pose into
            // parent-relative local space. Prefer the parent body pose when
            // available, otherwise use the transform snapshot captured before
            // writeback.
            if let Some(parent) = maybe_parent {
                if let Some((parent_pos, parent_rot)) = physics_world.body_pose(parent.0) {
                    let inv_parent_rot = parent_rot.inverse();
                    transform.position = inv_parent_rot * (world_pos - parent_pos);
                    transform.rotation = inv_parent_rot * world_rot;
                    continue;
                }
                if let Some(parent_global) = parent_transforms.get(parent.0) {
                    let (local_pos, local_rot) =
                        local_from_parent_global(parent_global, world_pos, world_rot);
                    transform.position = local_pos;
                    transform.rotation = local_rot;
                    continue;
                }
            }

            // Root entity: world == local.
            transform.position = world_pos;
            transform.rotation = world_rot;
        }
    }
}

pub fn cache_parent_transforms(
    globals: Query<(Entity, &'static GlobalTransform3D), Active>,
    mut cache: ResMut<PhysicsParentTransformCache3D>,
) {
    cache.clear();
    for (entity, transform) in globals.iter() {
        cache.insert(entity, *transform);
    }
}

fn local_from_parent_global(
    parent: &GlobalTransform3D,
    world_pos: Vec3,
    world_rot: Quat,
) -> (Vec3, Quat) {
    let parent_affine =
        Affine3A::from_scale_rotation_translation(parent.scale, parent.rotation, parent.position);
    (
        parent_affine.inverse().transform_point3(world_pos),
        parent.rotation.inverse() * world_rot,
    )
}

#[cfg(test)]
#[path = "../tests/systems/writeback/mod.rs"]
mod tests;
