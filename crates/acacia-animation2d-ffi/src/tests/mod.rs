use super::*;
use acacia_animation2d::{Animator2D, SpriteAnimationClip};
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_loader::Handle;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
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
    crate::register();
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
    crate::register();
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
    crate::register();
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
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let id = AssetId::new();
        let bytes = *id.uuid().as_bytes();
        acacia_animator2d_play(entity, Some(&bytes));

        let mut frame = 0_i32;
        let status = acacia_animator2d_current_frame(entity, Out::from(&mut frame));
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(frame, -1, "unloaded clip resolves to -1");
    })
    .expect("no world is bound");
}

#[test]
fn just_finished_reads_pulse() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let id = AssetId::new();
        let bytes = *id.uuid().as_bytes();
        acacia_animator2d_play(entity, Some(&bytes));

        let mut finished = 0_u8;
        let status = acacia_animator2d_just_finished(entity, Out::from(&mut finished));
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(finished, 0, "freshly played clip has not finished");
    })
    .expect("no world is bound");
}

#[test]
fn methods_report_component_not_found_without_player() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        assert_eq!(acacia_animator2d_pause(entity), StatusCode::ComponentNotFound);
        assert_eq!(acacia_animator2d_resume(entity), StatusCode::ComponentNotFound);
        assert_eq!(acacia_animator2d_set_speed(entity, 1.0), StatusCode::ComponentNotFound);

        let mut frame = 0_i32;
        assert_eq!(
            acacia_animator2d_current_frame(entity, Out::from(&mut frame)),
            StatusCode::ComponentNotFound
        );
        let mut finished = 0_u8;
        assert_eq!(
            acacia_animator2d_just_finished(entity, Out::from(&mut finished)),
            StatusCode::ComponentNotFound
        );

        // Keep an unused import honest in case `Handle` is only needed by
        // direct-construction helpers in future tests.
        let _ = Handle::<SpriteAnimationClip>::new(AssetId::new());
    })
    .expect("no world is bound");
}

#[test]
fn null_id_and_outs_report_the_argument() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        assert_eq!(acacia_animator2d_play(entity, None), StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "asset_id_ptr: null pointer");

        let bytes = *AssetId::new().uuid().as_bytes();
        assert_eq!(acacia_animator2d_play(entity, Some(&bytes)), StatusCode::Ok);
        assert_eq!(
            acacia_animator2d_current_frame(entity, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out: null pointer");
        assert_eq!(
            acacia_animator2d_just_finished(entity, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn set_and_get_clock_round_trip() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let bytes = *AssetId::new().uuid().as_bytes();
        acacia_animator2d_play(entity, Some(&bytes));

        let mut buf = [0_u8; 64];
        let mut len = 0_u32;
        // SAFETY: `buf` holds 64 writable bytes and `len` is valid.
        let status = unsafe { acacia_animator2d_get_clock(entity, buf.as_mut_ptr(), 64, Out::from(&mut len)) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(&buf[..len as usize], b"game");

        let name = b"cutscene";
        // SAFETY: `name` points to 8 valid UTF-8 bytes.
        let status = unsafe { acacia_animator2d_set_clock(entity, name.as_ptr(), name.len() as i32) };
        assert_eq!(status, StatusCode::Ok);

        // SAFETY: `buf` holds 64 writable bytes and `len` is valid.
        let status = unsafe { acacia_animator2d_get_clock(entity, buf.as_mut_ptr(), 64, Out::from(&mut len)) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(&buf[..len as usize], b"cutscene");
    })
    .expect("no world is bound");
}

mod owned;
