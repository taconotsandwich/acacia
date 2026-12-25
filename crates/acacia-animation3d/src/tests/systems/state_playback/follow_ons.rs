//! What runs after a played state: `.Then` keeps a queue on the playback channel.

use super::*;

#[test]
fn a_follow_on_starts_on_the_update_the_clip_ends() {
    let mut scene = Scene::new();
    let jump = scene.play(JUMP, 0.0);
    let fall = scene.then(jump, FALL, 0.0);

    near(scene.evaluates(3).y, 1.0);
    assert_eq!(scene.result(jump), PlaybackResult::Active);
    assert_eq!(scene.result(fall), PlaybackResult::Active);
    assert_eq!(scene.shown(fall), PlaybackContribution::None);

    let pose = scene.evaluate();
    near(pose.y, 2.0);
    near(pose.x, DT);
    assert_eq!(scene.result(jump), PlaybackResult::Completed);
    assert_eq!(scene.shown(jump), PlaybackContribution::None);
    assert_eq!(scene.result(fall), PlaybackResult::Active);
    assert_eq!(scene.shown(fall), PlaybackContribution::Active);
}

#[test]
fn a_clip_with_nothing_to_follow_completes_and_stays_shown() {
    let mut scene = Scene::new();
    let jump = scene.play(JUMP, 0.0);
    near(scene.evaluates(6).y, 1.0);
    assert_eq!(scene.result(jump), PlaybackResult::Completed);
    assert_eq!(scene.shown(jump), PlaybackContribution::Active);
}

#[test]
fn an_early_fade_starts_before_the_clip_ends() {
    let mut scene = Scene::new();
    let jump = scene.play(JUMP, 0.0);
    let fall = scene.animator.then_state(
        jump,
        FALL,
        FollowOnOptions {
            fade: 0.25,
            early_fade: 0.25,
            ..FollowOnOptions::default()
        },
    );

    near(scene.evaluate().y, 1.0);
    assert_eq!(scene.result(jump), PlaybackResult::Active);

    near(scene.evaluate().y, 1.5);
    assert_eq!(scene.result(jump), PlaybackResult::Completed);
    assert_eq!(scene.shown(jump), PlaybackContribution::Outgoing);
    assert_eq!(scene.shown(fall), PlaybackContribution::Active);

    near(scene.evaluate().y, 2.0);
    assert_eq!(scene.shown(jump), PlaybackContribution::None);
}

#[test]
fn a_new_play_cancels_a_pending_follow_on() {
    let mut scene = Scene::new();
    let jump = scene.play(JUMP, 0.0);
    let fall = scene.then(jump, FALL, 0.0);
    scene.evaluate();

    scene.play(LAND, 0.0);
    near(scene.evaluate().y, 3.0);
    assert_eq!(scene.result(jump), PlaybackResult::Interrupted);
    assert_eq!(scene.result(fall), PlaybackResult::Cancelled);
    near(scene.evaluates(6).y, 3.0);
}

#[test]
fn a_new_play_cancels_a_follow_on_still_queued() {
    let mut scene = Scene::new();
    let jump = scene.play(JUMP, 0.0);
    let fall = scene.then(jump, FALL, 0.0);

    scene.play(LAND, 0.0);
    assert_eq!(scene.result(jump), PlaybackResult::Interrupted);
    assert_eq!(scene.result(fall), PlaybackResult::Cancelled);
    near(scene.evaluate().y, 3.0);
}

#[test]
fn follow_ons_chain_at_most_one_per_update() {
    let mut scene = Scene::new();
    let jump = scene.play(JUMP, 0.0);
    let land = scene.then(jump, LAND, 0.0);
    let fall = scene.then(land, FALL, 0.0);
    near(scene.evaluates(3).y, 1.0);
    near(scene.evaluate().y, 3.0);
    assert_eq!(scene.result(jump), PlaybackResult::Completed);
    near(scene.evaluates(2).y, 3.0);
    near(scene.evaluate().y, 2.0);
    assert_eq!(scene.result(land), PlaybackResult::Completed);
    assert_eq!(scene.shown(fall), PlaybackContribution::Active);

    let mut scene = Scene::new();
    let first = scene.play(BLINK, 0.0);
    let second = scene.then(first, BLINK, 0.0);
    let third = scene.then(second, FALL, 0.0);
    near(scene.evaluate().y, 4.0);
    assert_eq!(scene.result(first), PlaybackResult::Completed);
    assert_eq!(scene.shown(second), PlaybackContribution::Active);
    assert_eq!(scene.shown(third), PlaybackContribution::None);
    near(scene.evaluate().y, 2.0);
    assert_eq!(scene.result(second), PlaybackResult::Completed);
    assert_eq!(scene.shown(third), PlaybackContribution::Active);
}

#[test]
fn a_follow_on_is_rejected_when_it_cannot_follow() {
    let mut scene = Scene::new();
    let unknown = scene.then(acacia_core::__private::playback::handle_from_raw(999), FALL, 0.0);
    assert_eq!(scene.result(unknown), PlaybackResult::Rejected);

    let jump = scene.play(JUMP, 0.0);
    let missing = scene.then(jump, MISSING, 0.0);
    assert_eq!(scene.result(missing), PlaybackResult::Active);
    let second = scene.then(jump, FALL, 0.0);
    scene.evaluate();
    assert_eq!(scene.result(missing), PlaybackResult::Rejected);
    assert_eq!(scene.result(second), PlaybackResult::Active);

    let not_last = scene.then(jump, LAND, 0.0);
    scene.evaluate();
    assert_eq!(scene.result(not_last), PlaybackResult::Rejected);
}

#[test]
fn a_follow_on_after_the_clip_ended_is_rejected() {
    let mut scene = Scene::new();
    let jump = scene.play(JUMP, 0.0);
    scene.evaluates(4);
    assert_eq!(scene.result(jump), PlaybackResult::Completed);

    let late = scene.then(jump, FALL, 0.0);
    assert_eq!(scene.result(late), PlaybackResult::Active);
    near(scene.evaluate().y, 1.0);
    assert_eq!(scene.result(late), PlaybackResult::Rejected);
}

#[test]
fn a_channel_keeps_a_bounded_number_of_follow_ons() {
    let mut scene = Scene::new();
    let mut last = scene.play(JUMP, 0.0);
    for _ in 0..acacia_animation_core::MAX_FOLLOW_ONS {
        last = scene.then(last, FALL, 0.0);
        assert_eq!(scene.result(last), PlaybackResult::Active);
    }
    let over = scene.then(last, FALL, 0.0);
    assert_eq!(scene.result(over), PlaybackResult::Rejected);

    scene.evaluate();
    let over = scene.then(last, FALL, 0.0);
    assert_eq!(scene.result(over), PlaybackResult::Rejected);
    assert_eq!(scene.result(last), PlaybackResult::Active);
}

#[test]
fn a_looping_state_keeps_its_follow_on_waiting() {
    let mut scene = Scene::new();
    let idle = scene.play(IDLE, 0.0);
    let fall = scene.then(idle, FALL, 0.0);
    near(scene.evaluates(20).y, 0.0);
    assert_eq!(scene.result(idle), PlaybackResult::Active);
    assert_eq!(scene.result(fall), PlaybackResult::Active);
    assert_eq!(scene.shown(fall), PlaybackContribution::None);

    scene.play(LAND, 0.0);
    near(scene.evaluate().y, 3.0);
    assert_eq!(scene.result(fall), PlaybackResult::Cancelled);
}
