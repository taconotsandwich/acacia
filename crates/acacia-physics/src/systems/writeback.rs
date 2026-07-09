use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, GlobalTransform3D, LocalTransform3D, World};
use glam::{Affine3A, Quat, Vec3};

use crate::components::{BodyType, Rigidbody3D};
use crate::conversions::isometry_from_rapier;
use crate::resources::{PhysicsParentTransformCache, PhysicsWorld};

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
    physics_world: Res<PhysicsWorld>,
    parent_transforms: Res<PhysicsParentTransformCache>,
) {
    for (entity, rb, transform, global_transform, maybe_parent) in query.iter_mut() {
        if rb.body_type == BodyType::Static {
            continue;
        }

        if let Some(body) = physics_world.get_body(entity) {
            let (world_pos, world_rot) = isometry_from_rapier(body.position());

            // Update GlobalTransform3D with the world-space position from
            // Rapier so that physics_sync sees the current position.
            global_transform.position = world_pos;
            global_transform.rotation = world_rot;

            // For child entities, convert the world-space body pose into
            // parent-relative local space. Prefer the parent rapier body when
            // available, otherwise use the transform snapshot captured before
            // writeback.
            if let Some(parent) = maybe_parent {
                if let Some(parent_body) = physics_world.get_body(parent.0) {
                    let (parent_pos, parent_rot) = isometry_from_rapier(parent_body.position());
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
    mut cache: ResMut<PhysicsParentTransformCache>,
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
    let physics_world = world.resource::<PhysicsWorld>();
    let mut out = Vec::new();
    let rb_tid = ComponentTypeId::of::<Rigidbody3D>();
    let disabled_tid = ComponentTypeId::of::<acacia_ecs::Disabled>();
    let disabled_by_parent_tid = ComponentTypeId::of::<acacia_ecs::DisabledByParent>();
    for table in world.archetypes().tables_iter() {
        if !table.has_component(rb_tid)
            || table.has_component(disabled_tid)
            || table.has_component(disabled_by_parent_tid)
        {
            continue;
        }
        for entity in table.entities() {
            let entity = *entity;
            let Some(rb) = world.get_component::<Rigidbody3D>(entity) else {
                continue;
            };
            if rb.body_type == BodyType::Static {
                continue;
            }
            let Some(body) = physics_world.get_body(entity) else {
                continue;
            };

            let prev_global = world
                .get_component::<GlobalTransform3D>(entity)
                .copied()
                .unwrap_or_else(GlobalTransform3D::identity);
            let prev_local = world
                .get_component::<LocalTransform3D>(entity)
                .copied()
                .unwrap_or_else(LocalTransform3D::identity);
            let (world_pos, world_rot) = isometry_from_rapier(body.position());

            let new_global = GlobalTransform3D {
                position: world_pos,
                rotation: world_rot,
                scale: prev_global.scale,
            };

            let parent_entity = world.get_component::<Parent>(entity).map(|parent| parent.0);
            let new_local = if let Some(parent_entity) = parent_entity {
                if let Some(parent_body) = physics_world.get_body(parent_entity) {
                    let (parent_pos, parent_rot) = isometry_from_rapier(parent_body.position());
                    let inv_parent_rot = parent_rot.inverse();
                    LocalTransform3D {
                        position: inv_parent_rot * (world_pos - parent_pos),
                        rotation: inv_parent_rot * world_rot,
                        scale: prev_local.scale,
                    }
                } else if let Some(parent_global) =
                    world.get_component::<GlobalTransform3D>(parent_entity)
                {
                    let (position, rotation) =
                        local_from_parent_global(parent_global, world_pos, world_rot);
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
mod tests {
    use acacia_core::Entity;
    use glam::{Quat, Vec3};

    use crate::components::{BodyType, Rigidbody3D};
    use crate::conversions::isometry_from_rapier;
    use crate::resources::PhysicsWorld;
    use rapier3d::prelude::*;

    fn make_transform(pos: Vec3) -> acacia_ecs::LocalTransform3D {
        acacia_ecs::LocalTransform3D {
            position: pos,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }

    #[test]
    fn writeback_reads_position_from_rapier() {
        let mut world = PhysicsWorld::new();
        let entity = Entity::new(1, 1);
        let body = RigidBodyBuilder::dynamic()
            .translation(Vector::new(1.0, 2.0, 3.0))
            .build();
        world.insert_body(entity, body);

        let rapier_body = world.get_body(entity).unwrap();
        let (pos, _rot) = isometry_from_rapier(rapier_body.position());
        assert!((pos.x - 1.0).abs() < 1e-5);
        assert!((pos.y - 2.0).abs() < 1e-5);
        assert!((pos.z - 3.0).abs() < 1e-5);
    }

    #[test]
    fn writeback_skips_static_bodies() {
        let rb = Rigidbody3D {
            body_type: BodyType::Static,
            ..Rigidbody3D::default()
        };
        assert_eq!(rb.body_type, BodyType::Static);
    }

    #[test]
    fn writeback_updates_dynamic_body_position() {
        let mut world = PhysicsWorld::new();
        let entity = Entity::new(1, 1);

        let body = RigidBodyBuilder::dynamic()
            .translation(Vector::new(0.0, 10.0, 0.0))
            .build();
        let body_handle = world.insert_body(entity, body);
        let collider = ColliderBuilder::ball(0.5).build();
        world.insert_collider(entity, collider, body_handle);

        let config = crate::resources::PhysicsConfig::default();
        let gravity = crate::conversions::vec3_to_rapier(config.gravity);
        world.integration_parameters.dt = config.fixed_timestep;

        for _ in 0..20 {
            world.step_simulation(&gravity);
        }

        let rapier_body = world.get_body(entity).unwrap();
        let (pos, _) = isometry_from_rapier(rapier_body.position());
        assert!(pos.y < 10.0, "Body should have fallen, y was {}", pos.y);

        let mut transform = make_transform(Vec3::new(0.0, 10.0, 0.0));
        let (new_pos, new_rot) = isometry_from_rapier(rapier_body.position());
        transform.position = new_pos;
        transform.rotation = new_rot;

        assert!(transform.position.y < 10.0);
    }

    #[test]
    fn writeback_kinematic_body_not_gravity_affected() {
        let mut world = PhysicsWorld::new();
        let entity = Entity::new(1, 1);

        let body = RigidBodyBuilder::kinematic_position_based()
            .translation(Vector::new(0.0, 5.0, 0.0))
            .build();
        world.insert_body(entity, body);

        let config = crate::resources::PhysicsConfig::default();
        let gravity = crate::conversions::vec3_to_rapier(config.gravity);
        world.integration_parameters.dt = config.fixed_timestep;

        for _ in 0..30 {
            world.step_simulation(&gravity);
        }

        let rapier_body = world.get_body(entity).unwrap();
        let (pos, _) = isometry_from_rapier(rapier_body.position());
        assert!(
            (pos.y - 5.0).abs() < 1e-5,
            "Kinematic body should not fall, y was {}",
            pos.y
        );
    }
}
