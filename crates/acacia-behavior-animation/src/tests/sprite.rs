//! The sprite tasks on a `SpriteAnimator`.

use acacia_animation2d::SpriteAnimationClip;
use acacia_behavior::{ExitCause, LayerStatus, ParallelPolicy};
use acacia_core::playback::PlaybackResult;
use acacia_core::{AssetId, Entity};

use super::fixture::{Brain, FRAME, KEY, Scene, Value, WAIT, WHEN_STARTED, last_result, parallel};
use super::{observe_finished, observe_frame, play_sprite};
use crate::sprite::PLAY_SPRITE_CLIP;

fn animated(frames: u32) -> (Scene, Entity, AssetId) {
    let mut scene = Scene::new();
    let entity = scene.spawn();
    let clip = scene.sprite_clip(frames, FRAME);
    scene.sprite_animator(entity, clip);
    (scene, entity, clip)
}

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
fn an_interrupting_play_ends_what_ran() {
    let (mut scene, entity, clip) = animated(8);
    let running = scene.sprite_play(entity, clip);
    let mut brain = Brain::new(&mut scene, entity, play_sprite(clip, KEY));

    brain.frame(&mut scene);

    assert_eq!(scene.sprite_result(entity, running), PlaybackResult::Interrupted);
    let held = scene.sprite_current(entity);
    assert_ne!(held, running);
    assert_eq!(scene.sprite_result(entity, held), PlaybackResult::Active);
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

#[test]
fn a_non_finite_speed_is_an_explicit_failure() {
    let (mut scene, entity, clip) = animated(2);
    let mut brain = Brain::new(
        &mut scene,
        entity,
        play_sprite(clip, KEY).with("Speed", Value::Float(f32::NAN)),
    );

    assert_eq!(brain.frame(&mut scene), LayerStatus::Failure);

    assert_eq!(scene.failure_kinds(), ["InvalidConfiguration"]);
}

#[test]
fn when_started_leaves_the_playback_running_on_its_own() {
    let (mut scene, entity, clip) = animated(8);
    let mut brain = Brain::new(
        &mut scene,
        entity,
        play_sprite(clip, 0).with("Completion", WHEN_STARTED),
    );

    assert_eq!(brain.frame(&mut scene), LayerStatus::Success);

    let frame = scene.sprite_frame(entity).expect("the clip shows a frame");
    scene.step(FRAME);
    assert_eq!(scene.sprite_frame(entity), Some(frame + 1));
}

#[test]
fn observing_the_finish_sees_the_frame_it_happens_on() {
    let (mut scene, entity, _) = animated(2);

    let mut check = Brain::new(&mut scene, entity, observe_finished());
    assert_eq!(check.frame(&mut scene), LayerStatus::Failure);

    scene.step(FRAME);
    let mut waiting = Brain::new(&mut scene, entity, observe_finished().with("Mode", WAIT));
    assert_eq!(waiting.frame(&mut scene), LayerStatus::Success);
    assert!(scene.failures().is_empty());
}

#[test]
fn observing_a_frame_waits_for_it_or_fails_at_once() {
    let (mut scene, entity, _) = animated(4);

    let mut check = Brain::new(
        &mut scene,
        entity,
        observe_frame(3).with("Mode", Value::Choice("Check")),
    );
    assert_eq!(check.frame(&mut scene), LayerStatus::Failure);

    let mut waiting = Brain::new(&mut scene, entity, observe_frame(3));
    assert_eq!(waiting.frame(&mut scene), LayerStatus::Running);
    assert_eq!(waiting.run_to_end(&mut scene), LayerStatus::Success);
}

#[test]
fn a_negative_frame_is_never_shown() {
    let (mut scene, entity, _) = animated(4);

    let mut check = Brain::new(
        &mut scene,
        entity,
        observe_frame(-1).with("Mode", Value::Choice("Check")),
    );
    assert_eq!(check.frame(&mut scene), LayerStatus::Failure);
}

#[test]
fn an_entity_with_no_animator_fails_every_task() {
    let mut scene = Scene::new();
    let entity = scene.spawn();
    let clip = scene.sprite_clip(2, FRAME);

    for node in [play_sprite(clip, 0), observe_finished(), observe_frame(0)] {
        let mut brain = Brain::new(&mut scene, entity, node);
        assert_eq!(brain.frame(&mut scene), LayerStatus::Failure);
        let failures = scene.failures();
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].kind, "MissingAnimator");
        assert_eq!(failures[0].message, "The target has no SpriteAnimator.");
    }
}
