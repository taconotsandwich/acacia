use acacia_ecs::world::World;

use super::*;
use crate::ffi::world_ptr::enter_world;

fn setup() -> World {
    World::new()
}

#[test]
fn create_entity_no_world_returns_zero() {
    let e = acacia_entity_create();
    assert_eq!(e, FfiEntity(0));
}

#[test]
fn create_entity_with_world() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        let e = acacia_entity_create();
        assert_ne!(e, FfiEntity(0));
        assert_eq!(acacia_entity_is_alive(e), FfiBool::TRUE);
    })
    .expect("no world is bound");
}

#[test]
fn create_entity_batch_with_world() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        let mut entities = [FfiEntity(0); 3];
        // SAFETY: each pointer is a live local buffer of the length passed with it.
        let status = unsafe { acacia_entity_create_batch(entities.as_mut_ptr(), entities.len()) };
        assert_eq!(status, StatusCode::Ok);
        assert!(entities.iter().all(|&entity| entity != FfiEntity(0)));
        assert!(
            entities
                .iter()
                .all(|&entity| acacia_entity_is_alive(entity) == FfiBool::TRUE)
        );
    })
    .expect("no world is bound");
}

#[test]
fn create_entity_batch_validates_pointer_and_world() {
    assert_eq!(
        // SAFETY: null buffers with a zero length are empty and never read.
        unsafe { acacia_entity_create_batch(std::ptr::null_mut(), 0) },
        StatusCode::Ok
    );
    assert_eq!(
        // SAFETY: the null pointer is rejected unread; the others are live local buffers.
        unsafe { acacia_entity_create_batch(std::ptr::null_mut(), 1) },
        StatusCode::InvalidArgument
    );

    let mut entities = [FfiEntity(0)];
    assert_eq!(
        // SAFETY: each pointer is a live local buffer of the length passed with it.
        unsafe { acacia_entity_create_batch(entities.as_mut_ptr(), 1) },
        StatusCode::InternalError
    );
}

#[test]
fn destroy_entity_success() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        let e = acacia_entity_create();
        let status = acacia_entity_destroy(e);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_entity_is_alive(e), FfiBool::FALSE);
    })
    .expect("no world is bound");
}

#[test]
fn deferred_destroy_queues_the_despawn_and_keeps_the_entity_alive() {
    use crate::script_commands::{enter_deferred, exit_deferred, take_commands};

    let mut world = setup();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        enter_deferred();
        let status = acacia_entity_destroy(entity);
        exit_deferred();
        let commands = take_commands();

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_entity_is_alive(entity), FfiBool::TRUE);
        assert!(matches!(
            commands.as_slice(),
            [CoreCommand::Despawn(queued)] if *queued == acacia_core::Entity::from(entity)
        ));
    })
    .expect("no world is bound");
}

#[test]
fn destroy_entity_batch_reports_partial_statuses() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        let first = acacia_entity_create();
        let second = acacia_entity_create();
        let dead = acacia_entity_create();
        assert_eq!(acacia_entity_destroy(dead), StatusCode::Ok);
        let entities = [first, dead, second];
        let mut statuses = [StatusCode::Ok; 3];

        let status =
            // SAFETY: each pointer is a live local buffer of the length passed with it.
            unsafe { acacia_entity_destroy_batch(entities.as_ptr(), statuses.as_mut_ptr(), 3) };
        assert_eq!(status, StatusCode::EntityDead);
        assert_eq!(statuses, [StatusCode::Ok, StatusCode::EntityDead, StatusCode::Ok]);
        assert_eq!(acacia_entity_is_alive(first), FfiBool::FALSE);
        assert_eq!(acacia_entity_is_alive(second), FfiBool::FALSE);
    })
    .expect("no world is bound");
}

#[test]
fn destroy_entity_batch_validates_pointer_and_world() {
    assert_eq!(
        // SAFETY: null buffers with a zero length are empty and never read.
        unsafe { acacia_entity_destroy_batch(std::ptr::null(), std::ptr::null_mut(), 0) },
        StatusCode::Ok
    );
    let mut statuses = [StatusCode::Ok];
    assert_eq!(
        // SAFETY: the null pointer is rejected unread; the others are live local buffers.
        unsafe { acacia_entity_destroy_batch(std::ptr::null(), statuses.as_mut_ptr(), 1) },
        StatusCode::InvalidArgument
    );
    let entities = [FfiEntity(1)];
    assert_eq!(
        // SAFETY: each pointer is a live local buffer of the length passed with it.
        unsafe { acacia_entity_destroy_batch(entities.as_ptr(), statuses.as_mut_ptr(), 1) },
        StatusCode::InternalError
    );
    assert_eq!(statuses[0], StatusCode::InvalidArgument);
}

#[test]
fn destroy_dead_entity_returns_entity_dead() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        let e = acacia_entity_create();
        acacia_entity_destroy(e);
        let status = acacia_entity_destroy(e);
        assert_eq!(status, StatusCode::EntityDead);
    })
    .expect("no world is bound");
}

#[test]
fn destroy_no_world_returns_internal_error() {
    let status = acacia_entity_destroy(FfiEntity(1));
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn is_alive_no_world_returns_false() {
    assert_eq!(acacia_entity_is_alive(FfiEntity(1)), FfiBool::FALSE);
}

#[test]
fn is_alive_batch_reads_mixed_entities() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        let alive = acacia_entity_create();
        let dead = acacia_entity_create();
        assert_eq!(acacia_entity_destroy(dead), StatusCode::Ok);
        let entities = [alive, dead, FfiEntity(0)];
        let mut values = [FfiBool::TRUE; 3];

        // SAFETY: each pointer is a live local buffer of the length passed with it.
        let status = unsafe { acacia_entity_is_alive_batch(entities.as_ptr(), values.as_mut_ptr(), entities.len()) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(values, [FfiBool::TRUE, FfiBool::FALSE, FfiBool::FALSE]);
    })
    .expect("no world is bound");
}

#[test]
fn is_alive_batch_validates_pointer_and_world() {
    assert_eq!(
        // SAFETY: null buffers with a zero length are empty and never read.
        unsafe { acacia_entity_is_alive_batch(std::ptr::null(), std::ptr::null_mut(), 0) },
        StatusCode::Ok
    );
    let entities = [FfiEntity(1)];
    let mut values = [FfiBool::TRUE];
    assert_eq!(
        // SAFETY: the null pointer is rejected unread; the others are live local buffers.
        unsafe { acacia_entity_is_alive_batch(std::ptr::null(), values.as_mut_ptr(), 1) },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        // SAFETY: the null pointer is rejected unread; the others are live local buffers.
        unsafe { acacia_entity_is_alive_batch(entities.as_ptr(), std::ptr::null_mut(), 1) },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        // SAFETY: each pointer is a live local buffer of the length passed with it.
        unsafe { acacia_entity_is_alive_batch(entities.as_ptr(), values.as_mut_ptr(), 1) },
        StatusCode::InternalError
    );
    assert_eq!(values[0], FfiBool::TRUE);
}

#[test]
fn batch_arguments_report_uniform_errors() {
    let storage = [0u64; 3];
    let misaligned = storage.as_ptr().cast::<u8>().wrapping_add(1).cast::<FfiEntity>();
    let mut values = [FfiBool::TRUE; 2];
    assert_eq!(
        // SAFETY: the misaligned pointer is rejected unread; the others are live local buffers.
        unsafe { acacia_entity_is_alive_batch(misaligned, values.as_mut_ptr(), 2) },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        crate::error_buffer::peek_last_error(),
        format!("entities: misaligned pointer for alignment {}", align_of::<FfiEntity>())
    );

    assert_eq!(
        // SAFETY: the null pointer is rejected unread; the others are live local buffers.
        unsafe { acacia_entity_is_alive_batch(std::ptr::null(), values.as_mut_ptr(), 2) },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        crate::error_buffer::peek_last_error(),
        "entities: null pointer with length 2"
    );

    let entities = [FfiEntity(1)];
    assert_eq!(
        // SAFETY: the oversized length is rejected before any read.
        unsafe { acacia_entity_destroy_batch(entities.as_ptr(), std::ptr::null_mut(), usize::MAX) },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        crate::error_buffer::peek_last_error(),
        format!("entities: length too large: {}", usize::MAX)
    );
    assert_eq!(values, [FfiBool::TRUE; 2]);
}
