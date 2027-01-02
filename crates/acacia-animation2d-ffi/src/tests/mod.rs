use super::*;
use acacia_animation2d::{SpriteAnimationClip, SpriteAnimator, engine};
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_loader::Handle;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiEntity, StatusCode};

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<SpriteAnimator>("SpriteAnimator");
    world
}

#[test]
fn play_inserts_player_and_starts_playback() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let id = AssetId::new();
        let bytes = *id.value().as_bytes();

        let status = acacia_sprite_animator_play(entity, Some(&bytes));
        assert_eq!(status, StatusCode::Ok);

        with_world_mut(|w| {
            let p = w
                .get_component::<SpriteAnimator>(acacia_core::Entity::from(entity))
                .expect("player inserted");
            assert!(p.is_playing());
            assert_eq!(p.time(), 0.0);
            assert_eq!(engine::animator_animation(&p).id(), id);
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
        let bytes = *id.value().as_bytes();
        let status = acacia_sprite_animator_play(entity, Some(&bytes));
        assert_eq!(status, StatusCode::Ok);

        assert_eq!(acacia_sprite_animator_pause(entity), StatusCode::Ok);
        with_world_mut(|w| {
            let p = w
                .get_component::<SpriteAnimator>(acacia_core::Entity::from(entity))
                .expect("player present");
            assert!(!p.is_playing());
        });

        assert_eq!(acacia_sprite_animator_resume(entity), StatusCode::Ok);
        with_world_mut(|w| {
            let p = w
                .get_component::<SpriteAnimator>(acacia_core::Entity::from(entity))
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
        let bytes = *id.value().as_bytes();
        acacia_sprite_animator_play(entity, Some(&bytes));

        assert_eq!(acacia_sprite_animator_set_speed(entity, 2.5), StatusCode::Ok);
        with_world_mut(|w| {
            let p = w
                .get_component::<SpriteAnimator>(acacia_core::Entity::from(entity))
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
        let bytes = *id.value().as_bytes();
        acacia_sprite_animator_play(entity, Some(&bytes));

        let mut frame = 0_i32;
        let status = acacia_sprite_animator_current_frame(entity, Out::from(&mut frame));
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(frame, -1, "unloaded clip resolves to -1");
    })
    .expect("no world is bound");
}

#[test]
fn seek_and_playhead_reads_round_trip() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let bytes = *AssetId::new().value().as_bytes();
        acacia_sprite_animator_play(entity, Some(&bytes));

        let mut playing = 0_u8;
        assert_eq!(
            acacia_sprite_animator_is_playing(entity, Out::from(&mut playing)),
            StatusCode::Ok
        );
        assert_eq!(playing, 1);
        assert_eq!(acacia_sprite_animator_pause(entity), StatusCode::Ok);
        assert_eq!(
            acacia_sprite_animator_is_playing(entity, Out::from(&mut playing)),
            StatusCode::Ok
        );
        assert_eq!(playing, 0);

        assert_eq!(acacia_sprite_animator_seek(entity, 0.75), StatusCode::Ok);
        assert_eq!(
            acacia_sprite_animator_seek(entity, f32::NAN),
            StatusCode::InvalidArgument
        );
        let mut time = 0.0_f32;
        assert_eq!(
            acacia_sprite_animator_time(entity, Out::from(&mut time)),
            StatusCode::Ok
        );
        assert_eq!(time, 0.75);

        let mut progress = 0.0_f32;
        assert_eq!(
            acacia_sprite_animator_progress(entity, Out::from(&mut progress)),
            StatusCode::Ok
        );
        assert_eq!(progress, -1.0, "an unloaded clip has no progress");
    })
    .expect("no world is bound");
}

#[test]
fn progress_reads_the_loaded_clip() {
    crate::register();
    let mut world = setup_world();
    let entity = world.spawn();
    let clip = Handle::<SpriteAnimationClip>::new(AssetId::new());
    let frames = vec![Handle::new(AssetId::new()), Handle::new(AssetId::new())];
    let animation = engine::clip_new(
        frames,
        vec![0.0, 0.5, 1.0],
        0,
        acacia_animation_core::PlaybackDirection::Forward,
    );
    assert!(acacia_loader::engine::handle_set_loading(&clip));
    assert!(acacia_loader::engine::handle_set_loaded(&clip, animation));
    world.add_component(entity, engine::animator_new(clip));
    enter_world(&mut world, |_| {
        let entity = FfiEntity::from(entity);
        assert_eq!(acacia_sprite_animator_seek(entity, 0.25), StatusCode::Ok);
        let mut progress = 0.0_f32;
        assert_eq!(
            acacia_sprite_animator_progress(entity, Out::from(&mut progress)),
            StatusCode::Ok
        );
        assert_eq!(progress, 0.25);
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
        let bytes = *id.value().as_bytes();
        acacia_sprite_animator_play(entity, Some(&bytes));

        let mut finished = 0_u8;
        let status = acacia_sprite_animator_just_finished(entity, Out::from(&mut finished));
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
        assert_eq!(acacia_sprite_animator_pause(entity), StatusCode::ComponentNotFound);
        assert_eq!(acacia_sprite_animator_resume(entity), StatusCode::ComponentNotFound);
        assert_eq!(
            acacia_sprite_animator_set_speed(entity, 1.0),
            StatusCode::ComponentNotFound
        );

        let mut frame = 0_i32;
        assert_eq!(
            acacia_sprite_animator_current_frame(entity, Out::from(&mut frame)),
            StatusCode::ComponentNotFound
        );
        let mut finished = 0_u8;
        assert_eq!(
            acacia_sprite_animator_just_finished(entity, Out::from(&mut finished)),
            StatusCode::ComponentNotFound
        );
        assert_eq!(acacia_sprite_animator_seek(entity, 1.0), StatusCode::ComponentNotFound);
        assert_eq!(
            acacia_sprite_animator_is_playing(entity, Out::from(&mut finished)),
            StatusCode::ComponentNotFound
        );
        let mut seconds = 0.0_f32;
        assert_eq!(
            acacia_sprite_animator_time(entity, Out::from(&mut seconds)),
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            acacia_sprite_animator_progress(entity, Out::from(&mut seconds)),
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
        assert_eq!(acacia_sprite_animator_play(entity, None), StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "asset_id_ptr: null pointer");

        let bytes = *AssetId::new().value().as_bytes();
        assert_eq!(acacia_sprite_animator_play(entity, Some(&bytes)), StatusCode::Ok);
        assert_eq!(
            acacia_sprite_animator_current_frame(entity, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out: null pointer");
        assert_eq!(
            acacia_sprite_animator_just_finished(entity, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out: null pointer");
        assert_eq!(
            acacia_sprite_animator_is_playing(entity, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out: null pointer");
        assert_eq!(
            acacia_sprite_animator_time(entity, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out: null pointer");
        assert_eq!(
            acacia_sprite_animator_progress(entity, Out::null()),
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
        let bytes = *AssetId::new().value().as_bytes();
        acacia_sprite_animator_play(entity, Some(&bytes));

        let mut buf = [0_u8; 64];
        let mut len = 0_u32;
        // SAFETY: `buf` holds 64 writable bytes and `len` is valid.
        let status = unsafe { acacia_sprite_animator_get_clock(entity, buf.as_mut_ptr(), 64, Out::from(&mut len)) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(&buf[..len as usize], b"game");

        let name = b"cutscene";
        // SAFETY: `name` points to 8 valid UTF-8 bytes.
        let status = unsafe { acacia_sprite_animator_set_clock(entity, name.as_ptr(), name.len() as i32) };
        assert_eq!(status, StatusCode::Ok);

        // SAFETY: `buf` holds 64 writable bytes and `len` is valid.
        let status = unsafe { acacia_sprite_animator_get_clock(entity, buf.as_mut_ptr(), 64, Out::from(&mut len)) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(&buf[..len as usize], b"cutscene");
    })
    .expect("no world is bound");
}

#[test]
fn deferred_writes_check_immediately_and_read_through_overlay() {
    use acacia_scripting_core::script_commands::{
        begin_script_overlay, clear_commands, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
    };

    crate::register();
    let mut world = setup_world();
    let entity = world.spawn();
    let ffi_entity = FfiEntity::from(entity);
    let clip_id = AssetId::new();
    let clip_bytes = *clip_id.value().as_bytes();

    enter_world(&mut world, |_| {
        begin_script_overlay();
        enter_deferred();

        assert_eq!(
            acacia_sprite_animator_set_speed(ffi_entity, 2.0),
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            acacia_sprite_animator_play(ffi_entity, Some(&clip_bytes)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_sprite_animator_set_speed(ffi_entity, f32::NAN),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_sprite_animator_set_speed(ffi_entity, 2.5), StatusCode::Ok);
        assert_eq!(acacia_sprite_animator_pause(ffi_entity), StatusCode::Ok);

        let name = b"cutscene";
        // SAFETY: `name` points to 8 valid UTF-8 bytes.
        let status = unsafe { acacia_sprite_animator_set_clock(ffi_entity, name.as_ptr(), name.len() as i32) };
        assert_eq!(status, StatusCode::Ok);

        let mut buf = [0_u8; 64];
        let mut len = 0_u32;
        // SAFETY: `buf` holds 64 writable bytes and `len` is valid.
        let status = unsafe { acacia_sprite_animator_get_clock(ffi_entity, buf.as_mut_ptr(), 64, Out::from(&mut len)) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(&buf[..len as usize], b"cutscene");

        exit_deferred();
        end_script_overlay();
    })
    .expect("no world is bound");

    assert!(world.get_component::<SpriteAnimator>(entity).is_none());
    flush_core_commands(&mut world);

    let player = world.get_component::<SpriteAnimator>(entity).expect("flushed animator");
    assert_eq!(engine::animator_animation(&player).id(), clip_id);
    assert_eq!(player.speed(), 2.5);
    assert!(!player.is_playing());
    assert_eq!(player.clock(), acacia_core::ClockId::new("cutscene").unwrap());
    clear_commands();
}

mod component_reads;
mod graph;
mod owned;
mod parameters;
mod skeletal;
