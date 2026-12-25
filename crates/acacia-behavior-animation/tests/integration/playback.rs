//! The keyed playback tasks, and the targets every animation task resolves,
//! on sprite animators.

use acacia_behavior::LayerStatus;
use acacia_core::playback::PlaybackResult;

use super::fixture::{Brain, FRAME, KEY, Scene, Value, WHEN_STARTED, sequence};
use super::sprite_scene::animated;
use super::tasks::{observe_frame, play_sprite, stop, wait};

const OTHER: u32 = 5;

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
