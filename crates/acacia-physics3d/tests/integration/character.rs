use acacia_ecs::world::World;
use acacia_physics3d::ffi::character::{
    acacia_character_controller3d_get_ground_normal, acacia_character_controller3d_get_is_grounded,
    acacia_character_controller3d_get_velocity, acacia_character_controller3d_move,
    acacia_character_controller3d_set_skin_width, acacia_character_controller3d_set_slope_limit,
    acacia_character_controller3d_set_step_height,
};
use acacia_physics3d::{CharacterController3D, CharacterMotionBuffer3D};
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode};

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

        let status = acacia_character_controller3d_move(entity, 1.0, 2.0, 3.0);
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

        let status = acacia_character_controller3d_move(entity, 1.0, 0.0, 0.0);
        assert_eq!(status, StatusCode::EntityDead);
    })
    .expect("no world is bound");
}

#[test]
fn character_move_no_world_returns_internal_error() {
    let status = acacia_character_controller3d_move(FfiEntity(1), 1.0, 0.0, 0.0);
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn get_is_grounded_default_false() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        scope.with_mut(|world| world.add_component(e, CharacterController3D::default()));

        let mut out: u8 = 255;
        let status =
            unsafe { acacia_character_controller3d_get_is_grounded(entity, &mut out as *mut u8) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out, 0);
    })
    .expect("no world is bound");
}

#[test]
fn get_is_grounded_returns_1_when_grounded() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let cc = CharacterController3D {
            is_grounded: true,
            ..CharacterController3D::default()
        };
        scope.with_mut(|world| world.add_component(e, cc));

        let mut out: u8 = 0;
        let status =
            unsafe { acacia_character_controller3d_get_is_grounded(entity, &mut out as *mut u8) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out, 1);
    })
    .expect("no world is bound");
}

#[test]
fn get_is_grounded_null_ptr_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status =
            unsafe { acacia_character_controller3d_get_is_grounded(entity, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn get_is_grounded_no_component_returns_not_found() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let mut out: u8 = 0;
        let status =
            unsafe { acacia_character_controller3d_get_is_grounded(entity, &mut out as *mut u8) };
        assert_eq!(status, StatusCode::ComponentNotFound);
    })
    .expect("no world is bound");
}

#[test]
fn get_ground_normal_round_trip() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let cc = CharacterController3D {
            ground_normal: glam::Vec3::new(0.0, 1.0, 0.0),
            ..CharacterController3D::default()
        };
        scope.with_mut(|world| world.add_component(e, cc));

        let mut out = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status = unsafe {
            acacia_character_controller3d_get_ground_normal(entity, &mut out as *mut FfiVec3)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.y, 1.0);
    })
    .expect("no world is bound");
}

#[test]
fn get_ground_normal_null_ptr_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = unsafe {
            acacia_character_controller3d_get_ground_normal(entity, std::ptr::null_mut())
        };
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
        let cc = CharacterController3D {
            velocity: glam::Vec3::new(1.0, 2.0, 3.0),
            ..CharacterController3D::default()
        };
        scope.with_mut(|world| world.add_component(e, cc));

        let mut out = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status =
            unsafe { acacia_character_controller3d_get_velocity(entity, &mut out as *mut FfiVec3) };
        assert_eq!(status, StatusCode::Ok);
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
        let status =
            unsafe { acacia_character_controller3d_get_velocity(entity, std::ptr::null_mut()) };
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
            assert!((cc.skin_width - 0.05).abs() < 1e-6);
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
            assert!((cc.slope_limit - 1.0).abs() < 1e-6);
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
            assert!((cc.step_height - 0.5).abs() < 1e-6);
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

        let mut out: u8 = 0;
        let status =
            unsafe { acacia_character_controller3d_get_is_grounded(entity, &mut out as *mut u8) };
        assert_eq!(status, StatusCode::EntityDead);
    })
    .expect("no world is bound");
}

#[test]
fn get_is_grounded_no_world_returns_internal_error() {
    let mut out: u8 = 0;
    let status =
        unsafe { acacia_character_controller3d_get_is_grounded(FfiEntity(1), &mut out as *mut u8) };
    assert_eq!(status, StatusCode::InternalError);
}
