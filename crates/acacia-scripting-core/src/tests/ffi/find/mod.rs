use acacia_ecs::world::World;

use super::*;
use crate::ffi::entity::acacia_entity_create;
use crate::ffi::name::acacia_entity_set_name;
use crate::ffi::world_ptr::enter_world;

fn setup() -> World {
    let mut world = World::new();
    world.register_component::<acacia_ecs::tags::Name>("Name");
    world
}

#[test]
fn find_by_name_success() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let name = b"Player";
        // SAFETY: each pointer is a live local buffer of the length passed with it.
        unsafe { acacia_entity_set_name(entity, name.as_ptr(), name.len() as i32) };

        // SAFETY: each pointer is a live local buffer of the length passed with it.
        let found = unsafe { acacia_find_entity_by_name(name.as_ptr(), name.len() as i32) };
        assert_eq!(found, entity);
    })
    .expect("no world is bound");
}

#[test]
fn find_by_name_no_match_returns_zero() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        let _entity = acacia_entity_create();
        let name = b"Ghost";
        // SAFETY: each pointer is a live local buffer of the length passed with it.
        let found = unsafe { acacia_find_entity_by_name(name.as_ptr(), name.len() as i32) };
        assert_eq!(found, FfiEntity(0));
    })
    .expect("no world is bound");
}

#[test]
fn find_by_name_null_returns_zero() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        // SAFETY: null buffers with a zero length are empty and never read.
        let found = unsafe { acacia_find_entity_by_name(std::ptr::null(), 0) };
        assert_eq!(found, FfiEntity(0));
        assert_eq!(
            crate::error_buffer::peek_last_error(),
            "name: null pointer with length 0"
        );
    })
    .expect("no world is bound");
}

#[test]
fn find_by_name_bad_arguments_return_zero_and_report() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        // SAFETY: the null pointer is rejected unread; the others are live local buffers.
        let found = unsafe { acacia_find_entity_by_name(std::ptr::null(), 3) };
        assert_eq!(found, FfiEntity(0));
        assert_eq!(
            crate::error_buffer::peek_last_error(),
            "name: null pointer with length 3"
        );

        let name = b"x";
        // SAFETY: the negative length is rejected before the buffer is touched.
        let found = unsafe { acacia_find_entity_by_name(name.as_ptr(), -2) };
        assert_eq!(found, FfiEntity(0));
        assert_eq!(
            crate::error_buffer::peek_last_error(),
            "name: negative length -2"
        );
    })
    .expect("no world is bound");
}

#[test]
fn find_by_name_no_world_returns_zero() {
    let name = b"anything";
    // SAFETY: each pointer is a live local buffer of the length passed with it.
    let found = unsafe { acacia_find_entity_by_name(name.as_ptr(), name.len() as i32) };
    assert_eq!(found, FfiEntity(0));
}
