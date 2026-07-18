    use super::*;
    use crate::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use crate::script_commands::{
        begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, take_commands,
    };
    use acacia_ecs::hierarchy::{Children, Parent};
    use acacia_ecs::world::World;
    use glam::{Quat, Vec3};

    /// Build a world with the transform + hierarchy components registered.
    fn fresh_world() -> World {
        clear_world_ptr();
        exit_deferred();
        let _ = take_commands();
        end_script_overlay();

        let mut world = World::new();
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        world.register_component::<Parent>("Parent");
        world.register_component::<Children>("Children");
        world
    }

    /// Spawn a root entity with the given local transform and a matching global
    /// (as transform propagation would have produced at start-of-phase).
    fn spawn_root(world: &mut World, local: LocalTransform3D) -> FfiEntity {
        let e = world.spawn();
        world.add_component(e, local);
        world.add_component(
            e,
            GlobalTransform3D {
                position: local.position,
                rotation: local.rotation,
                scale: local.scale,
            },
        );
        FfiEntity::from(e)
    }

    fn set_position(entity: FfiEntity, x: f32, y: f32, z: f32) {
        let pos = FfiVec3 { x, y, z };
        let status = unsafe { acacia_entity_set_position_3d(entity, &pos) };
        assert_eq!(status, StatusCode::Ok);
    }

    fn set_transform(entity: FfiEntity, t: FfiTransform3D) {
        let status = unsafe { acacia_entity_set_transform_3d(entity, &t) };
        assert_eq!(status, StatusCode::Ok);
    }

    fn get_global_position(entity: FfiEntity) -> Vec3 {
        let mut out = FfiVec3 {
            x: f32::NAN,
            y: f32::NAN,
            z: f32::NAN,
        };
        let status = unsafe { acacia_entity_get_global_position_3d(entity, &mut out) };
        assert_eq!(status, StatusCode::Ok);
        Vec3::new(out.x, out.y, out.z)
    }

    fn get_global_rotation(entity: FfiEntity) -> Quat {
        let mut out = FfiQuat {
            x: f32::NAN,
            y: f32::NAN,
            z: f32::NAN,
            w: f32::NAN,
        };
        let status = unsafe { acacia_entity_get_global_rotation_3d(entity, &mut out) };
        assert_eq!(status, StatusCode::Ok);
        Quat::from_xyzw(out.x, out.y, out.z, out.w)
    }

    fn get_global_transform(entity: FfiEntity) -> (Vec3, Quat, Vec3) {
        let mut out = FfiTransform3D {
            position: FfiVec3 {
                x: f32::NAN,
                y: f32::NAN,
                z: f32::NAN,
            },
            rotation: FfiQuat {
                x: f32::NAN,
                y: f32::NAN,
                z: f32::NAN,
                w: f32::NAN,
            },
            scale: FfiVec3 {
                x: f32::NAN,
                y: f32::NAN,
                z: f32::NAN,
            },
        };
        let status = unsafe { acacia_entity_get_global_transform_3d(entity, &mut out) };
        assert_eq!(status, StatusCode::Ok);
        (
            Vec3::new(out.position.x, out.position.y, out.position.z),
            Quat::from_xyzw(
                out.rotation.x,
                out.rotation.y,
                out.rotation.z,
                out.rotation.w,
            ),
            Vec3::new(out.scale.x, out.scale.y, out.scale.z),
        )
    }

    fn assert_vec3_eq(actual: Vec3, expected: Vec3, what: &str) {
        assert!(
            (actual - expected).length() < 1e-4,
            "{what}: expected {expected:?}, got {actual:?}"
        );
    }

    fn assert_quat_eq(actual: Quat, expected: Quat, what: &str) {
        // Quaternions q and -q represent the same rotation.
        let dot = actual.dot(expected).abs();
        assert!(
            dot > 0.9999,
            "{what}: expected {expected:?}, got {actual:?} (|dot|={dot})"
        );
    }
