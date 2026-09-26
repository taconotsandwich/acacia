use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, GlobalTransform3D, LocalTransform3D, World};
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

pub fn physics_writeback_exclusive(world: &mut World) {
    let snapshots = collect_writeback_data(world);
    for (entity, new_global, new_local) in snapshots {
        world.add_component(entity, new_global);
        world.add_component(entity, new_local);
    }
}

fn collect_writeback_data(world: &World) -> Vec<(Entity, GlobalTransform3D, LocalTransform3D)> {
    let physics_world = world.resource::<PhysicsWorld3D>();
    let mut out = Vec::new();
    let rb_tid = ComponentTypeId::of::<Rigidbody3D>();
    for table in world.archetypes().tables(Active) {
        if !table.has_component(rb_tid) {
            continue;
        }
        for (_, entity) in table.rows(Active) {
            if !world.is_component_enabled::<Rigidbody3D>(entity)
                || (world.get_component::<LocalTransform3D>(entity).is_some()
                    && !world.is_component_enabled::<LocalTransform3D>(entity))
                || (world.get_component::<GlobalTransform3D>(entity).is_some()
                    && !world.is_component_enabled::<GlobalTransform3D>(entity))
            {
                continue;
            }
            let Some(rb) = world.get_component::<Rigidbody3D>(entity) else {
                continue;
            };
            if rb.body_type == BodyType3D::Static {
                continue;
            }
            let Some((world_pos, world_rot)) = physics_world.body_pose(entity) else {
                continue;
            };

            let prev_global = world
                .get_component::<GlobalTransform3D>(entity)
                .map(|transform| *transform)
                .unwrap_or_else(GlobalTransform3D::identity);
            let prev_local = world
                .get_component::<LocalTransform3D>(entity)
                .map(|transform| *transform)
                .unwrap_or_else(LocalTransform3D::identity);

            let new_global = GlobalTransform3D {
                position: world_pos,
                rotation: world_rot,
                scale: prev_global.scale,
            };

            let parent_entity = world
                .get_component::<Parent>(entity)
                .filter(|_| world.is_component_enabled::<Parent>(entity))
                .map(|parent| parent.0);
            let new_local = if let Some(parent_entity) = parent_entity {
                if let Some((parent_pos, parent_rot)) = physics_world.body_pose(parent_entity) {
                    let inv_parent_rot = parent_rot.inverse();
                    LocalTransform3D {
                        position: inv_parent_rot * (world_pos - parent_pos),
                        rotation: inv_parent_rot * world_rot,
                        scale: prev_local.scale,
                    }
                } else if let Some(parent_global) = world
                    .get_component::<GlobalTransform3D>(parent_entity)
                    .filter(|_| {
                        world.is_active_in_hierarchy(parent_entity)
                            && world.is_component_enabled::<GlobalTransform3D>(parent_entity)
                    })
                {
                    let (position, rotation) =
                        local_from_parent_global(&parent_global, world_pos, world_rot);
                    LocalTransform3D {
                        position,
                        rotation,
                        scale: prev_local.scale,
                    }
                } else {
                    LocalTransform3D {
                        position: world_pos,
                        rotation: world_rot,
                        scale: prev_local.scale,
                    }
                }
            } else {
                LocalTransform3D {
                    position: world_pos,
                    rotation: world_rot,
                    scale: prev_local.scale,
                }
            };

            out.push((entity, new_global, new_local));
        }
    }
    out
}

#[cfg(test)]
#[path = "../tests/systems/writeback/mod.rs"]
mod tests;
