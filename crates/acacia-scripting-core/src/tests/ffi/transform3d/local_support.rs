use super::*;
use crate::ffi::world_ptr::enter_world;
use crate::script_commands::{begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, take_commands};
use acacia_ecs::world::World;
use acacia_core::{Quaternion, Vector3};

/// Reset all thread-local dispatch state and build a world with a single
/// entity that owns an identity `Transform3D`.
fn setup() -> (World, FfiEntity) {
    exit_deferred();
    let _ = take_commands();
    end_script_overlay();

    let mut world = World::new();
    world.register_component::<Transform3D>("Transform3D");
    let entity = world.spawn();
    world.add_component(
        entity,
        Transform3D::identity()
            .with_local_position(Vector3::new(0.0, 0.0, 0.0))
            .with_local_rotation(Quaternion::create_from_axis_angle(Vector3::UNIT_Z, 1.0))
            .with_local_scale(Vector3::new(2.0, 3.0, 4.0)),
    );
    (world, FfiEntity::from(entity))
}

fn get_position(entity: FfiEntity) -> FfiVec3 {
    let mut out = FfiVec3::from(Vector3::splat(f32::NAN));
    let status = acacia_transform3d_get_position(entity, Out::from(&mut out));
    assert_eq!(status, StatusCode::Ok);
    out
}

fn get_transform(entity: FfiEntity) -> FfiTransform3D {
    let mut out = FfiTransform3D {
        position: Vector3::splat(f32::NAN).into(),
        rotation: Quaternion::from_array([f32::NAN; 4]).into(),
        scale: Vector3::splat(f32::NAN).into(),
    };
    let status = acacia_transform3d_get(entity, Out::from(&mut out));
    assert_eq!(status, StatusCode::Ok);
    out
}

fn set_position(entity: FfiEntity, x: f32, y: f32, z: f32) {
    let pos = FfiVec3 { x, y, z };
    let status = acacia_transform3d_set_position(entity, Some(&pos));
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
        scale: FfiVec3 { x: 3.0, y: 4.0, z: 5.0 },
    }
}
