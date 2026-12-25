//! How played states end: stops, owners, graphs going away, and seeking.

use super::*;
use acacia_animation_core::{AnimationNodeId, AnimationSeekEvents};
use acacia_core::playback::{PlaybackStatus, PlaybackStop};

#[test]
fn stop_ends_the_playback_and_what_follows_it_on_the_next_evaluation() {
    let mut scene = Scene::new();
    let jump = scene.play(JUMP, 0.0);
    let fall = scene.then(jump, FALL, 0.0);
    scene.evaluate();

    scene.animator.stop_playback(jump, PlaybackStop::BlendOut);
    assert_eq!(scene.result(jump), PlaybackResult::Active);

    near(scene.evaluate().y, 1.0);
    assert_eq!(scene.result(jump), PlaybackResult::Cancelled);
    assert_eq!(scene.shown(jump), PlaybackContribution::None);
    assert_eq!(scene.result(fall), PlaybackResult::Cancelled);
    assert_eq!(scene.channels(), 0);
    // A channel always shows a state: this one stays, and nothing follows it.
    near(scene.evaluates(8).y, 1.0);
}

#[test]
fn stop_cancels_what_is_still_queued_at_once() {
    let mut scene = Scene::new();
    let jump = scene.play(JUMP, 0.0);
    let fall = scene.then(jump, FALL, 0.0);
    scene.animator.stop_playback(jump, PlaybackStop::Immediate);
    assert_eq!(scene.result(jump), PlaybackResult::Cancelled);
    assert_eq!(scene.result(fall), PlaybackResult::Cancelled);
    assert_eq!(scene.shown(jump), PlaybackContribution::None);
    near(scene.evaluate().y, 0.0);
}

#[test]
fn stop_lets_a_running_fade_finish() {
    let mut scene = Scene::new();
    let jump = scene.play(JUMP, 0.5);
    near(scene.evaluate().y, 0.25);

    scene.animator.stop_playback(jump, PlaybackStop::Immediate);
    near(scene.evaluate().y, 0.5);
    assert_eq!(scene.result(jump), PlaybackResult::Cancelled);
    assert_eq!(scene.shown(jump), PlaybackContribution::None);
    near(scene.evaluates(2).y, 1.0);
}

#[test]
fn stopping_a_follow_on_cancels_it_and_those_after_it() {
    let mut scene = Scene::new();
    let jump = scene.play(JUMP, 0.0);
    let land = scene.then(jump, LAND, 0.0);
    let fall = scene.then(land, FALL, 0.0);
    scene.evaluate();

    scene.animator.stop_playback(land, PlaybackStop::BlendOut);
    scene.evaluate();
    assert_eq!(scene.result(land), PlaybackResult::Cancelled);
    assert_eq!(scene.result(fall), PlaybackResult::Cancelled);
    assert_eq!(scene.result(jump), PlaybackResult::Active);

    near(scene.evaluates(4).y, 1.0);
    assert_eq!(scene.result(jump), PlaybackResult::Completed);
}

#[test]
fn stopping_a_queued_follow_on_keeps_what_it_follows() {
    let mut scene = Scene::new();
    let jump = scene.play(JUMP, 0.0);
    let land = scene.then(jump, LAND, 0.0);
    let fall = scene.then(land, FALL, 0.0);

    scene.animator.stop_playback(land, PlaybackStop::BlendOut);
    assert_eq!(scene.result(land), PlaybackResult::Cancelled);
    assert_eq!(scene.result(fall), PlaybackResult::Cancelled);
    assert_eq!(scene.result(jump), PlaybackResult::Active);
    near(scene.evaluate().y, 1.0);
}

#[test]
fn stop_after_a_playback_ended_keeps_its_result() {
    let mut scene = Scene::new();
    let jump = scene.play(JUMP, 0.0);
    scene.evaluates(4);
    assert_eq!(scene.result(jump), PlaybackResult::Completed);

    scene.animator.stop_playback(jump, PlaybackStop::BlendOut);
    scene.evaluate();
    assert_eq!(scene.result(jump), PlaybackResult::Completed);
    assert_eq!(scene.shown(jump), PlaybackContribution::None);
}

#[test]
fn releasing_an_owner_ends_what_it_played_and_a_later_play_works() {
    let mut scene = Scene::new();
    let owner = acacia_core::engine::playback_owner_from_raw(5);
    let jump = scene.animator.play_state_target(
        JUMP,
        PlayStateOptions {
            owner,
            ..PlayStateOptions::default()
        },
    );
    let fall = scene.then(jump, FALL, 0.0);
    scene.evaluate();

    scene.animator.release_owner(owner);
    assert_eq!(scene.animator.query_playback(jump), PlaybackStatus::UNKNOWN);
    assert_eq!(scene.animator.query_playback(fall), PlaybackStatus::UNKNOWN);

    near(scene.evaluate().y, 1.0);
    assert_eq!(scene.channels(), 0);
    near(scene.evaluates(6).y, 1.0);

    let land = scene.play(LAND, 0.0);
    near(scene.evaluate().y, 3.0);
    assert_eq!(scene.shown(land), PlaybackContribution::Active);
}

#[test]
fn releasing_an_owner_drops_its_queued_requests() {
    let mut scene = Scene::new();
    let owner = acacia_core::engine::playback_owner_from_raw(5);
    let jump = scene.animator.play_state_target(
        JUMP,
        PlayStateOptions {
            owner,
            ..PlayStateOptions::default()
        },
    );
    scene.animator.release_owner(owner);
    assert_eq!(scene.animator.query_playback(jump), PlaybackStatus::UNKNOWN);
    near(scene.evaluate().y, 0.0);
    assert_eq!(scene.channels(), 0);
}

#[test]
fn a_request_waits_through_the_first_graph_load() {
    let mut server = AssetServer::new();
    server.register_loader(AnimationClip3DLoader);
    let clips = scene_clips(&mut server);
    let graph = channel_graph(&clips, clips.len());
    let mut scene = Scene::with_graph(server, clips, graph);
    scene.animator = Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default());

    let jump = scene.play(JUMP, 0.0);
    let graph = Arc::clone(&scene.graph);
    scene.animator.sync_to_graph(&graph);
    near(scene.evaluate().y, 1.0);
    assert_eq!(scene.shown(jump), PlaybackContribution::Active);
}

#[test]
fn changing_the_graph_loses_what_played_on_it() {
    let mut scene = Scene::new();
    let jump = scene.play(JUMP, 0.0);
    let fall = scene.then(jump, FALL, 0.0);
    scene.evaluate();
    let queued = scene.play(LAND, 0.0);

    scene
        .animator
        .set_graph_handle(acacia_loader::Handle::new(AssetId::new()));
    for handle in [jump, fall, queued] {
        assert_eq!(scene.result(handle), PlaybackResult::TargetLost);
        assert_eq!(scene.shown(handle), PlaybackContribution::None);
    }
    assert_eq!(scene.channels(), 0);
}

#[test]
fn resetting_the_graph_state_loses_what_played_on_it() {
    let mut scene = Scene::new();
    let jump = scene.play(JUMP, 0.0);
    scene.evaluate();

    scene.animator.reset_graph_state();
    assert_eq!(scene.result(jump), PlaybackResult::TargetLost);
    assert_eq!(scene.shown(jump), PlaybackContribution::None);
    assert_eq!(scene.channels(), 0);
}

#[test]
fn a_reload_of_the_same_channel_keeps_what_plays() {
    let mut scene = Scene::new();
    let jump = scene.play(JUMP, 0.0);
    let fall = scene.then(jump, FALL, 0.0);
    scene.evaluate();

    let reloaded = Arc::new(channel_graph(&scene.clips, scene.clips.len()));
    scene.animator.sync_to_graph(&reloaded);
    scene.graph = reloaded;
    assert_eq!(scene.result(jump), PlaybackResult::Active);

    near(scene.evaluates(2).y, 1.0);
    near(scene.evaluate().y, 2.0);
    assert_eq!(scene.result(jump), PlaybackResult::Completed);
    assert_eq!(scene.shown(fall), PlaybackContribution::Active);
}

#[test]
fn a_reload_without_the_channel_loses_its_playbacks() {
    let mut scene = Scene::new();
    let jump = scene.play(JUMP, 0.0);
    let fall = scene.then(jump, FALL, 0.0);
    scene.evaluate();

    let reloaded = Arc::new(compile(vec![clip_node(1, scene.clips[0])], 1));
    scene.animator.sync_to_graph(&reloaded);
    assert_eq!(scene.result(jump), PlaybackResult::TargetLost);
    assert_eq!(scene.shown(jump), PlaybackContribution::None);
    assert_eq!(scene.result(fall), PlaybackResult::TargetLost);
    assert_eq!(scene.channels(), 0);
}

#[test]
fn a_reload_without_the_state_loses_its_playback_on_the_next_evaluation() {
    let mut scene = Scene::new();
    let land = scene.play(LAND, 0.0);
    scene.evaluate();

    let reloaded = Arc::new(channel_graph(&scene.clips, 3));
    scene.animator.sync_to_graph(&reloaded);
    scene.graph = reloaded;
    assert_eq!(scene.result(land), PlaybackResult::Active);

    scene.evaluate();
    assert_eq!(scene.result(land), PlaybackResult::TargetLost);
    assert_eq!(scene.shown(land), PlaybackContribution::None);
}

#[test]
fn entering_a_state_interrupts_what_played_on_its_nested_channel() {
    let mut server = AssetServer::new();
    server.register_loader(AnimationClip3DLoader);
    let clips = vec![
        ramp(&mut server, 1.0, LoopMode::Loop, 1.0),
        ramp(&mut server, 1.0, LoopMode::Loop, 2.0),
    ];
    let graph = compile(
        vec![
            clip_node(1, clips[0]),
            clip_node(2, clips[1]),
            AnimationNodeDescriptor::PlaybackChannel {
                id: AnimationNodeId(20),
                states: vec![state_descriptor("A", 1), state_descriptor("B", 2)],
            },
            AnimationNodeDescriptor::PlaybackChannel {
                id: AnimationNodeId(21),
                states: vec![state_descriptor("Nested", 20)],
            },
        ],
        21,
    );
    let mut scene = Scene::with_graph(server, clips, graph);
    let inner = StateTarget { channel: 20, state: 1 };
    let outer = StateTarget { channel: 21, state: 0 };
    let nested = scene.play(inner, 0.0);
    near(scene.evaluate().y, 2.0);
    assert_eq!(scene.shown(nested), PlaybackContribution::Active);

    scene.play(outer, 0.0);
    near(scene.evaluate().y, 1.0);
    assert_eq!(scene.result(nested), PlaybackResult::Interrupted);
    assert_eq!(scene.shown(nested), PlaybackContribution::None);
}

#[test]
fn seek_moves_the_state_shown_before_it_advances() {
    let mut scene = Scene::new();
    scene.evaluate();
    scene.animator.seek_state_target(IDLE, 0.5, AnimationSeekEvents::Silent);
    near(scene.evaluate().x, 0.5 + DT);
    assert_eq!(scene.channels(), 0);
    near(scene.evaluate().x, 0.5 + 2.0 * DT);
}

#[test]
fn seek_is_a_fraction_of_the_clip_and_stays_inside_it() {
    let mut scene = Scene::new();
    scene.play(FALL, 0.0);
    scene.evaluates(3);
    scene
        .animator
        .seek_state_target(FALL, -1.0, AnimationSeekEvents::Silent);
    near(scene.evaluate().x, DT);

    let mut scene = Scene::new();
    let jump = scene.play(JUMP, 0.0);
    scene.evaluate();
    scene.animator.seek_state_target(JUMP, 0.5, AnimationSeekEvents::Silent);
    near(scene.evaluate().x, 0.25 + DT);
    scene.animator.seek_state_target(JUMP, 7.0, AnimationSeekEvents::Silent);
    near(scene.evaluate().x, 0.5);
    assert_eq!(scene.result(jump), PlaybackResult::Completed);
}

#[test]
fn seek_on_a_state_not_shown_does_nothing() {
    let mut scene = Scene::new();
    scene.evaluate();
    scene.animator.seek_state_target(FALL, 0.5, AnimationSeekEvents::Silent);
    scene
        .animator
        .seek_state_target(MISSING, 0.5, AnimationSeekEvents::Silent);
    near(scene.evaluate().x, 2.0 * DT);
    assert_eq!(scene.channels(), 0);
}

#[test]
fn seek_during_a_fade_moves_its_target() {
    let mut scene = Scene::new();
    scene.play(FALL, 0.5);
    scene.evaluate();
    scene.animator.seek_state_target(FALL, 0.5, AnimationSeekEvents::Silent);
    let pose = scene.evaluate();
    // Idle has run two updates; Fall sits at the seek plus this update.
    near(pose.x, 2.0 * DT * 0.5 + (0.5 + DT) * 0.5);
}

#[test]
fn a_non_finite_seek_is_ignored() {
    let mut scene = Scene::new();
    scene
        .animator
        .seek_state_target(IDLE, f32::NAN, AnimationSeekEvents::Silent);
    assert_eq!(scene.channels(), 0);
    near(scene.evaluate().x, DT);
}

#[test]
fn seek_to_the_end_of_a_clip_starts_what_follows_it() {
    let mut scene = Scene::new();
    let jump = scene.play(JUMP, 0.0);
    let fall = scene.then(jump, FALL, 0.0);
    scene.evaluate();

    scene.animator.seek_state_target(JUMP, 1.0, AnimationSeekEvents::Silent);
    near(scene.evaluate().y, 2.0);
    assert_eq!(scene.result(jump), PlaybackResult::Completed);
    assert_eq!(scene.shown(fall), PlaybackContribution::Active);
}
