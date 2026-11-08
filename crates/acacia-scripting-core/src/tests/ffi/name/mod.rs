use acacia_ecs::world::World;

use super::*;
use crate::ffi::entity::acacia_entity_create;
use crate::ffi::world_ptr::enter_world;

fn setup() -> World {
    let mut world = World::new();
    world.register_component::<acacia_ecs::tags::Name>("Name");
    world
}

#[test]
fn set_and_get_name_round_trip() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let name = b"TestEntity";
        let status = unsafe { acacia_entity_set_name(entity, name.as_ptr(), name.len() as i32) };
        assert_eq!(status, StatusCode::Ok);

        let mut buf = [0u8; 64];
        let len = unsafe { acacia_entity_get_name(entity, buf.as_mut_ptr(), buf.len() as i32) };
        assert_eq!(len, 10);
        assert_eq!(&buf[..len as usize], b"TestEntity");
    })
    .expect("no world is bound");
}

#[test]
fn get_name_null_buffer_returns_negative_required_size() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let name = b"Hello";
        unsafe { acacia_entity_set_name(entity, name.as_ptr(), name.len() as i32) };

        let len = unsafe { acacia_entity_get_name(entity, std::ptr::null_mut(), 0) };
        assert_eq!(len, -5);
    })
    .expect("no world is bound");
}

#[test]
fn get_name_buffer_too_small_returns_negative_required_size() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let name = b"Hello";
        unsafe { acacia_entity_set_name(entity, name.as_ptr(), name.len() as i32) };

        let mut buf = [0u8; 2];
        let len = unsafe { acacia_entity_get_name(entity, buf.as_mut_ptr(), buf.len() as i32) };
        assert_eq!(len, -5);
    })
    .expect("no world is bound");
}

#[test]
fn get_name_no_name_returns_zero() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let mut buf = [0u8; 64];
        let len = unsafe { acacia_entity_get_name(entity, buf.as_mut_ptr(), buf.len() as i32) };
        assert_eq!(len, 0);
    })
    .expect("no world is bound");
}

#[test]
fn get_name_dead_entity_returns_zero() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let name = b"Alive";
        unsafe { acacia_entity_set_name(entity, name.as_ptr(), name.len() as i32) };
        crate::ffi::entity::acacia_entity_destroy(entity);

        let mut buf = [0u8; 64];
        let len = unsafe { acacia_entity_get_name(entity, buf.as_mut_ptr(), buf.len() as i32) };
        assert_eq!(len, 0);
    })
    .expect("no world is bound");
}

#[test]
fn set_name_dead_entity_returns_entity_dead() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        crate::ffi::entity::acacia_entity_destroy(entity);

        let name = b"Nope";
        let status = unsafe { acacia_entity_set_name(entity, name.as_ptr(), name.len() as i32) };
        assert_eq!(status, StatusCode::EntityDead);
    })
    .expect("no world is bound");
}

#[test]
fn set_name_null_ptr_returns_invalid_argument() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = unsafe { acacia_entity_set_name(entity, std::ptr::null(), 5) };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn set_name_negative_len_returns_invalid_argument() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let name = b"x";
        let status = unsafe { acacia_entity_set_name(entity, name.as_ptr(), -1) };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn set_name_no_world_returns_internal_error() {
    let name = b"test";
    let status = unsafe { acacia_entity_set_name(FfiEntity(1), name.as_ptr(), name.len() as i32) };
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn get_name_no_world_returns_zero() {
    let mut buf = [0u8; 64];
    let len = unsafe { acacia_entity_get_name(FfiEntity(1), buf.as_mut_ptr(), buf.len() as i32) };
    assert_eq!(len, 0);
}

#[test]
fn deferred_name_reads_pending_write() {
    use crate::script_commands::{
        begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, take_commands,
    };

    let mut world = setup();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let original = b"Original";
        let status =
            unsafe { acacia_entity_set_name(entity, original.as_ptr(), original.len() as i32) };
        assert_eq!(status, StatusCode::Ok);

        enter_deferred();
        begin_script_overlay();

        let renamed = b"Renamed";
        let status =
            unsafe { acacia_entity_set_name(entity, renamed.as_ptr(), renamed.len() as i32) };
        assert_eq!(status, StatusCode::Ok);

        let mut buf = [0u8; 32];
        let len = unsafe { acacia_entity_get_name(entity, buf.as_mut_ptr(), buf.len() as i32) };
        assert_eq!(&buf[..len as usize], b"Renamed");

        scope.with_mut(|world| {
            let live = world
                .get_component::<acacia_ecs::tags::Name>(acacia_core::Entity::from(entity))
                .unwrap();
            assert_eq!(live.0, "Original");
        });

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
    })
    .expect("no world is bound");
}
