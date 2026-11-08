use std::mem::MaybeUninit;

use super::*;
use acacia_animation2d::{AnimationClip2D, Animator2D};
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_loader::Handle;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<Animator2D>("Animator2D");
    world
}

#[test]
fn play_inserts_player_and_starts_playback() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let id = AssetId::new();
        let bytes = *id.uuid().as_bytes();

        let status = acacia_animator2d_play(entity, Some(&bytes));
        assert_eq!(status, StatusCode::Ok);

        with_world_mut(|w| {
            let p = w
                .get_component::<Animator2D>(acacia_core::Entity::from(entity))
                .expect("player inserted");
            assert!(p.is_playing());
            assert_eq!(p.time(), 0.0);
            assert_eq!(p.animation().id(), id);
        });
    })
    .expect("no world is bound");
}

#[test]
fn pause_and_resume_toggle_playback() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let id = AssetId::new();
        let bytes = *id.uuid().as_bytes();
        let status = acacia_animator2d_play(entity, Some(&bytes));
        assert_eq!(status, StatusCode::Ok);

        assert_eq!(acacia_animator2d_pause(entity), StatusCode::Ok);
        with_world_mut(|w| {
            let p = w
                .get_component::<Animator2D>(acacia_core::Entity::from(entity))
                .expect("player present");
            assert!(!p.is_playing());
        });

        assert_eq!(acacia_animator2d_resume(entity), StatusCode::Ok);
        with_world_mut(|w| {
            let p = w
                .get_component::<Animator2D>(acacia_core::Entity::from(entity))
                .expect("player present");
            assert!(p.is_playing());
        });
    })
    .expect("no world is bound");
}

#[test]
fn set_speed_updates_player() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let id = AssetId::new();
        let bytes = *id.uuid().as_bytes();
        acacia_animator2d_play(entity, Some(&bytes));

        assert_eq!(acacia_animator2d_set_speed(entity, 2.5), StatusCode::Ok);
        with_world_mut(|w| {
            let p = w
                .get_component::<Animator2D>(acacia_core::Entity::from(entity))
                .expect("player present");
            assert_eq!(p.speed(), 2.5);
        });
    })
    .expect("no world is bound");
}

#[test]
fn current_frame_writes_minus_one_for_unloaded_clip() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let id = AssetId::new();
        let bytes = *id.uuid().as_bytes();
        acacia_animator2d_play(entity, Some(&bytes));

        let mut frame = MaybeUninit::<i32>::uninit();
        let status = acacia_animator2d_current_frame(entity, Some(&mut frame));
        assert_eq!(status, StatusCode::Ok);
        // SAFETY: the export returned Ok, so it wrote the slot.
        let frame = unsafe { frame.assume_init() };
        assert_eq!(frame, -1, "unloaded clip resolves to -1");
    })
    .expect("no world is bound");
}

#[test]
fn just_finished_reads_pulse() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let id = AssetId::new();
        let bytes = *id.uuid().as_bytes();
        acacia_animator2d_play(entity, Some(&bytes));

        let mut finished = MaybeUninit::<u8>::uninit();
        let status = acacia_animator2d_just_finished(entity, Some(&mut finished));
        assert_eq!(status, StatusCode::Ok);
        // SAFETY: the export returned Ok, so it wrote the slot.
        let finished = unsafe { finished.assume_init() };
        assert_eq!(finished, 0, "freshly played clip has not finished");
    })
    .expect("no world is bound");
}

#[test]
fn methods_report_component_not_found_without_player() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        assert_eq!(
            acacia_animator2d_pause(entity),
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            acacia_animator2d_resume(entity),
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            acacia_animator2d_set_speed(entity, 1.0),
            StatusCode::ComponentNotFound
        );

        let mut frame = MaybeUninit::<i32>::uninit();
        assert_eq!(
            acacia_animator2d_current_frame(entity, Some(&mut frame)),
            StatusCode::ComponentNotFound
        );
        let mut finished = MaybeUninit::<u8>::uninit();
        assert_eq!(
            acacia_animator2d_just_finished(entity, Some(&mut finished)),
            StatusCode::ComponentNotFound
        );

        // Keep an unused import honest in case `Handle` is only needed by
        // direct-construction helpers in future tests.
        let _ = Handle::<AnimationClip2D>::new(AssetId::new());
    })
    .expect("no world is bound");
}

#[test]
fn null_id_and_outs_report_the_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        assert_eq!(
            acacia_animator2d_play(entity, None),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "asset_id_ptr: null pointer");

        let bytes = *AssetId::new().uuid().as_bytes();
        assert_eq!(acacia_animator2d_play(entity, Some(&bytes)), StatusCode::Ok);
        assert_eq!(
            acacia_animator2d_current_frame(entity, None),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out: null pointer");
        assert_eq!(
            acacia_animator2d_just_finished(entity, None),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out: null pointer");
    })
    .expect("no world is bound");
}
