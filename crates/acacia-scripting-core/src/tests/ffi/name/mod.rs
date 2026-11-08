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
        // SAFETY: each pointer is a live local buffer of the length passed with it.
        let status = unsafe { acacia_entity_set_name(entity, name.as_ptr(), name.len() as i32) };
        assert_eq!(status, StatusCode::Ok);

        let mut buf = [0u8; 64];
        // SAFETY: each pointer is a live local buffer of the length passed with it.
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
        // SAFETY: each pointer is a live local buffer of the length passed with it.
        unsafe { acacia_entity_set_name(entity, name.as_ptr(), name.len() as i32) };

        // SAFETY: null buffers with a zero length are empty and never read.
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
        // SAFETY: each pointer is a live local buffer of the length passed with it.
        unsafe { acacia_entity_set_name(entity, name.as_ptr(), name.len() as i32) };

        let mut buf = [0u8; 2];
        // SAFETY: each pointer is a live local buffer of the length passed with it.
        let len = unsafe { acacia_entity_get_name(entity, buf.as_mut_ptr(), buf.len() as i32) };
        assert_eq!(len, -5);
    })
    .expect("no world is bound");
}

#[test]
fn get_name_negative_length_writes_nothing_and_reports() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let name = b"Hello";
        // SAFETY: each pointer is a live local buffer of the length passed with it.
        unsafe { acacia_entity_set_name(entity, name.as_ptr(), name.len() as i32) };

        let mut buf = [0xAAu8; 8];
        // SAFETY: the negative length is rejected before the buffer is touched.
        let len = unsafe { acacia_entity_get_name(entity, buf.as_mut_ptr(), -1) };
        assert_eq!(len, -5);
        assert_eq!(buf, [0xAA; 8]);
        assert_eq!(
            crate::error_buffer::peek_last_error(),
            "out_buf: negative length -1"
        );
    })
    .expect("no world is bound");
}

#[test]
fn get_name_no_name_returns_zero() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let mut buf = [0u8; 64];
        // SAFETY: each pointer is a live local buffer of the length passed with it.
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
        // SAFETY: each pointer is a live local buffer of the length passed with it.
        unsafe { acacia_entity_set_name(entity, name.as_ptr(), name.len() as i32) };
        crate::ffi::entity::acacia_entity_destroy(entity);

        let mut buf = [0u8; 64];
        // SAFETY: each pointer is a live local buffer of the length passed with it.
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
        // SAFETY: each pointer is a live local buffer of the length passed with it.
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
        // SAFETY: the null pointer is rejected unread; the others are live local buffers.
        let status = unsafe { acacia_entity_set_name(entity, std::ptr::null(), 5) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(
            crate::error_buffer::peek_last_error(),
            "name: null pointer with length 5"
        );
    })
    .expect("no world is bound");
}

#[test]
fn set_name_null_empty_name_is_still_rejected() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        // SAFETY: null buffers with a zero length are empty and never read.
        let status = unsafe { acacia_entity_set_name(entity, std::ptr::null(), 0) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(
            crate::error_buffer::peek_last_error(),
            "name: null pointer with length 0"
        );
    })
    .expect("no world is bound");
}

#[test]
fn set_name_invalid_utf8_reports_the_byte() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let name = [b'o', b'k', 0xFF];
        // SAFETY: each pointer is a live local buffer of the length passed with it.
        let status = unsafe { acacia_entity_set_name(entity, name.as_ptr(), name.len() as i32) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(
            crate::error_buffer::peek_last_error(),
            "name: invalid UTF-8 at byte 2"
        );
    })
    .expect("no world is bound");
}

#[test]
fn set_name_negative_len_returns_invalid_argument() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let name = b"x";
        // SAFETY: the negative length is rejected before the buffer is touched.
        let status = unsafe { acacia_entity_set_name(entity, name.as_ptr(), -1) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(
            crate::error_buffer::peek_last_error(),
            "name: negative length -1"
        );
    })
    .expect("no world is bound");
}

#[test]
fn set_name_no_world_returns_internal_error() {
    let name = b"test";
    // SAFETY: each pointer is a live local buffer of the length passed with it.
    let status = unsafe { acacia_entity_set_name(FfiEntity(1), name.as_ptr(), name.len() as i32) };
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn get_name_no_world_returns_zero() {
    let mut buf = [0u8; 64];
    // SAFETY: each pointer is a live local buffer of the length passed with it.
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
            // SAFETY: each pointer is a live local buffer of the length passed with it.
            unsafe { acacia_entity_set_name(entity, original.as_ptr(), original.len() as i32) };
        assert_eq!(status, StatusCode::Ok);

        enter_deferred();
        begin_script_overlay();

        let renamed = b"Renamed";
        let status =
            // SAFETY: each pointer is a live local buffer of the length passed with it.
            unsafe { acacia_entity_set_name(entity, renamed.as_ptr(), renamed.len() as i32) };
        assert_eq!(status, StatusCode::Ok);

        let mut buf = [0u8; 32];
        // SAFETY: each pointer is a live local buffer of the length passed with it.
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
