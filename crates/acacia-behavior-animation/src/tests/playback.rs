//! What a playback key holds after the keyed playback tasks, on sprite
//! animators.

use acacia_behavior::{LayerStatus, ParallelPolicy};
use acacia_core::playback::PlaybackResult;

use super::fixture::{Brain, FRAME, KEY, Value, WHEN_STARTED, parallel, sequence};
use super::key::last_result;
use super::sprite_scene::animated;
use super::tasks::{observe_frame, play_sprite, stop, wait};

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
