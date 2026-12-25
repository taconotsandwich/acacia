//! What a playback key holds after a sprite play.

use acacia_animation2d::SpriteAnimationClip;
use acacia_behavior::{ExitCause, LayerStatus, ParallelPolicy};
use acacia_core::playback::PlaybackResult;

use super::fixture::{Brain, FRAME, KEY, Value, parallel};
use super::key::last_result;
use super::sprite_scene::animated;
use super::tasks::{observe_frame, play_sprite};
use crate::sprite::PLAY_SPRITE_CLIP;

#[test]
fn a_play_runs_until_the_clip_completes() {
    let (mut scene, entity, clip) = animated(2);
    let mut brain = Brain::new(&mut scene, entity, play_sprite(clip, KEY));

    assert_eq!(brain.frame(&mut scene), LayerStatus::Running);
    let held = scene.sprite_current(entity);
    assert_eq!(scene.sprite_result(entity, held), PlaybackResult::Active);
    assert_eq!(brain.frame(&mut scene), LayerStatus::Running);
    assert_eq!(brain.frame(&mut scene), LayerStatus::Success);

    assert!(scene.failures().is_empty());
    assert_eq!(last_result(&mut scene, &mut brain, KEY), PlaybackResult::Completed);
}

#[test]
fn a_completed_play_releases_its_playback_but_keeps_its_result() {
    let (mut scene, entity, clip) = animated(2);
    let mut brain = Brain::new(&mut scene, entity, play_sprite(clip, KEY));

    brain.frame(&mut scene);
    let held = scene.sprite_current(entity);
    brain.frame(&mut scene);
    assert_eq!(scene.sprite_result(entity, held), PlaybackResult::Completed);
    brain.frame(&mut scene);

    assert_eq!(scene.sprite_result(entity, held), PlaybackResult::Unknown);
    let key = brain.key(&mut scene, KEY);
    assert_eq!(key.current, None);
    assert_eq!(key.last, PlaybackResult::Completed);
}

#[test]
fn stopping_the_behavior_stops_and_releases_the_playback() {
    let (mut scene, entity, clip) = animated(8);
    let mut brain = Brain::new(&mut scene, entity, play_sprite(clip, KEY));
    brain.frame(&mut scene);
    let held = scene.sprite_current(entity);
    assert_eq!(scene.sprite_result(entity, held), PlaybackResult::Active);

    brain.stop(&mut scene);

    assert_eq!(brain.exits, [ExitCause::Cancelled]);
    assert_eq!(scene.sprite_result(entity, held), PlaybackResult::Unknown);
    let frame = scene.sprite_frame(entity);
    scene.step(FRAME);
    assert_eq!(scene.sprite_frame(entity), frame);
    assert_eq!(last_result(&mut scene, &mut brain, KEY), PlaybackResult::Cancelled);
}

#[test]
fn an_interrupting_sibling_stops_and_releases_the_playback() {
    let (mut scene, entity, clip) = animated(8);
    let mut brain = Brain::new(
        &mut scene,
        entity,
        parallel(
            ParallelPolicy::RequireOne,
            [play_sprite(clip, KEY).into(), observe_frame(2).into()],
        ),
    );

    brain.frame(&mut scene);
    let held = scene.sprite_current(entity);
    brain.frame(&mut scene);
    assert_eq!(brain.frame(&mut scene), LayerStatus::Success);

    assert!(brain.exits.contains(&ExitCause::Completed));
    assert!(brain.exits.iter().any(|cause| *cause != ExitCause::Completed));
    assert_eq!(scene.sprite_result(entity, held), PlaybackResult::Unknown);
    let frame = scene.sprite_frame(entity);
    scene.step(FRAME);
    assert_eq!(scene.sprite_frame(entity), frame);
    assert_eq!(last_result(&mut scene, &mut brain, KEY), PlaybackResult::Cancelled);
}

#[test]
fn a_rejected_play_fails_and_leaves_what_ran() {
    let (mut scene, entity, clip) = animated(8);
    let running = scene.sprite_play(entity, clip);
    let mut brain = Brain::new(
        &mut scene,
        entity,
        play_sprite(clip, KEY).with("Replacement", Value::Choice("Reject")),
    );

    assert_eq!(brain.frame(&mut scene), LayerStatus::Running);
    assert_eq!(brain.frame(&mut scene), LayerStatus::Failure);

    let failures = scene.failures();
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].kind, "PlaybackEnded");
    assert_eq!(failures[0].message, "The playback ended with Rejected.");
    assert_eq!(scene.sprite_result(entity, running), PlaybackResult::Active);
    assert_eq!(last_result(&mut scene, &mut brain, KEY), PlaybackResult::Rejected);
}

#[test]
fn a_clip_that_will_not_load_fails_as_missing() {
    let (mut scene, entity, _) = animated(2);
    let missing = scene.unloadable::<SpriteAnimationClip>();
    let mut brain = Brain::new(&mut scene, entity, play_sprite(missing, KEY));

    assert_eq!(brain.run_to_end(&mut scene), LayerStatus::Failure);

    let failures = scene.failures();
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].task, PLAY_SPRITE_CLIP);
    assert_eq!(failures[0].kind, "MissingAsset");
    assert_eq!(last_result(&mut scene, &mut brain, KEY), PlaybackResult::TargetLost);
}
