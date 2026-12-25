//! What a playback key holds after the pose tasks.

use acacia_behavior::LayerStatus;
use acacia_core::playback::PlaybackResult;

use super::fixture::{Brain, KEY, Value, WHEN_STARTED, sequence};
use super::key::last_result;
use super::pose_scene::{LAND, SHOT, owned, rigged};
use super::tasks::{CHANNEL, play_montage, play_state, queue_state, stop, wait};

#[test]
fn a_played_state_runs_until_its_clip_ends() {
    let (mut scene, rig) = rigged();
    assert!(scene.shows(rig.entity, "calm"));
    let mut brain = Brain::new(&mut scene, rig.entity, play_state(SHOT, KEY));

    assert_eq!(brain.frame(&mut scene), LayerStatus::Running);
    assert!(scene.shows(rig.entity, "firing"));
    assert!(!scene.shows(rig.entity, "calm"));

    assert_eq!(brain.run_to_end(&mut scene), LayerStatus::Success);

    assert!(scene.failures().is_empty());
    assert_eq!(last_result(&mut scene, &mut brain, KEY), PlaybackResult::Completed);
}

#[test]
fn a_channel_or_state_the_graph_does_not_have_fails_at_the_next_evaluation() {
    for (channel, state) in [(u32::MAX, 0), (CHANNEL, 99)] {
        let (mut scene, rig) = rigged();
        let mut brain = Brain::new(
            &mut scene,
            rig.entity,
            play_state(state, KEY).with("Channel", Value::Id(channel)),
        );

        assert_eq!(brain.frame(&mut scene), LayerStatus::Running);
        assert_eq!(brain.frame(&mut scene), LayerStatus::Failure);

        assert_eq!(scene.failure_kinds(), ["PlaybackEnded"]);
        assert_eq!(last_result(&mut scene, &mut brain, KEY), PlaybackResult::Rejected);
    }
}

#[test]
fn stopping_the_behavior_releases_the_state() {
    let (mut scene, rig) = rigged();
    let mut brain = Brain::new(&mut scene, rig.entity, play_state(SHOT, KEY));
    brain.frame(&mut scene);
    let held = owned(&scene, rig.entity);
    assert_eq!(scene.pose_result(rig.entity, held), PlaybackResult::Active);

    brain.stop(&mut scene);

    assert_eq!(scene.pose_result(rig.entity, held), PlaybackResult::Unknown);
    assert_eq!(last_result(&mut scene, &mut brain, KEY), PlaybackResult::Cancelled);
}

#[test]
fn a_queued_state_follows_and_the_task_runs_until_it_ends() {
    let (mut scene, rig) = rigged();
    let mut brain = Brain::new(
        &mut scene,
        rig.entity,
        sequence([
            play_state(SHOT, KEY).with("Completion", WHEN_STARTED).into(),
            queue_state(KEY, LAND).into(),
        ]),
    );

    assert_eq!(brain.frame(&mut scene), LayerStatus::Running);
    assert!(scene.shows(rig.entity, "firing"));
    assert!(!scene.shows(rig.entity, "landing"));

    assert_eq!(brain.frame(&mut scene), LayerStatus::Running);
    assert!(scene.shows(rig.entity, "landing"));

    assert_eq!(brain.run_to_end(&mut scene), LayerStatus::Success);
    assert!(scene.failures().is_empty());
    assert_eq!(last_result(&mut scene, &mut brain, KEY), PlaybackResult::Completed);
}

#[test]
fn a_started_state_is_waited_on_and_stopped_through_its_key() {
    let (mut scene, rig) = rigged();
    let mut brain = Brain::new(
        &mut scene,
        rig.entity,
        sequence([
            play_state(SHOT, KEY).with("Completion", WHEN_STARTED).into(),
            wait(KEY).into(),
        ]),
    );

    assert_eq!(brain.run_to_end(&mut scene), LayerStatus::Success);
    assert_eq!(last_result(&mut scene, &mut brain, KEY), PlaybackResult::Completed);

    let mut stopped = Brain::new(
        &mut scene,
        rig.entity,
        sequence([
            play_state(LAND, KEY).with("Completion", WHEN_STARTED).into(),
            stop(KEY).with("Stop", Value::Choice("Immediate")).into(),
        ]),
    );
    assert_eq!(stopped.frame(&mut scene), LayerStatus::Success);
    assert!(scene.failures().is_empty());
    assert_eq!(last_result(&mut scene, &mut stopped, KEY), PlaybackResult::Cancelled);
}

#[test]
fn a_played_montage_holds_its_slot_until_it_ends() {
    let (mut scene, rig) = rigged();
    let montage = scene.montage(rig.clip);
    let mut brain = Brain::new(&mut scene, rig.entity, play_montage(montage, KEY));

    let entity = rig.entity;
    assert_eq!(
        brain.run_until(&mut scene, |scene| scene.slot_held(entity)),
        LayerStatus::Running
    );

    assert_eq!(brain.run_to_end(&mut scene), LayerStatus::Success);

    assert!(scene.failures().is_empty());
    assert!(!scene.slot_held(rig.entity));
    assert_eq!(last_result(&mut scene, &mut brain, KEY), PlaybackResult::Completed);
}

#[test]
fn stopping_the_behavior_takes_the_montage_out_of_its_slot() {
    let (mut scene, rig) = rigged();
    let montage = scene.montage(rig.clip);
    let mut brain = Brain::new(
        &mut scene,
        rig.entity,
        play_montage(montage, KEY).with("OnExit", Value::Choice("Immediate")),
    );
    let entity = rig.entity;
    brain.run_until(&mut scene, |scene| scene.slot_held(entity));
    let held = owned(&scene, rig.entity);

    brain.stop(&mut scene);

    assert!(!scene.slot_held(rig.entity));
    assert_eq!(scene.pose_result(rig.entity, held), PlaybackResult::Unknown);
    assert_eq!(last_result(&mut scene, &mut brain, KEY), PlaybackResult::Cancelled);
}
