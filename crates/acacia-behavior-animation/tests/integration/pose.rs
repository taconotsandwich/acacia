//! The pose tasks on an `Animator3D`.

use acacia_animation_core::{AnimationFade, AnimationRestart, AnimationSync, StateTarget};
use acacia_animation3d::Animator3D;
use acacia_animation3d::engine;
use acacia_animation3d::montage::Montage3D;
use acacia_behavior::{LayerStatus, ParallelPolicy};
use acacia_core::playback::{PlaybackOwner, PlaybackResult};
use acacia_core::{AssetId, Entity};
use acacia_curve::Ease;

use super::fixture::{Brain, FRAME, KEY, Node, Scene, Task, Value, WAIT, WHEN_STARTED, parallel, sequence};
use super::pose_scene::{LAND, PoseRig, SHOT, SLOT, STATE_TAG, owned, rigged};
use super::tasks::{CHANNEL, observe_slot, observe_tag, play_montage, play_state, queue_state};

#[test]
fn a_tag_observation_reads_clips_and_not_the_state_itself() {
    let (mut scene, rig) = rigged();
    let mut brain = Brain::new(
        &mut scene,
        rig.entity,
        sequence([
            play_state(SHOT, KEY).with("Completion", WHEN_STARTED).into(),
            observe_tag(STATE_TAG).into(),
        ]),
    );

    assert_eq!(brain.frame(&mut scene), LayerStatus::Failure);

    assert!(!scene.shows(rig.entity, STATE_TAG));
    assert!(scene.shows(rig.entity, "firing"));
}

#[test]
fn one_release_ends_a_state_and_its_follow_on() {
    let (mut scene, rig) = rigged();
    let mut brain = Brain::new(
        &mut scene,
        rig.entity,
        sequence([
            play_state(SHOT, KEY).with("Completion", WHEN_STARTED).into(),
            observe_tag("firing").with("Mode", WAIT).into(),
            queue_state(KEY, LAND).into(),
        ]),
    );

    brain.frame(&mut scene);
    let first = owned(&scene, rig.entity);
    brain.frame(&mut scene);
    let follower = scene
        .pose_owned(rig.entity)
        .into_iter()
        .map(|entry| entry.handle)
        .find(|handle| *handle != first)
        .expect("the follow-on is owned");
    assert_eq!(scene.pose_result(rig.entity, follower), PlaybackResult::Active);

    brain.stop(&mut scene);

    assert_eq!(scene.pose_result(rig.entity, first), PlaybackResult::Unknown);
    assert_eq!(scene.pose_result(rig.entity, follower), PlaybackResult::Unknown);
}

/// Runs `node` on the rig's entity, expects it to fail with `kind` and
/// `message`, and stops it.
fn refused(scene: &mut Scene, rig: &PoseRig, node: Node, kind: &str, message: &str) {
    let mut brain = Brain::new(scene, rig.entity, node);
    assert_eq!(brain.frame(scene), LayerStatus::Failure);
    let failures = scene.failures();
    assert_eq!(failures.len(), 1, "{kind}");
    assert_eq!(failures[0].kind, kind);
    assert_eq!(failures[0].message, message);
    brain.stop(scene);
}

#[test]
fn queueing_needs_a_key_holding_a_finished_play_of_a_pose_state() {
    let (mut scene, rig) = rigged();

    let cases = [
        (
            queue_state(0, LAND).into(),
            "InvalidConfiguration",
            "No key to queue on.",
        ),
        (
            queue_state(KEY, LAND).into(),
            "NoPlayback",
            "Key 1 holds nothing to follow.",
        ),
        (
            parallel(
                ParallelPolicy::RequireAll,
                [play_state(SHOT, KEY).into(), queue_state(KEY, LAND).into()],
            ),
            "PlaybackHeldByTask",
            "A running task holds this key's playback.",
        ),
    ];
    for (node, kind, message) in cases {
        refused(&mut scene, &rig, node, kind, message);
    }
}

#[cfg(feature = "animation2d")]
#[test]
fn queueing_after_a_sprite_play_is_an_explicit_failure() {
    let (mut scene, rig) = rigged();
    let clip = scene.sprite_clip(8, FRAME);
    scene.sprite_animator(rig.entity, clip);

    let node = sequence([
        super::tasks::play_sprite(clip, KEY)
            .with("Completion", WHEN_STARTED)
            .into(),
        queue_state(KEY, LAND).into(),
    ]);

    refused(
        &mut scene,
        &rig,
        node,
        "IncompatiblePlayback",
        "Key 1 does not hold a pose state.",
    );
}

#[test]
fn a_queued_state_refuses_what_the_animator_would() {
    let cases = [
        queue_state(KEY, 70_000),
        queue_state(KEY, LAND).with("Curve", Value::Text("Wobbly".to_string())),
        queue_state(KEY, LAND).with("EarlyFadeSeconds", Value::Float(-1.0)),
        queue_state(KEY, LAND).with("FadeSeconds", Value::Float(f32::INFINITY)),
    ];
    for node in cases {
        let (mut scene, rig) = rigged();
        let mut brain = Brain::new(
            &mut scene,
            rig.entity,
            sequence([
                play_state(SHOT, KEY).with("Completion", WHEN_STARTED).into(),
                node.into(),
            ]),
        );
        assert_eq!(brain.frame(&mut scene), LayerStatus::Failure);
        assert_eq!(scene.failure_kinds(), ["InvalidConfiguration"]);
    }
}

#[test]
fn a_montage_that_will_not_load_fails_as_missing() {
    let (mut scene, rig) = rigged();
    let missing = scene.unloadable::<Montage3D>();
    let mut brain = Brain::new(&mut scene, rig.entity, play_montage(missing, KEY));

    assert_eq!(brain.run_to_end(&mut scene), LayerStatus::Failure);

    let failures = scene.failures();
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].kind, "MissingAsset");
    assert_eq!(failures[0].message, format!("Montage '{missing}' did not load."));
}

/// Plays `state` on `entity`'s animator as a script's direct play does.
fn play_directly(scene: &mut Scene, entity: Entity, state: u32) {
    let options = acacia_animation_core::engine::check_play_state(
        AnimationFade {
            seconds: 0.0,
            curve: Ease::Linear,
        },
        AnimationRestart::Restart,
        AnimationSync::None,
        PlaybackOwner::NONE,
    )
    .expect("the options are valid");
    let target = StateTarget {
        channel: CHANNEL,
        state: state as u16,
    };
    scene.write(entity, |animator: &mut Animator3D| {
        engine::animator_play_state(animator, target, options);
    });
}

#[test]
fn observing_a_tag_waits_for_it_or_fails_at_once() {
    let (mut scene, rig) = rigged();

    assert_eq!(
        Brain::new(&mut scene, rig.entity, observe_tag("calm")).frame(&mut scene),
        LayerStatus::Success
    );
    assert_eq!(
        Brain::new(&mut scene, rig.entity, observe_tag("firing")).frame(&mut scene),
        LayerStatus::Failure
    );

    let mut waiting = Brain::new(&mut scene, rig.entity, observe_tag("firing").with("Mode", WAIT));
    assert_eq!(waiting.frame(&mut scene), LayerStatus::Running);
    play_directly(&mut scene, rig.entity, SHOT);
    scene.step(FRAME);
    assert_eq!(waiting.frame(&mut scene), LayerStatus::Success);
    assert!(scene.failures().is_empty());
}

#[test]
fn observing_a_slot_waits_for_a_montage_or_fails_at_once() {
    let (mut scene, rig) = rigged();
    let montage = scene.montage(rig.clip);

    assert_eq!(
        Brain::new(&mut scene, rig.entity, observe_slot(SLOT)).frame(&mut scene),
        LayerStatus::Failure
    );

    let mut brain = Brain::new(
        &mut scene,
        rig.entity,
        parallel(
            ParallelPolicy::RequireOne,
            [
                play_montage(montage, KEY).into(),
                observe_slot(SLOT).with("Mode", WAIT).into(),
            ],
        ),
    );
    assert_eq!(brain.run_to_end(&mut scene), LayerStatus::Success);
    assert!(scene.failures().is_empty());
}

#[test]
fn an_entity_with_no_animator_fails_every_task() {
    let (mut scene, rig) = rigged();
    let plain = scene.spawn();
    let montage = scene.montage(rig.clip);

    for node in [
        play_state(SHOT, 0),
        play_montage(montage, 0),
        observe_tag("calm"),
        observe_slot(SLOT),
    ] {
        let mut brain = Brain::new(&mut scene, plain, node);
        assert_eq!(brain.run_to_end(&mut scene), LayerStatus::Failure);
        let failures = scene.failures();
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].kind, "MissingAnimator");
        assert_eq!(failures[0].message, "The target has no Animator3D.");
    }
}

/// A task node that plays, given the montage to play.
type PlayNode = fn(AssetId) -> Task;

#[test]
fn a_played_state_or_montage_refuses_what_the_animator_would() {
    let cases: [(PlayNode, Option<&str>); 4] = [
        (|_| play_state(SHOT, 0).with("FadeSeconds", Value::Float(-1.0)), None),
        (
            |_| play_state(SHOT, 0).with("Curve", Value::Text("Wobbly".to_string())),
            Some("Unknown Ease curve."),
        ),
        (|_| play_state(70_000, 0), Some("No channel has that many states.")),
        (
            |montage| play_montage(montage, 0).with("Speed", Value::Float(f32::NAN)),
            None,
        ),
    ];
    for (node, message) in cases {
        let (mut scene, rig) = rigged();
        let montage = scene.montage(rig.clip);
        let mut brain = Brain::new(&mut scene, rig.entity, node(montage));
        assert_eq!(brain.run_to_end(&mut scene), LayerStatus::Failure);
        let failures = scene.failures();
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].kind, "InvalidConfiguration");
        if let Some(message) = message {
            assert_eq!(failures[0].message, message);
        }
    }
}

#[test]
fn an_animator_target_bound_by_the_host_plays_the_state() {
    let mut scene = Scene::new();
    let owner = scene.spawn();
    let other = scene.spawn();
    let rig = PoseRig::new(&mut scene, other);
    let mut brain = Brain::new(&mut scene, owner, play_state(SHOT, 0).with("Target", Value::Id(3)));
    brain.bind_target(3, rig.entity);

    assert_eq!(brain.run_to_end(&mut scene), LayerStatus::Success);
    assert!(scene.failures().is_empty());
}
