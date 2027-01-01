use acacia_core::Vector3;
use acacia_ecs::world::World;
use acacia_ffi_abi::Out;
use acacia_physics_core::{CharacterMotionBuffer3D, CollisionFlags, update_character_controller_state};
use acacia_physics3d::CharacterController3D;
use acacia_physics3d_ffi::character::{
    acacia_character_controller3d_get_ground_normal, acacia_character_controller3d_get_is_grounded,
    acacia_character_controller3d_get_velocity, acacia_character_controller3d_move_by,
    acacia_character_controller3d_set_skin_width, acacia_character_controller3d_set_slope_limit,
    acacia_character_controller3d_set_step_height,
};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiEntity, StatusCode};

use crate::{ZERO, written};

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<CharacterController3D>("CharacterController3D");
    world.insert_resource(CharacterMotionBuffer3D::new());
    world
}

#[test]
fn character_move_queues_motion() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        scope.with_mut(|world| world.add_component(e, CharacterController3D::default()));

        let status = acacia_character_controller3d_move_by(entity, 1.0, 2.0, 3.0);
        assert_eq!(status, StatusCode::Ok);

        scope.with_mut(|world| {
            let buffer = world.get_resource::<CharacterMotionBuffer3D>().unwrap();
            assert_eq!(buffer.len(), 1);
        });
    })
    .expect("no world is bound");
}

#[test]
fn character_move_dead_entity_returns_entity_dead() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let status = acacia_character_controller3d_move_by(entity, 1.0, 0.0, 0.0);
        assert_eq!(status, StatusCode::EntityDead);
    })
    .expect("no world is bound");
}

#[test]
fn character_move_no_world_returns_internal_error() {
    let status = acacia_character_controller3d_move_by(FfiEntity(1), 1.0, 0.0, 0.0);
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn get_is_grounded_default_false() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        scope.with_mut(|world| world.add_component(e, CharacterController3D::default()));

        assert_eq!(
            written(u8::MAX, |out| acacia_character_controller3d_get_is_grounded(
                entity, out
            )),
            Ok(0)
        );
    })
    .expect("no world is bound");
}

#[test]
fn get_is_grounded_returns_1_when_grounded() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let mut cc = CharacterController3D::default();
        update_character_controller_state(
            &mut cc,
            Vector3::ZERO,
            Vector3::ZERO,
            CollisionFlags::BELOW,
            None,
            Vector3::UNIT_Y,
        );
        scope.with_mut(|world| world.add_component(e, cc));

        assert_eq!(
            written(u8::MAX, |out| acacia_character_controller3d_get_is_grounded(
                entity, out
            )),
            Ok(1)
        );
    })
    .expect("no world is bound");
}

#[test]
fn get_is_grounded_null_ptr_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = acacia_character_controller3d_get_is_grounded(entity, Out::null());
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn get_is_grounded_no_component_returns_not_found() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = written(u8::MAX, |out| {
            acacia_character_controller3d_get_is_grounded(entity, out)
        });
        assert_eq!(status, Err(StatusCode::ComponentNotFound));
    })
    .expect("no world is bound");
}

#[test]
fn get_ground_normal_round_trip() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let mut cc = CharacterController3D::default();
        update_character_controller_state(
            &mut cc,
            Vector3::ZERO,
            Vector3::ZERO,
            CollisionFlags::BELOW,
            None,
            Vector3::UNIT_Y,
        );
        scope.with_mut(|world| world.add_component(e, cc));

        let out = written(ZERO, |out| acacia_character_controller3d_get_ground_normal(entity, out))
            .expect("the controller has a ground normal");
        assert_eq!(out.y, 1.0);
    })
    .expect("no world is bound");
}

#[test]
fn get_ground_normal_null_ptr_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = acacia_character_controller3d_get_ground_normal(entity, Out::null());
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn get_velocity_round_trip() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let mut cc = CharacterController3D::default();
        update_character_controller_state(
            &mut cc,
            Vector3::ZERO,
            Vector3::new(1.0, 2.0, 3.0),
            CollisionFlags::NONE,
            None,
            Vector3::UNIT_Y,
        );
        scope.with_mut(|world| world.add_component(e, cc));

        let out = written(ZERO, |out| acacia_character_controller3d_get_velocity(entity, out))
            .expect("the controller has a velocity");
        assert_eq!(out.x, 1.0);
        assert_eq!(out.y, 2.0);
        assert_eq!(out.z, 3.0);
    })
    .expect("no world is bound");
}

#[test]
fn get_velocity_null_ptr_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = acacia_character_controller3d_get_velocity(entity, Out::null());
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn set_skin_width() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        scope.with_mut(|world| world.add_component(e, CharacterController3D::default()));

        let status = acacia_character_controller3d_set_skin_width(entity, 0.05);
        assert_eq!(status, StatusCode::Ok);

        scope.with_mut(|world| {
            let cc = world.get_component::<CharacterController3D>(e).unwrap();
            assert!((cc.skin_width() - 0.05).abs() < 1e-6);
        });
    })
    .expect("no world is bound");
}

#[test]
fn set_slope_limit() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        scope.with_mut(|world| world.add_component(e, CharacterController3D::default()));

        let status = acacia_character_controller3d_set_slope_limit(entity, 1.0);
        assert_eq!(status, StatusCode::Ok);

        scope.with_mut(|world| {
            let cc = world.get_component::<CharacterController3D>(e).unwrap();
            assert!((cc.slope_limit() - 1.0).abs() < 1e-6);
        });
    })
    .expect("no world is bound");
}

#[test]
fn set_step_height() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        scope.with_mut(|world| world.add_component(e, CharacterController3D::default()));

        let status = acacia_character_controller3d_set_step_height(entity, 0.5);
        assert_eq!(status, StatusCode::Ok);

        scope.with_mut(|world| {
            let cc = world.get_component::<CharacterController3D>(e).unwrap();
            assert!((cc.step_height() - 0.5).abs() < 1e-6);
        });
    })
    .expect("no world is bound");
}

#[test]
fn set_skin_width_no_component_returns_not_found() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = acacia_character_controller3d_set_skin_width(entity, 0.05);
        assert_eq!(status, StatusCode::ComponentNotFound);
    })
    .expect("no world is bound");
}

#[test]
fn set_skin_width_dead_entity_returns_entity_dead() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let status = acacia_character_controller3d_set_skin_width(entity, 0.05);
        assert_eq!(status, StatusCode::EntityDead);
    })
    .expect("no world is bound");
}

#[test]
fn set_skin_width_no_world_returns_internal_error() {
    let status = acacia_character_controller3d_set_skin_width(FfiEntity(1), 0.05);
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn get_is_grounded_dead_entity_returns_entity_dead() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let status = written(u8::MAX, |out| {
            acacia_character_controller3d_get_is_grounded(entity, out)
        });
        assert_eq!(status, Err(StatusCode::EntityDead));
    })
    .expect("no world is bound");
}

#[test]
fn get_is_grounded_no_world_returns_internal_error() {
    let status = written(u8::MAX, |out| {
        acacia_character_controller3d_get_is_grounded(FfiEntity(1), out)
    });
    assert_eq!(status, Err(StatusCode::InternalError));
}
