    use super::*;
    use crate::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use crate::script_commands::{
        begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, take_commands,
    };
    use acacia_ecs::world::World;

    /// Reset all thread-local dispatch state and build a world with a single
    /// entity owning a `LocalTransform2D` with distinct, non-default fields.
    fn setup() -> (World, FfiEntity) {
        clear_world_ptr();
        exit_deferred();
        let _ = take_commands();
        end_script_overlay();

        let mut world = World::new();
        world.register_component::<LocalTransform2D>("LocalTransform2D");
        let entity = world.spawn();
        world.add_component(
            entity,
            LocalTransform2D {
                position: Vec2::new(0.0, 0.0),
                rotation: 1.0,
                scale: Vec2::new(2.0, 3.0),
            },
        );
        (world, FfiEntity::from(entity))
    }

    fn get_position(entity: FfiEntity) -> FfiVec2 {
        let mut out = FfiVec2 {
            x: f32::NAN,
            y: f32::NAN,
        };
        let status = unsafe { acacia_entity_get_position_2d(entity, &mut out) };
        assert_eq!(status, StatusCode::Ok);
        out
    }

    fn get_rotation(entity: FfiEntity) -> f32 {
        let mut out = f32::NAN;
        let status = unsafe { acacia_entity_get_rotation_2d(entity, &mut out) };
        assert_eq!(status, StatusCode::Ok);
        out
    }

    fn get_transform(entity: FfiEntity) -> FfiTransform2D {
        let mut out = FfiTransform2D {
            position: FfiVec2 {
                x: f32::NAN,
                y: f32::NAN,
            },
            rotation: f32::NAN,
            scale: FfiVec2 {
                x: f32::NAN,
                y: f32::NAN,
            },
        };
        let status = unsafe { acacia_entity_get_transform_2d(entity, &mut out) };
        assert_eq!(status, StatusCode::Ok);
        out
    }

    fn set_position(entity: FfiEntity, x: f32, y: f32) {
        let pos = FfiVec2 { x, y };
        let status = unsafe { acacia_entity_set_position_2d(entity, &pos) };
        assert_eq!(status, StatusCode::Ok);
    }

    fn set_rotation(entity: FfiEntity, rot: f32) {
        let status = unsafe { acacia_entity_set_rotation_2d(entity, &rot) };
        assert_eq!(status, StatusCode::Ok);
    }

    fn set_transform(entity: FfiEntity, t: FfiTransform2D) {
        let status = unsafe { acacia_entity_set_transform_2d(entity, &t) };
        assert_eq!(status, StatusCode::Ok);
    }

    fn sample_transform(x: f32, y: f32) -> FfiTransform2D {
        FfiTransform2D {
            position: FfiVec2 { x, y },
            rotation: 1.5,
            scale: FfiVec2 { x: 3.0, y: 4.0 },
        }
    }

