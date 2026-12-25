//! The sprite tasks on a `SpriteAnimator`.

use acacia_behavior::LayerStatus;
use acacia_core::playback::PlaybackResult;

use super::fixture::{Brain, FRAME, KEY, Scene, Value, WAIT, WHEN_STARTED};
use super::sprite_scene::animated;
use super::tasks::{observe_finished, observe_frame, play_sprite};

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
