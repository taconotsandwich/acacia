use acacia_core::playback::{PlaybackContribution, PlaybackResult};
use acacia_scripting_core::script_commands::enter_deferred;

use super::*;
use crate::benchmarks::{CHANNEL, scene};
use crate::playback::acacia_animator3d_stop_playback;

const ACTIVE: u8 = PlaybackResult::Active as u8;
const CANCELLED: u8 = PlaybackResult::Cancelled as u8;
const REJECTED: u8 = PlaybackResult::Rejected as u8;
const TARGET_LOST: u8 = PlaybackResult::TargetLost as u8;
const NONE: u8 = PlaybackContribution::None as u8;

#[test]
fn a_play_and_its_follow_on_read_active_until_stopped() {
    crate::register();
    let scene = scene();
    let play = scene.play();
    let follow = scene.then(play);
    assert_ne!(play.id, follow.id);
    assert_eq!(scene.query(play), (ACTIVE, NONE));
    assert_eq!(scene.query(follow), (ACTIVE, NONE));

    assert_eq!(acacia_animator3d_stop_playback(scene.ffi(), play, 0), StatusCode::Ok);
    assert_eq!(scene.query(play), (CANCELLED, NONE));
    assert_eq!(scene.query(follow), (CANCELLED, NONE));
}

#[test]
fn a_new_play_cancels_a_queued_follow_on_across_the_boundary() {
    crate::register();
    let scene = scene();
    let play = scene.play();
    let follow = scene.then(play);
    scene.play();
    assert_eq!(scene.query(play).0, PlaybackResult::Interrupted as u8);
    assert_eq!(scene.query(follow).0, CANCELLED);
}

#[test]
fn a_follow_on_with_nothing_to_follow_reads_rejected() {
    crate::register();
    let scene = scene();
    let follow = scene.then(FfiPlaybackHandle { id: 999 });
    assert_eq!(scene.query(follow), (REJECTED, NONE));
}

#[test]
fn invalid_arguments_are_refused_and_write_nothing() {
    crate::register();
    let scene = scene();
    let mut out = FfiPlaybackHandle { id: 42 };
    let linear = acacia_scripting_ffi::ffi::curve::FfiEase::default();
    let bad_ease = acacia_scripting_ffi::ffi::curve::FfiEase {
        tag: 200,
        ..Default::default()
    };
    for (fade, curve, restart, sync) in [
        (-1.0, linear, 0, 0),
        (f32::NAN, linear, 0, 0),
        (f32::INFINITY, linear, 0, 0),
        (0.0, bad_ease, 0, 0),
        (0.0, linear, 2, 0),
        (0.0, linear, 0, 2),
    ] {
        assert_eq!(
            scene.play_raw(fade, curve, restart, sync, Out::from(&mut out)),
            StatusCode::InvalidArgument
        );
    }
    assert_eq!(
        scene.play_raw(0.0, linear, 0, 0, Out::null()),
        StatusCode::InvalidArgument
    );

    let play = scene.play();
    for (fade, curve, early_fade, sync) in [
        (-1.0, linear, 0.0, 0),
        (0.0, bad_ease, 0.0, 0),
        (0.0, linear, -1.0, 0),
        (0.0, linear, f32::NAN, 0),
        (0.0, linear, 0.0, 2),
    ] {
        assert_eq!(
            scene.then_raw(play, fade, curve, early_fade, sync, Out::from(&mut out)),
            StatusCode::InvalidArgument
        );
    }
    assert_eq!(
        scene.then_raw(play, 0.0, linear, 0.0, 0, Out::null()),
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
    crate::register();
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
    assert_eq!(acacia_animator3d_stop_playback(scene.ffi(), play, 1), StatusCode::Ok);
    assert_eq!(scene.query(play), (CANCELLED, NONE));
    assert_eq!(scene.query(follow), (CANCELLED, NONE));
}

#[test]
fn a_deferred_request_on_a_target_that_goes_away_does_nothing() {
    crate::register();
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
    crate::register();
    let mut scene = scene();
    let entity = scene.entity;
    scene.host(|world| world.despawn(entity));
    let mut out = FfiPlaybackHandle { id: 42 };
    assert_eq!(
        scene.play_raw(0.0, Default::default(), 0, 0, Out::from(&mut out)),
        StatusCode::EntityDead
    );
    assert_eq!(out.id, 42);
    assert_eq!(
        acacia_animator3d_seek_state(scene.ffi(), CHANNEL, 1, 0.5, 0),
        StatusCode::EntityDead
    );
}
