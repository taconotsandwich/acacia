use super::*;
use acacia_animation3d::root_motion::RootMotionDelta;
use acacia_core::Vector3;
use acacia_ecs::World;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use glam::{Quat, Vec3};

#[test]
fn root_motion_delta_checks_out_pointer_entity_liveness_and_component() {
    let mut world = World::new();
    let entity = world.spawn();
    let ffi_entity = FfiEntity::from(entity);
    let mut delta = FfiRootMotionDelta {
        translation: Vector3::splat(99.0),
        rotation: Quat::from_rotation_x(1.0).into(),
    };

    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_animator3d_get_root_motion_delta(ffi_entity, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_animator3d_get_root_motion_delta(ffi_entity, Out::from(&mut delta)),
            StatusCode::Ok
        );
        assert_eq!(delta.translation, Vector3::ZERO);
        assert_eq!(Quat::from(delta.rotation), Quat::IDENTITY);
    })
    .expect("no world is bound");

    let expected_rotation = Quat::from_rotation_y(0.5);
    world.insert(
        entity,
        RootMotionDelta {
            translation: Vec3::new(1.5, -2.0, 3.25),
            rotation: expected_rotation,
        },
    );
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_animator3d_get_root_motion_delta(ffi_entity, Out::from(&mut delta)),
            StatusCode::Ok
        );
        assert_eq!(delta.translation, Vector3::new(1.5, -2.0, 3.25));
        assert!((Quat::from(delta.rotation).dot(expected_rotation)).abs() > 0.9999);
    })
    .expect("no world is bound");

    assert!(world.despawn(entity));
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_animator3d_get_root_motion_delta(ffi_entity, Out::from(&mut delta)),
            StatusCode::EntityDead
        );
    })
    .expect("no world is bound");
}
