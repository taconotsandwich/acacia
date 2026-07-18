    use super::*;
    use crate::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use crate::script_commands::{
        begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, take_commands,
    };
    use acacia_ecs::world::World;
    use glam::{Quat, Vec3};

    /// Reset all thread-local dispatch state and build a world with a single
    /// entity that owns an identity `LocalTransform3D`.
    fn setup() -> (World, FfiEntity) {
        clear_world_ptr();
        exit_deferred();
        let _ = take_commands();
        end_script_overlay();

        let mut world = World::new();
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        let entity = world.spawn();
        world.add_component(
            entity,
            LocalTransform3D {
                position: Vec3::new(0.0, 0.0, 0.0),
                rotation: Quat::from_rotation_z(1.0),
                scale: Vec3::new(2.0, 3.0, 4.0),
            },
        );
        (world, FfiEntity::from(entity))
    }

    fn get_position(entity: FfiEntity) -> FfiVec3 {
        let mut out = FfiVec3 {
            x: f32::NAN,
            y: f32::NAN,
            z: f32::NAN,
        };
        let status = unsafe { acacia_entity_get_position_3d(entity, &mut out) };
        assert_eq!(status, StatusCode::Ok);
        out
    }

    fn get_transform(entity: FfiEntity) -> FfiTransform3D {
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
        let status = unsafe { acacia_entity_get_transform_3d(entity, &mut out) };
        assert_eq!(status, StatusCode::Ok);
        out
    }

    fn set_position(entity: FfiEntity, x: f32, y: f32, z: f32) {
        let pos = FfiVec3 { x, y, z };
        let status = unsafe { acacia_entity_set_position_3d(entity, &pos) };
        assert_eq!(status, StatusCode::Ok);
    }

    fn sample_transform(x: f32, y: f32, z: f32) -> FfiTransform3D {
        FfiTransform3D {
            position: FfiVec3 { x, y, z },
            rotation: FfiQuat {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 1.0,
            },
            scale: FfiVec3 {
                x: 3.0,
                y: 4.0,
                z: 5.0,
            },
        }
    }

