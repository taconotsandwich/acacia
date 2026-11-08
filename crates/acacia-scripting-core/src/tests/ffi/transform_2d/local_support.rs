use super::*;
use std::mem::MaybeUninit;
use crate::ffi::world_ptr::enter_world;
use crate::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, take_commands,
};
use acacia_ecs::world::World;

/// Reset all thread-local dispatch state and build a world with a single
/// entity owning a `LocalTransform2D` with distinct, non-default fields.
fn setup() -> (World, FfiEntity) {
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
    let mut out = MaybeUninit::uninit();
    let status = acacia_entity_get_position_2d(entity, Some(&mut out));
    assert_eq!(status, StatusCode::Ok);
    // SAFETY: the export returned Ok, so it wrote the slot.
    unsafe { out.assume_init() }
}

fn get_rotation(entity: FfiEntity) -> f32 {
    let mut out = MaybeUninit::uninit();
    let status = acacia_entity_get_rotation_2d(entity, Some(&mut out));
    assert_eq!(status, StatusCode::Ok);
    // SAFETY: the export returned Ok, so it wrote the slot.
    unsafe { out.assume_init() }
}

fn get_transform(entity: FfiEntity) -> FfiTransform2D {
    let mut out = MaybeUninit::uninit();
    let status = acacia_entity_get_transform_2d(entity, Some(&mut out));
    assert_eq!(status, StatusCode::Ok);
    // SAFETY: the export returned Ok, so it wrote the slot.
    unsafe { out.assume_init() }
}

fn set_position(entity: FfiEntity, x: f32, y: f32) {
    let pos = FfiVec2 { x, y };
    let status = acacia_entity_set_position_2d(entity, Some(&pos));
    assert_eq!(status, StatusCode::Ok);
}

fn set_rotation(entity: FfiEntity, rot: f32) {
    let status = acacia_entity_set_rotation_2d(entity, Some(&rot));
    assert_eq!(status, StatusCode::Ok);
}

fn set_transform(entity: FfiEntity, t: FfiTransform2D) {
    let status = acacia_entity_set_transform_2d(entity, Some(&t));
    assert_eq!(status, StatusCode::Ok);
}

fn sample_transform(x: f32, y: f32) -> FfiTransform2D {
    FfiTransform2D {
        position: FfiVec2 { x, y },
        rotation: 1.5,
        scale: FfiVec2 { x: 3.0, y: 4.0 },
    }
}
