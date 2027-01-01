use acacia_core::Vector2;
use super::*;
use crate::ffi::world_ptr::enter_world;
use crate::script_commands::{begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, take_commands};
use acacia_ecs::world::World;
use acacia_ffi_abi::out_value;

/// Reset all thread-local dispatch state and build a world with a single
/// entity owning a `Transform2D` with distinct, non-default fields.
fn setup() -> (World, FfiEntity) {
    exit_deferred();
    let _ = take_commands();
    end_script_overlay();

    let mut world = World::new();
    world.register_component::<Transform2D>("Transform2D");
    let entity = world.spawn();
    world.add_component(
        entity,
        Transform2D::identity()
            .with_local_position(Vector2::new(0.0, 0.0))
            .with_local_rotation(1.0)
            .with_local_scale(Vector2::new(2.0, 3.0)),
    );
    (world, FfiEntity::from(entity))
}

/// A sentinel the getters overwrite; any field left unwritten fails later
/// comparisons.
const NAN_VEC2: FfiVec2 = FfiVec2 {
    x: f32::NAN,
    y: f32::NAN,
};

fn get_position(entity: FfiEntity) -> FfiVec2 {
    let mut out = NAN_VEC2;
    let status = acacia_transform2d_get_position(entity, Out::from(&mut out));
    assert_eq!(status, StatusCode::Ok);
    out
}

fn get_rotation(entity: FfiEntity) -> f32 {
    let (status, out) = out_value(|out| acacia_transform2d_get_rotation(entity, out));
    assert_eq!(status, StatusCode::Ok);
    out
}

fn get_transform(entity: FfiEntity) -> FfiTransform2D {
    let mut out = FfiTransform2D {
        position: NAN_VEC2,
        rotation: f32::NAN,
        scale: NAN_VEC2,
    };
    let status = acacia_transform2d_get(entity, Out::from(&mut out));
    assert_eq!(status, StatusCode::Ok);
    out
}

fn set_position(entity: FfiEntity, x: f32, y: f32) {
    let pos = FfiVec2 { x, y };
    let status = acacia_transform2d_set_position(entity, Some(&pos));
    assert_eq!(status, StatusCode::Ok);
}

fn set_rotation(entity: FfiEntity, rot: f32) {
    let status = acacia_transform2d_set_rotation(entity, Some(&rot));
    assert_eq!(status, StatusCode::Ok);
}

fn set_transform(entity: FfiEntity, t: FfiTransform2D) {
    let status = acacia_transform2d_set(entity, Some(&t));
    assert_eq!(status, StatusCode::Ok);
}

fn sample_transform(x: f32, y: f32) -> FfiTransform2D {
    FfiTransform2D {
        position: FfiVec2 { x, y },
        rotation: 1.5,
        scale: FfiVec2 { x: 3.0, y: 4.0 },
    }
}
