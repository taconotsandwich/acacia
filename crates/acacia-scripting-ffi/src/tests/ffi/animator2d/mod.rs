use super::*;
use acacia_animation2d::{AnimationClip2D, Animator2D};
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_loader::Handle;
use acacia_scripting_core::StatusCode;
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

        let status = unsafe { acacia_animator2d_play(entity, bytes.as_ptr()) };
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
        let status = unsafe { acacia_animator2d_play(entity, bytes.as_ptr()) };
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
        unsafe { acacia_animator2d_play(entity, bytes.as_ptr()) };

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
        unsafe { acacia_animator2d_play(entity, bytes.as_ptr()) };

        let mut frame: i32 = 12345;
        let status = unsafe { acacia_animator2d_current_frame(entity, &mut frame as *mut i32) };
        assert_eq!(status, StatusCode::Ok);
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
        unsafe { acacia_animator2d_play(entity, bytes.as_ptr()) };

        let mut finished: u8 = 0xAB;
        let status = unsafe { acacia_animator2d_just_finished(entity, &mut finished as *mut u8) };
        assert_eq!(status, StatusCode::Ok);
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

        let mut frame: i32 = 0;
        assert_eq!(
            unsafe { acacia_animator2d_current_frame(entity, &mut frame as *mut i32) },
            StatusCode::ComponentNotFound
        );
        let mut finished: u8 = 0;
        assert_eq!(
            unsafe { acacia_animator2d_just_finished(entity, &mut finished as *mut u8) },
            StatusCode::ComponentNotFound
        );

        // Keep an unused import honest in case `Handle` is only needed by
        // direct-construction helpers in future tests.
        let _ = Handle::<AnimationClip2D>::new(AssetId::new());
    })
    .expect("no world is bound");
}
