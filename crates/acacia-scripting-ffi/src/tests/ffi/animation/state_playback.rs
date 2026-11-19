use acacia_animation3d::ParameterLayout;
use acacia_animation3d::components::Animator3D;
use acacia_core::AssetId;
use acacia_core::playback::{PlaybackContribution, PlaybackResult};
use acacia_ecs::World;
use acacia_scripting_core::FfiPlaybackStatus;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::ffi::world_ptr::InstalledWorld;
use acacia_scripting_core::script_commands::{enter_deferred, exit_deferred};
use std::time::{Duration, Instant};

use super::*;
use crate::domain_commands::{clear_domain_commands, flush_domain_commands};
use crate::ffi::animation::playback::{
    acacia_animator3d_query_playback, acacia_animator3d_stop_playback,
};

const CHANNEL: u32 = 10;

struct Scene {
    world: InstalledWorld<World>,
    entity: Entity,
}

impl Drop for Scene {
    fn drop(&mut self) {
        exit_deferred();
        clear_domain_commands();
    }
}

fn scene() -> Scene {
    let mut world = Box::new(World::new());
    let entity = world.spawn();
    world.insert(
        entity,
        Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default()),
    );
    let Ok(world) = InstalledWorld::install(world, |world| world) else {
        panic!("a world is already bound on this thread");
    };
    Scene { world, entity }
}

impl Scene {
    fn ffi(&self) -> FfiEntity {
        self.entity.into()
    }

    fn play_raw(
        &self,
        fade: f32,
        curve: u8,
        restart: u8,
        sync: u8,
        out: *mut FfiPlaybackHandle,
    ) -> StatusCode {
        // SAFETY: every caller passes a writable handle or a null it expects refused.
        unsafe {
            acacia_animator3d_play_state(self.ffi(), CHANNEL, 1, fade, curve, restart, sync, 0, out)
        }
    }

    fn play(&self) -> FfiPlaybackHandle {
        let mut out = FfiPlaybackHandle { id: 0 };
        assert_eq!(self.play_raw(0.1, 0, 0, 0, &mut out), StatusCode::Ok);
        assert_ne!(out.id, 0);
        out
    }

    fn then_raw(
        &self,
        predecessor: FfiPlaybackHandle,
        fade: f32,
        curve: u8,
        early_fade: f32,
        sync: u8,
        out: *mut FfiPlaybackHandle,
    ) -> StatusCode {
        // SAFETY: every caller passes a writable handle or a null it expects refused.
        unsafe {
            acacia_animator3d_then_state(
                self.ffi(),
                predecessor,
                CHANNEL,
                2,
                fade,
                curve,
                early_fade,
                sync,
                out,
            )
        }
    }

    fn then(&self, predecessor: FfiPlaybackHandle) -> FfiPlaybackHandle {
        let mut out = FfiPlaybackHandle { id: 0 };
        assert_eq!(
            self.then_raw(predecessor, 0.1, 0, 0.0, 0, &mut out),
            StatusCode::Ok
        );
        assert_ne!(out.id, 0);
        out
    }

    fn query(&self, handle: FfiPlaybackHandle) -> (u8, u8) {
        let mut out = FfiPlaybackStatus {
            result: 255,
            contribution: 255,
        };
        let status = acacia_animator3d_query_playback(self.ffi(), handle, Out::from(&mut out));
        assert_eq!(status, StatusCode::Ok);
        (out.result, out.contribution)
    }

    /// Lend the world to host code, as the engine does between script calls.
    fn host<R>(&mut self, f: impl FnOnce(&mut World) -> R) -> R {
        self.world
            .with_owner(f)
            .expect("the scene's world is installed")
    }

    fn flush(&mut self) {
        exit_deferred();
        self.host(flush_domain_commands);
    }
}

const ACTIVE: u8 = PlaybackResult::Active as u8;
const CANCELLED: u8 = PlaybackResult::Cancelled as u8;
const REJECTED: u8 = PlaybackResult::Rejected as u8;
const TARGET_LOST: u8 = PlaybackResult::TargetLost as u8;
const NONE: u8 = PlaybackContribution::None as u8;

#[test]
fn a_play_and_its_follow_on_read_active_until_stopped() {
    let scene = scene();
    let play = scene.play();
    let follow = scene.then(play);
    assert_ne!(play.id, follow.id);
    assert_eq!(scene.query(play), (ACTIVE, NONE));
    assert_eq!(scene.query(follow), (ACTIVE, NONE));

    assert_eq!(
        acacia_animator3d_stop_playback(scene.ffi(), play, 0),
        StatusCode::Ok
    );
    assert_eq!(scene.query(play), (CANCELLED, NONE));
    assert_eq!(scene.query(follow), (CANCELLED, NONE));
}

#[test]
fn a_new_play_cancels_a_queued_follow_on_across_the_boundary() {
    let scene = scene();
    let play = scene.play();
    let follow = scene.then(play);
    scene.play();
    assert_eq!(scene.query(play).0, PlaybackResult::Interrupted as u8);
    assert_eq!(scene.query(follow).0, CANCELLED);
}

#[test]
fn a_follow_on_with_nothing_to_follow_reads_rejected() {
    let scene = scene();
    let follow = scene.then(FfiPlaybackHandle { id: 999 });
    assert_eq!(scene.query(follow), (REJECTED, NONE));
}

#[test]
fn invalid_arguments_are_refused_and_write_nothing() {
    let scene = scene();
    let mut out = FfiPlaybackHandle { id: 42 };
    for (fade, curve, restart, sync) in [
        (-1.0, 0, 0, 0),
        (f32::NAN, 0, 0, 0),
        (f32::INFINITY, 0, 0, 0),
        (0.0, 4, 0, 0),
        (0.0, 0, 2, 0),
        (0.0, 0, 0, 2),
    ] {
        assert_eq!(
            scene.play_raw(fade, curve, restart, sync, &mut out),
            StatusCode::InvalidArgument
        );
    }
    assert_eq!(
        scene.play_raw(0.0, 0, 0, 0, std::ptr::null_mut()),
        StatusCode::InvalidArgument
    );

    let play = scene.play();
    for (fade, curve, early_fade, sync) in [
        (-1.0, 0, 0.0, 0),
        (0.0, 4, 0.0, 0),
        (0.0, 0, -1.0, 0),
        (0.0, 0, f32::NAN, 0),
        (0.0, 0, 0.0, 2),
    ] {
        assert_eq!(
            scene.then_raw(play, fade, curve, early_fade, sync, &mut out),
            StatusCode::InvalidArgument
        );
    }
    assert_eq!(
        scene.then_raw(play, 0.0, 0, 0.0, 0, std::ptr::null_mut()),
        StatusCode::InvalidArgument
    );
    assert_eq!(out.id, 42);

    assert_eq!(
        acacia_animator3d_seek_state(scene.ffi(), CHANNEL, 1, f32::NAN, 0),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_animator3d_seek_state(scene.ffi(), CHANNEL, 1, 0.5, 2),
        StatusCode::InvalidArgument
    );
}

#[test]
fn a_deferred_request_has_its_handle_at_once_and_applies_on_flush() {
    let mut scene = scene();
    enter_deferred();
    let play = scene.play();
    let follow = scene.then(play);
    assert_ne!(play.id, follow.id);
    assert_eq!(
        acacia_animator3d_seek_state(scene.ffi(), CHANNEL, 1, 0.5, 0),
        StatusCode::Ok
    );
    // Nothing has begun: the table only knows the ids were issued.
    assert_eq!(scene.query(play), (ACTIVE, NONE));

    scene.flush();
    assert_eq!(scene.query(play), (ACTIVE, NONE));
    assert_eq!(scene.query(follow), (ACTIVE, NONE));

    // Only a request the flush queued can be cancelled before it applies.
    assert_eq!(
        acacia_animator3d_stop_playback(scene.ffi(), play, 1),
        StatusCode::Ok
    );
    assert_eq!(scene.query(play), (CANCELLED, NONE));
    assert_eq!(scene.query(follow), (CANCELLED, NONE));
}

#[test]
fn a_deferred_request_on_a_target_that_goes_away_does_nothing() {
    let mut scene = scene();
    enter_deferred();
    let play = scene.play();
    let entity = scene.entity;
    scene.host(|world| world.despawn(entity));
    scene.flush();
    assert_eq!(scene.query(play), (TARGET_LOST, NONE));
}

#[test]
fn a_request_on_a_gone_target_reports_it() {
    let mut scene = scene();
    let entity = scene.entity;
    scene.host(|world| world.despawn(entity));
    let mut out = FfiPlaybackHandle { id: 42 };
    assert_eq!(
        scene.play_raw(0.0, 0, 0, 0, &mut out),
        StatusCode::EntityDead
    );
    assert_eq!(out.id, 42);
    assert_eq!(
        acacia_animator3d_seek_state(scene.ffi(), CHANNEL, 1, 0.5, 0),
        StatusCode::EntityDead
    );
}

/// What the native side of a play and a then costs per character, the calls a
/// behavior leaf makes on one update, without the managed transition into them.
/// Prints its numbers and asserts none.
#[test]
#[ignore = "measures cost; run with --ignored --nocapture"]
fn measure_a_play_and_a_then_across_a_crowd() {
    const RUNS: usize = 7;
    for characters in [64usize, 1024, 4096] {
        let mut scene = scene();
        let crowd: Vec<FfiEntity> = (0..characters)
            .map(|_| {
                scene
                    .host(|world| {
                        let entity = world.spawn();
                        world.insert(
                            entity,
                            Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default()),
                        );
                        entity
                    })
                    .into()
            })
            .collect();
        for deferred in [false, true] {
            let mut runs: Vec<Duration> = (0..RUNS)
                .map(|_| {
                    if deferred {
                        enter_deferred();
                    }
                    let start = Instant::now();
                    for entity in &crowd {
                        let mut play = FfiPlaybackHandle { id: 0 };
                        let mut follow = FfiPlaybackHandle { id: 0 };
                        // SAFETY: both outputs are writable and in scope.
                        unsafe {
                            acacia_animator3d_play_state(
                                *entity, CHANNEL, 1, 0.1, 0, 0, 0, 0, &mut play,
                            );
                            acacia_animator3d_then_state(
                                *entity,
                                play,
                                CHANNEL,
                                2,
                                0.1,
                                0,
                                0.0,
                                0,
                                &mut follow,
                            );
                        }
                    }
                    let elapsed = start.elapsed();
                    if deferred {
                        scene.flush();
                    }
                    elapsed / characters as u32
                })
                .collect();
            runs.sort();
            let median = runs[RUNS / 2];
            println!("{characters:>5} characters, deferred {deferred}: {median:?} each");
        }
    }
}
