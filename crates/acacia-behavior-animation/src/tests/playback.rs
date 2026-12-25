//! The keyed playback tasks, and the targets every animation task resolves,
//! on sprite animators.

use acacia_behavior::{LayerStatus, ParallelPolicy};
use acacia_core::playback::PlaybackResult;
use acacia_core::{AssetId, Entity};

use super::fixture::{Brain, FRAME, KEY, Scene, Value, WHEN_STARTED, last_result, parallel, sequence};
use super::{observe_frame, play_sprite, stop, wait};

const OTHER: u32 = 5;

/// A scene with a sprite animator on a new entity, playing a clip of
/// `frames` frames that each show for one frame.
fn animated(frames: u32) -> (Scene, Entity, AssetId) {
    let mut scene = Scene::new();
    let entity = scene.spawn();
    let clip = scene.sprite_clip(frames, FRAME);
    scene.sprite_animator(entity, clip);
    (scene, entity, clip)
}

#[test]
fn a_wait_ends_when_a_started_playback_completes() {
    let (mut scene, entity, clip) = animated(2);
    let mut brain = Brain::new(
        &mut scene,
        entity,
        sequence([
            play_sprite(clip, KEY).with("Completion", WHEN_STARTED).into(),
            wait(KEY).into(),
        ]),
    );

    assert_eq!(brain.frame(&mut scene), LayerStatus::Running);
    let held = scene.sprite_current(entity);
    assert_eq!(brain.frame(&mut scene), LayerStatus::Running);
    assert_eq!(brain.frame(&mut scene), LayerStatus::Success);

    assert_eq!(scene.sprite_result(entity, held), PlaybackResult::Unknown);
    assert_eq!(last_result(&mut scene, &mut brain, KEY), PlaybackResult::Completed);
}

#[test]
fn a_wait_reads_a_cut_playback_by_its_condition() {
    for (until, expected, kinds) in [
        ("Completed", LayerStatus::Failure, &["PlaybackEnded"][..]),
        ("Ended", LayerStatus::Success, &[][..]),
    ] {
        let (mut scene, entity, clip) = animated(8);
        let mut brain = Brain::new(
            &mut scene,
            entity,
            sequence([
                play_sprite(clip, KEY).with("Completion", WHEN_STARTED).into(),
                stop(KEY).into(),
                wait(KEY).with("Until", Value::Choice(until)).into(),
            ]),
        );

        assert_eq!(brain.frame(&mut scene), expected);

        let logged = scene.failures();
        assert_eq!(
            logged.iter().map(|failure| failure.kind.as_str()).collect::<Vec<_>>(),
            kinds
        );
        if let Some(failure) = logged.first() {
            assert_eq!(failure.message, "The playback ended with Cancelled.");
        }
        assert_eq!(last_result(&mut scene, &mut brain, KEY), PlaybackResult::Cancelled);
    }
}

#[test]
fn a_wait_on_an_empty_key_fails_and_a_stop_succeeds() {
    let mut scene = Scene::new();
    let entity = scene.spawn();

    let mut waiting = Brain::new(&mut scene, entity, wait(KEY));
    assert_eq!(waiting.frame(&mut scene), LayerStatus::Failure);
    let failures = scene.failures();
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].kind, "NoPlayback");
    assert_eq!(failures[0].message, "Key 1 holds no playback.");

    let mut stopping = Brain::new(&mut scene, entity, stop(KEY));
    assert_eq!(stopping.frame(&mut scene), LayerStatus::Success);
    assert!(scene.failures().is_empty());
}

#[test]
fn a_wait_or_stop_with_no_key_is_an_explicit_failure() {
    let mut scene = Scene::new();
    let entity = scene.spawn();

    for (node, message) in [(wait(0), "No key to wait on."), (stop(0), "No key to stop.")] {
        let mut brain = Brain::new(&mut scene, entity, node);
        assert_eq!(brain.frame(&mut scene), LayerStatus::Failure);
        let failures = scene.failures();
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].kind, "InvalidConfiguration");
        assert_eq!(failures[0].message, message);
    }
}

#[test]
fn a_stop_ends_a_started_playback_and_releases_it() {
    let (mut scene, entity, clip) = animated(8);
    let mut brain = Brain::new(
        &mut scene,
        entity,
        sequence([
            play_sprite(clip, KEY).with("Completion", WHEN_STARTED).into(),
            observe_frame(1).into(),
            stop(KEY).into(),
        ]),
    );

    brain.frame(&mut scene);
    let held = scene.sprite_current(entity);
    assert_eq!(brain.frame(&mut scene), LayerStatus::Success);

    assert_eq!(scene.sprite_result(entity, held), PlaybackResult::Unknown);
    let frame = scene.sprite_frame(entity);
    scene.step(FRAME);
    assert_eq!(scene.sprite_frame(entity), frame);
    assert_eq!(last_result(&mut scene, &mut brain, KEY), PlaybackResult::Cancelled);
}

#[test]
fn a_play_on_a_key_a_running_task_holds_fails() {
    let (mut scene, entity, clip) = animated(8);
    let mut brain = Brain::new(
        &mut scene,
        entity,
        parallel(
            ParallelPolicy::RequireAll,
            [play_sprite(clip, KEY).into(), play_sprite(clip, KEY).into()],
        ),
    );

    assert_eq!(brain.frame(&mut scene), LayerStatus::Failure);

    let failures = scene.failures();
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].kind, "PlaybackHeldByTask");
    assert_eq!(failures[0].message, "A running task holds this key's playback.");
    let key = brain.key(&mut scene, KEY);
    assert_eq!(key.current, None);
    assert!(!key.held_by_task);
}

#[test]
fn a_stop_on_a_held_key_fails_the_holder_which_releases_it() {
    let (mut scene, entity, clip) = animated(8);
    let mut brain = Brain::new(
        &mut scene,
        entity,
        parallel(
            ParallelPolicy::RequireAll,
            [
                play_sprite(clip, KEY).into(),
                sequence([observe_frame(1).into(), stop(KEY).into()]),
            ],
        ),
    );

    assert_eq!(brain.frame(&mut scene), LayerStatus::Running);
    let held = scene.sprite_current(entity);
    assert_eq!(brain.frame(&mut scene), LayerStatus::Running);
    assert_eq!(brain.frame(&mut scene), LayerStatus::Failure);

    assert_eq!(scene.failure_kinds(), ["PlaybackEnded"]);
    assert_eq!(scene.sprite_result(entity, held), PlaybackResult::Unknown);
    assert_eq!(last_result(&mut scene, &mut brain, KEY), PlaybackResult::Cancelled);
}

#[test]
fn a_new_play_on_a_key_releases_what_it_held() {
    let (mut scene, entity, clip) = animated(8);
    let mut brain = Brain::new(
        &mut scene,
        entity,
        sequence([
            play_sprite(clip, KEY).with("Completion", WHEN_STARTED).into(),
            observe_frame(1).into(),
            play_sprite(clip, KEY).with("Completion", WHEN_STARTED).into(),
        ]),
    );

    brain.frame(&mut scene);
    let first = scene.sprite_current(entity);
    assert_eq!(brain.frame(&mut scene), LayerStatus::Success);

    assert_eq!(scene.sprite_result(entity, first), PlaybackResult::Unknown);
    let key = brain.key(&mut scene, KEY);
    let second = key.current.expect("the key holds the second play").handle;
    assert_ne!(second, first);
    assert_eq!(second, scene.sprite_current(entity));
    assert_eq!(key.last, PlaybackResult::Active);
}

#[test]
fn a_playback_that_outlives_its_task_is_not_ended_by_the_behavior_stopping() {
    let (mut scene, entity, clip) = animated(8);
    let mut brain = Brain::new(
        &mut scene,
        entity,
        sequence([
            play_sprite(clip, KEY).with("Completion", WHEN_STARTED).into(),
            observe_frame(4).into(),
        ]),
    );

    brain.frame(&mut scene);
    let held = scene.sprite_current(entity);
    brain.stop(&mut scene);

    assert_eq!(scene.sprite_result(entity, held), PlaybackResult::Active);
}

#[test]
fn an_unbound_target_is_an_explicit_failure() {
    let (mut scene, entity, clip) = animated(8);
    let mut brain = Brain::new(
        &mut scene,
        entity,
        play_sprite(clip, 0).with("Target", Value::Id(OTHER)),
    );

    assert_eq!(brain.frame(&mut scene), LayerStatus::Failure);

    let failures = scene.failures();
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].kind, "InvalidTarget");
    assert_eq!(failures[0].message, "Animator target 5 is not bound.");
}

#[test]
fn a_bound_target_plays_on_its_entity_and_unbinding_ends_that() {
    let mut scene = Scene::new();
    let owner = scene.spawn();
    let other = scene.spawn();
    let clip = scene.sprite_clip(8, FRAME);
    scene.sprite_animator(other, clip);
    let running = scene.sprite_play(other, clip);
    let node = play_sprite(clip, 0).with("Target", Value::Id(OTHER));
    let mut brain = Brain::new(&mut scene, owner, node.clone());
    brain.bind_target(OTHER, other);

    assert_eq!(brain.frame(&mut scene), LayerStatus::Running);
    assert_eq!(scene.sprite_result(other, running), PlaybackResult::Interrupted);
    brain.stop(&mut scene);

    let mut unbound = Brain::new(&mut scene, owner, node);
    unbound.bind_target(OTHER, other);
    unbound.unbind_target(OTHER);
    assert_eq!(unbound.frame(&mut scene), LayerStatus::Failure);
    assert_eq!(scene.failure_kinds(), ["InvalidTarget"]);
}

#[test]
fn a_destroyed_target_is_an_explicit_failure() {
    let mut scene = Scene::new();
    let owner = scene.spawn();
    let other = scene.spawn();
    let clip = scene.sprite_clip(8, FRAME);
    scene.sprite_animator(other, clip);
    scene.app.world.despawn(other);
    let mut brain = Brain::new(&mut scene, owner, play_sprite(clip, 0).with("Target", Value::Id(OTHER)));
    brain.bind_target(OTHER, other);

    assert_eq!(brain.frame(&mut scene), LayerStatus::Failure);

    let failures = scene.failures();
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].kind, "InvalidTarget");
    assert_eq!(failures[0].message, "The animator's entity is gone.");
}

#[test]
fn a_target_destroyed_mid_play_fails_and_exits_cleanly() {
    let mut scene = Scene::new();
    let owner = scene.spawn();
    let other = scene.spawn();
    let clip = scene.sprite_clip(8, FRAME);
    scene.sprite_animator(other, clip);
    let mut brain = Brain::new(&mut scene, owner, play_sprite(clip, 0).with("Target", Value::Id(OTHER)));
    brain.bind_target(OTHER, other);
    assert_eq!(brain.frame(&mut scene), LayerStatus::Running);

    scene.app.world.despawn(other);

    assert_eq!(brain.frame(&mut scene), LayerStatus::Failure);
    let failures = scene.failures();
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].kind, "PlaybackEnded");
    assert_eq!(failures[0].message, "The playback ended with TargetLost.");
}
