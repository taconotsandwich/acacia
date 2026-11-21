//! Direct play of a playback channel's states: requests queue, the channel
//! applies them in its evaluation, and what it decides reads back through the
//! handle.

use super::*;
use crate::graph::descriptor::*;
use crate::graph::eval::{FollowOnOptions, PlayRestart, PlayStateOptions, PlaySync, StateTarget};
use acacia_core::playback::{PlaybackContribution, PlaybackHandle, PlaybackResult};

mod cost;
mod endings;
mod follow_ons;

use crate::systems::benchmarks::state_playback::*;

fn near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 1e-5, "{actual} != {expected}");
}

#[test]
fn a_play_waits_for_the_next_evaluation() {
    let mut scene = Scene::new();
    near(scene.evaluate().y, 0.0);

    let jump = scene.play(JUMP, 0.0);
    assert_eq!(scene.result(jump), PlaybackResult::Active);
    assert_eq!(scene.shown(jump), PlaybackContribution::None);

    let pose = scene.evaluate();
    near(pose.y, 1.0);
    near(pose.x, DT);
    assert_eq!(scene.result(jump), PlaybackResult::Active);
    assert_eq!(scene.shown(jump), PlaybackContribution::Active);
}

#[test]
fn a_fade_blends_by_its_curve() {
    let mut scene = Scene::new();
    scene.play(JUMP, 0.5);
    near(scene.evaluate().y, 0.25);

    let mut scene = Scene::new();
    scene.animator.play_state(
        JUMP,
        PlayStateOptions {
            fade: 0.5,
            curve: BlendCurve::EaseIn,
            ..PlayStateOptions::default()
        },
    );
    near(scene.evaluate().y, 0.0625);
}

#[test]
fn restart_enters_the_state_again_and_continue_keeps_its_clock() {
    let continued = PlayStateOptions {
        restart: PlayRestart::Continue,
        ..PlayStateOptions::default()
    };
    let mut scene = Scene::new();
    near(scene.evaluates(2).x, 2.0 * DT);
    scene.play(IDLE, 0.0);
    near(scene.evaluate().x, DT);

    let mut scene = Scene::new();
    near(scene.evaluates(2).x, 2.0 * DT);
    let first = scene.animator.play_state(IDLE, continued);
    near(scene.evaluate().x, 3.0 * DT);
    assert_eq!(scene.shown(first), PlaybackContribution::Active);

    let second = scene.animator.play_state(IDLE, continued);
    near(scene.evaluate().x, 4.0 * DT);
    assert_eq!(scene.result(first), PlaybackResult::Interrupted);
    assert_eq!(scene.shown(first), PlaybackContribution::None);
    assert_eq!(scene.shown(second), PlaybackContribution::Active);
}

#[test]
fn continue_on_another_state_enters_it() {
    let mut scene = Scene::new();
    scene.evaluates(2);
    scene.animator.play_state(
        FALL,
        PlayStateOptions {
            restart: PlayRestart::Continue,
            ..PlayStateOptions::default()
        },
    );
    let pose = scene.evaluate();
    near(pose.y, 2.0);
    near(pose.x, DT);
}

#[test]
fn sync_starts_the_state_at_the_time_of_the_one_it_leaves() {
    let mut scene = Scene::new();
    scene.evaluates(2);
    scene.animator.play_state(
        FALL,
        PlayStateOptions {
            sync: PlaySync::NormalizedTime,
            ..PlayStateOptions::default()
        },
    );
    let pose = scene.evaluate();
    near(pose.y, 2.0);
    near(pose.x, 3.0 * DT);
}

#[test]
fn a_play_during_a_fade_starts_from_the_pose_it_showed() {
    let mut scene = Scene::new();
    scene.play(LAND, 0.5);
    near(scene.evaluate().y, 0.75);

    let fall = scene.play(FALL, 0.25);
    // From the pose the fade showed, halfway to Fall.
    near(scene.evaluate().y, 0.75 * 0.5 + 2.0 * 0.5);
    assert_eq!(scene.shown(fall), PlaybackContribution::Active);
    near(scene.evaluate().y, 2.0);
}

#[test]
fn a_play_during_a_played_fade_leaves_the_old_playback_outgoing() {
    let mut scene = Scene::new();
    let jump = scene.play(JUMP, 0.25);
    scene.evaluate();

    let fall = scene.play(FALL, 0.25);
    scene.evaluate();
    assert_eq!(scene.result(jump), PlaybackResult::Interrupted);
    assert_eq!(scene.shown(jump), PlaybackContribution::Outgoing);
    assert_eq!(scene.shown(fall), PlaybackContribution::Active);

    near(scene.evaluate().y, 2.0);
    assert_eq!(scene.shown(jump), PlaybackContribution::None);
    assert_eq!(scene.result(fall), PlaybackResult::Active);
}

#[test]
fn only_the_last_queued_play_applies() {
    let mut scene = Scene::new();
    let jump = scene.play(JUMP, 0.0);
    let fall = scene.play(FALL, 0.0);
    assert_eq!(scene.result(jump), PlaybackResult::Interrupted);
    assert_eq!(scene.shown(jump), PlaybackContribution::None);

    near(scene.evaluate().y, 2.0);
    assert_eq!(scene.shown(fall), PlaybackContribution::Active);
    assert_eq!(scene.shown(jump), PlaybackContribution::None);
}

#[test]
fn an_unknown_state_is_rejected_and_keeps_what_plays() {
    let mut scene = Scene::new();
    let jump = scene.play(JUMP, 0.0);
    let fall = scene.then(jump, FALL, 0.0);
    scene.evaluate();

    let missing = scene.play(MISSING, 0.0);
    assert_eq!(scene.result(missing), PlaybackResult::Active);
    near(scene.evaluate().y, 1.0);
    assert_eq!(scene.result(missing), PlaybackResult::Rejected);
    assert_eq!(scene.shown(missing), PlaybackContribution::None);
    assert_eq!(scene.shown(jump), PlaybackContribution::Active);
    assert_eq!(scene.result(fall), PlaybackResult::Active);
}

#[test]
fn an_unknown_channel_is_rejected_by_the_next_evaluation() {
    let mut scene = Scene::new();
    let clip_node_id = StateTarget {
        channel: 1,
        state: 0,
    };
    let missing = scene.play(
        StateTarget {
            channel: 77,
            state: 0,
        },
        0.0,
    );
    let not_a_channel = scene.play(clip_node_id, 0.0);
    assert_eq!(scene.result(missing), PlaybackResult::Active);

    near(scene.evaluate().y, 0.0);
    assert_eq!(scene.result(missing), PlaybackResult::Rejected);
    assert_eq!(scene.result(not_a_channel), PlaybackResult::Rejected);
    assert_eq!(scene.channels(), 0);
}

#[test]
fn invalid_times_are_rejected_at_once() {
    let mut scene = Scene::new();
    let negative = scene.play(JUMP, -1.0);
    assert_eq!(scene.result(negative), PlaybackResult::Rejected);
    let not_a_number = scene.play(JUMP, f32::NAN);
    assert_eq!(scene.result(not_a_number), PlaybackResult::Rejected);

    let jump = scene.play(JUMP, 0.0);
    let follow = scene.animator.then_state(
        jump,
        FALL,
        FollowOnOptions {
            early_fade: f32::INFINITY,
            ..FollowOnOptions::default()
        },
    );
    assert_eq!(scene.result(follow), PlaybackResult::Rejected);
    assert_eq!(scene.result(jump), PlaybackResult::Active);
}

#[test]
fn a_channel_nobody_plays_stays_on_its_first_state() {
    let mut scene = Scene::new();
    near(scene.evaluates(3).x, 3.0 * DT);
    near(scene.evaluate().y, 0.0);
    assert_eq!(scene.channels(), 0);
}
