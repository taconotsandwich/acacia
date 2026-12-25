use acacia_animation_core::PlaybackDirection;
use acacia_animation2d::{SpriteAnimationClip, SpriteAnimator, engine};
use acacia_core::playback::{PlaybackContribution, PlaybackResult};
use acacia_core::{AssetId, Entity};
use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_loader::Handle;
use acacia_render2d::sprite_asset::Sprite;
use acacia_scripting_core::ffi::world_ptr::InstalledWorld;
use acacia_scripting_core::script_commands::{enter_deferred, exit_deferred};
use acacia_scripting_core::{FfiPlaybackHandle, FfiPlaybackStatus, StatusCode};

use super::super::*;
use acacia_scripting_ffi::domain_commands::{clear_domain_commands, flush_domain_commands};

const INTERRUPT: u8 = 0;
const REJECT: u8 = 1;
const OWNER: u64 = 7;

struct Scene {
    world: InstalledWorld<World>,
    entity: Entity,
    clip: [u8; 16],
}

impl Drop for Scene {
    fn drop(&mut self) {
        exit_deferred();
        clear_domain_commands();
    }
}

fn loaded_clip() -> Handle<SpriteAnimationClip> {
    let handle = Handle::<SpriteAnimationClip>::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(
        &handle,
        engine::clip_new(
            vec![Handle::<Sprite>::new(AssetId::new())],
            vec![0.0, 1.0],
            1,
            PlaybackDirection::Forward,
        )
    ));
    handle
}

/// A live entity with a `SpriteAnimator`. With no asset server in this world,
/// playing by id binds a clip that stays unloaded, so a playback started here
/// holds `Active` until a test settles it.
fn scene() -> Scene {
    let mut world = Box::new(World::new());
    world.register_component::<SpriteAnimator>("SpriteAnimator");
    let entity = world.spawn();
    world.add_component(
        entity,
        engine::animator_new(Handle::<SpriteAnimationClip>::new(AssetId::new())),
    );
    let Ok(world) = InstalledWorld::install(world, |world| world) else {
        panic!("a world is already bound on this thread");
    };
    let clip = *AssetId::new().value().as_bytes();
    Scene { world, entity, clip }
}

impl Scene {
    fn play(&self, replacement: u8, owner: u64) -> FfiPlaybackHandle {
        let mut out = FfiPlaybackHandle { id: 0 };
        let status = acacia_sprite_animator_play_owned(
            self.entity.into(),
            Some(&self.clip),
            1.0,
            owner,
            replacement,
            Out::from(&mut out),
        );
        assert_eq!(status, StatusCode::Ok);
        assert_ne!(out.id, 0);
        out
    }

    fn query(&self, handle: FfiPlaybackHandle) -> (PlaybackResult, PlaybackContribution) {
        let mut out = FfiPlaybackStatus {
            result: u8::MAX,
            contribution: u8::MAX,
        };
        let status = acacia_sprite_animator_query_playback(self.entity.into(), handle, Out::from(&mut out));
        assert_eq!(status, StatusCode::Ok);
        (decode_result(out.result), decode_contribution(out.contribution))
    }

    /// Lend the world to host code, as the engine does between script calls.
    fn host<R>(&mut self, f: impl FnOnce(&mut World) -> R) -> R {
        self.world.with_owner(f).expect("the scene's world is installed")
    }

    fn animator<R>(&mut self, f: impl FnOnce(&mut SpriteAnimator) -> R) -> R {
        let entity = self.entity;
        self.host(|world| f(&mut world.get_component_mut::<SpriteAnimator>(entity).expect("animator")))
    }

    fn is_playing(&mut self) -> bool {
        self.animator(|animator| animator.is_playing())
    }
}

fn decode_result(raw: u8) -> PlaybackResult {
    [
        PlaybackResult::Unknown,
        PlaybackResult::Active,
        PlaybackResult::Completed,
        PlaybackResult::Interrupted,
        PlaybackResult::Cancelled,
        PlaybackResult::TargetLost,
        PlaybackResult::Rejected,
    ][raw as usize]
}

fn decode_contribution(raw: u8) -> PlaybackContribution {
    [
        PlaybackContribution::None,
        PlaybackContribution::Active,
        PlaybackContribution::Outgoing,
    ][raw as usize]
}

#[test]
fn an_owned_play_returns_a_handle_that_reads_its_result() {
    crate::register();
    let scene = scene();
    let first = scene.play(INTERRUPT, OWNER);
    assert_eq!(
        scene.query(first),
        (PlaybackResult::Active, PlaybackContribution::Active)
    );

    let second = scene.play(INTERRUPT, OWNER);

    assert_eq!(
        scene.query(first),
        (PlaybackResult::Interrupted, PlaybackContribution::None)
    );
    assert_eq!(scene.query(second).0, PlaybackResult::Active);

    let rejected = scene.play(REJECT, OWNER);
    assert_eq!(
        scene.query(rejected),
        (PlaybackResult::Rejected, PlaybackContribution::None)
    );
    assert_eq!(scene.query(second).0, PlaybackResult::Active);
}

#[test]
fn a_clip_that_cannot_load_reads_target_lost_through_the_query() {
    crate::register();
    let mut scene = scene();
    let playback = scene.play(INTERRUPT, OWNER);

    assert!(scene.animator(|animator| acacia_loader::engine::handle_set_missing(engine::animator_animation(animator))));
    scene.animator(|animator| engine::animator_tick(animator, 0.1));

    assert_eq!(
        scene.query(playback),
        (PlaybackResult::TargetLost, PlaybackContribution::None)
    );
}

#[test]
fn a_finite_clip_reads_completed_through_the_query_long_after_it_ended() {
    crate::register();
    let mut scene = scene();
    let handle = scene.animator(|animator| {
        let handle = engine::animator_issue_playback(animator);
        engine::animator_play_owned_as(animator, handle, loaded_clip(), Default::default());
        handle
    });
    let playback = FfiPlaybackHandle {
        id: acacia_core::__private::playback::handle_value(handle),
    };

    for delta in [2.0, 1.0, 1.0] {
        scene.animator(|animator| engine::animator_tick(animator, delta));
    }

    assert_eq!(
        scene.query(playback),
        (PlaybackResult::Completed, PlaybackContribution::Active)
    );
}

#[test]
fn stop_cancels_and_a_later_stop_changes_nothing() {
    crate::register();
    let mut scene = scene();
    let playback = scene.play(INTERRUPT, OWNER);

    assert_eq!(
        acacia_sprite_animator_stop_playback(scene.entity.into(), playback),
        StatusCode::Ok
    );

    assert_eq!(scene.query(playback).0, PlaybackResult::Cancelled);
    assert!(!scene.is_playing());
    assert_eq!(
        acacia_sprite_animator_stop_playback(scene.entity.into(), playback),
        StatusCode::Ok
    );
    assert_eq!(scene.query(playback).0, PlaybackResult::Cancelled);
}

#[test]
fn release_reclaims_the_result_and_keeps_it_playing() {
    crate::register();
    let mut scene = scene();
    let playback = scene.play(INTERRUPT, OWNER);

    assert_eq!(
        acacia_sprite_animator_release_playback(scene.entity.into(), playback),
        StatusCode::Ok
    );

    assert_eq!(scene.query(playback).0, PlaybackResult::Unknown);
    assert!(scene.is_playing());
}

#[test]
fn releasing_the_owner_stops_and_reclaims() {
    crate::register();
    let mut scene = scene();
    let playback = scene.play(INTERRUPT, OWNER);

    assert_eq!(
        acacia_sprite_animator_release_playback_owner(scene.entity.into(), OWNER + 1),
        StatusCode::Ok
    );
    assert!(scene.is_playing());

    assert_eq!(
        acacia_sprite_animator_release_playback_owner(scene.entity.into(), OWNER),
        StatusCode::Ok
    );

    assert!(!scene.is_playing());
    assert_eq!(scene.query(playback).0, PlaybackResult::Unknown);
}

#[test]
fn a_target_that_is_gone_reads_target_lost_and_cleanup_succeeds() {
    crate::register();
    let mut scene = scene();
    let playback = scene.play(INTERRUPT, OWNER);
    let entity = scene.entity;

    scene.host(|world| world.remove_component::<SpriteAnimator>(entity));
    assert_eq!(
        scene.query(playback),
        (PlaybackResult::TargetLost, PlaybackContribution::None)
    );

    scene.host(|world| world.despawn(entity));
    assert_eq!(
        scene.query(playback),
        (PlaybackResult::TargetLost, PlaybackContribution::None)
    );
    assert_eq!(
        acacia_sprite_animator_stop_playback(entity.into(), playback),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_sprite_animator_release_playback(entity.into(), playback),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_sprite_animator_release_playback_owner(entity.into(), OWNER),
        StatusCode::Ok
    );
}

#[test]
fn an_invalid_handle_reads_unknown() {
    crate::register();
    let scene = scene();
    assert_eq!(scene.query(FfiPlaybackHandle { id: 0 }).0, PlaybackResult::Unknown);
    assert_eq!(scene.query(FfiPlaybackHandle { id: 99 }).0, PlaybackResult::Unknown);
}

#[test]
fn an_owned_play_refuses_bad_arguments() {
    crate::register();
    let mut scene = scene();
    let entity = scene.entity.into();
    let mut out = FfiPlaybackHandle { id: 0 };
    let clip = scene.clip;
    let id = Some(&clip);
    let invalid = StatusCode::InvalidArgument;
    let play = |id: Option<&[u8; 16]>, speed, replacement, out: Out<'_, FfiPlaybackHandle>| {
        acacia_sprite_animator_play_owned(entity, id, speed, 0, replacement, out)
    };
    assert_eq!(play(id, f32::NAN, INTERRUPT, Out::from(&mut out)), invalid);
    assert_eq!(play(id, 1.0, 9, Out::from(&mut out)), invalid);
    assert_eq!(play(None, 1.0, INTERRUPT, Out::from(&mut out)), invalid);
    assert_eq!(play(id, 1.0, INTERRUPT, Out::null()), invalid);
    assert_eq!(acacia_sprite_animator_query_playback(entity, out, Out::null()), invalid);
    assert_eq!(out.id, 0);
    assert!(!scene.is_playing());
}

#[test]
fn an_owned_play_needs_an_animator_and_a_live_entity() {
    crate::register();
    let mut scene = scene();
    let entity = scene.entity;
    scene.host(|world| world.remove_component::<SpriteAnimator>(entity));
    let mut out = FfiPlaybackHandle { id: 0 };
    let clip = scene.clip;
    let mut play =
        || acacia_sprite_animator_play_owned(entity.into(), Some(&clip), 1.0, 0, INTERRUPT, Out::from(&mut out));

    assert_eq!(play(), StatusCode::ComponentNotFound);
    enter_deferred();
    assert_eq!(play(), StatusCode::ComponentNotFound);
    exit_deferred();
    scene.host(|world| world.despawn(entity));
    assert_eq!(play(), StatusCode::EntityDead);
    assert_eq!(out.id, 0);
}

#[test]
fn a_deferred_handle_is_valid_at_once_and_applies_in_order() {
    crate::register();
    let mut scene = scene();
    enter_deferred();
    let first = scene.play(INTERRUPT, OWNER);
    let second = scene.play(INTERRUPT, OWNER);
    assert_ne!(first.id, second.id);
    assert_eq!(
        scene.query(first),
        (PlaybackResult::Active, PlaybackContribution::None),
        "queued, not yet applied",
    );
    assert_eq!(
        acacia_sprite_animator_stop_playback(scene.entity.into(), second),
        StatusCode::Ok
    );
    assert_eq!(scene.query(second).0, PlaybackResult::Active);
    exit_deferred();

    scene.host(flush_domain_commands);

    assert_eq!(scene.query(first).0, PlaybackResult::Interrupted);
    assert_eq!(scene.query(second).0, PlaybackResult::Cancelled);
    assert!(!scene.is_playing());
}

#[test]
fn a_deferred_release_applies_in_order() {
    crate::register();
    let mut scene = scene();
    let unowned = scene.play(INTERRUPT, 0);
    let owned = scene.play(INTERRUPT, OWNER);
    enter_deferred();
    assert_eq!(
        acacia_sprite_animator_release_playback(scene.entity.into(), unowned),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_sprite_animator_release_playback_owner(scene.entity.into(), OWNER),
        StatusCode::Ok
    );
    assert_eq!(scene.query(unowned).0, PlaybackResult::Interrupted);
    assert_eq!(scene.query(owned).0, PlaybackResult::Active);
    exit_deferred();

    scene.host(flush_domain_commands);

    assert_eq!(scene.query(unowned).0, PlaybackResult::Unknown);
    assert_eq!(scene.query(owned).0, PlaybackResult::Unknown);
    assert!(!scene.is_playing());
}

#[test]
fn a_deferred_play_whose_target_went_away_reads_target_lost() {
    crate::register();
    let mut scene = scene();
    enter_deferred();
    let playback = scene.play(INTERRUPT, OWNER);
    exit_deferred();
    let entity = scene.entity;
    scene.host(|world| world.despawn(entity));

    scene.host(flush_domain_commands);

    assert_eq!(scene.query(playback).0, PlaybackResult::TargetLost);
}
