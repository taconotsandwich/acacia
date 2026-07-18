use super::*;

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::world::World;
    use acacia_ecs::GlobalTransform3D;
    use acacia_physics3d::{
        BodyType, Collider3D, ColliderProps3D, CollisionMatrix3D, Physics3DConfig, PhysicsWorld3D,
        Rigidbody3D,
    };
    use acacia_physics3d_rapier::RapierBackend3D;
    use acacia_scripting_core::ffi::entity::acacia_entity_create;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use acacia_scripting_core::{FfiBVec3, FfiBodyType};
    use glam::{Quat, Vec3};

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<acacia_physics3d::Rigidbody3D>("Rigidbody3D");
        world
    }

    fn setup_world_with_physics() -> World {
        let mut world = setup_world();
        world.insert_resource(PhysicsWorld3D::from_backend(Box::new(
            RapierBackend3D::new(),
        )));
        world
    }

    fn make_global(pos: Vec3) -> GlobalTransform3D {
        GlobalTransform3D {
            position: pos,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }

    /// Register a live physics body for `e` from neutral components -- the same
    /// path `physics_sync` uses -- so these tests never touch rapier types.
    fn sync_body(
        world: &mut World,
        e: acacia_core::Entity,
        rb: Rigidbody3D,
        pos: Vec3,
        collider: Option<Collider3D>,
        props: Option<ColliderProps3D>,
    ) {
        let matrix = CollisionMatrix3D::all();
        let config = Physics3DConfig::default();
        world.resource_mut::<PhysicsWorld3D>().sync_entity(
            e,
            &rb,
            &make_global(pos),
            collider.as_ref(),
            props.as_ref(),
            None,
            &matrix,
            &config,
        );
    }

    fn sync_kinematic(world: &mut World, e: acacia_core::Entity) {
        sync_body(
            world,
            e,
            Rigidbody3D {
                body_type: BodyType::Kinematic,
                ..Rigidbody3D::default()
            },
            Vec3::ZERO,
            None,
            None,
        );
    }

    /// Advance the sim one fixed step so a kinematic body's queued next pose
    /// becomes its current pose, then read that pose back through the neutral
    /// facade (the facade exposes the current pose, not the queued one).
    fn stepped_pose(world: &mut World, e: acacia_core::Entity) -> (Vec3, Quat) {
        world
            .resource_mut::<PhysicsWorld3D>()
            .step(&Physics3DConfig::default());
        world.resource::<PhysicsWorld3D>().body_pose(e).unwrap()
    }

    include!("tests/body.rs");
    include!("tests/forces.rs");
    include!("tests/deferred.rs");
}
