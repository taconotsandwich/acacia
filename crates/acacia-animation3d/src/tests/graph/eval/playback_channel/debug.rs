//! A recorded evaluation reports each playback channel that ran as the blob and
//! the sampled clips leave it.

use super::*;
use crate::debug::{AnimatorDebug3D, PlaybackChannelDebug, TransitionDebug};

/// [`Player::step`], recording the evaluation into `debug`.
fn record(player: &mut Player, debug: &mut AnimatorDebug3D) -> Frame {
    let mut ctx = make_ctx(&player.skeleton);
    ctx.delta_time = DT;
    ctx.asset_server = Some(&player.server);
    let mut arena = PoseArena::new(player.graph.max_concurrent_poses, 1);
    let result = evaluate_recorded_with_instance(
        &player.graph.nodes,
        &mut player.instance,
        &player.params,
        &mut arena,
        &ctx,
        Some(debug),
    );
    let slot = result.output_slot.expect("graph output");
    Frame {
        translation: arena.slot(slot).transforms[0].translation,
        sampled: result.sampled_clips,
    }
}

/// The node index of the channel whose first state is `first`.
fn channel_node(graph: &AnimationGraph, first: &str) -> u16 {
    let index = graph.nodes.iter().position(
        |node| matches!(node, GraphNode::PlaybackChannel { states, .. } if states[0].name == first),
    );
    index.expect("playback channel node") as u16
}

fn channels(debug: &AnimatorDebug3D) -> &[PlaybackChannelDebug] {
    &debug.snapshot().expect("snapshot").playback_channels
}

/// The sampled cursor of `clip` in `frame`.
fn sampled_cursor(frame: &Frame, clip: AssetId) -> Option<f32> {
    let range = frame.sampled.iter().find(|range| range.clip_id == clip);
    range.map(|range| range.cursor)
}

/// Two one-second loops on channel 3.
fn going() -> (Player, [AssetId; 2]) {
    let mut server = clip_server();
    let a = ramp(&mut server, AssetId::NIL, 1.0, LoopMode::Loop, 1.0);
    let b = ramp(&mut server, AssetId::NIL, 1.0, LoopMode::Loop, 2.0);
    let graph = compile(
        Vec::new(),
        vec![
            clip(1, a),
            clip(2, b),
            channel(3, vec![state("a", 1), state("b", 2)]),
        ],
        3,
    );
    (Player::new(server, graph), [a, b])
}

#[test]
fn a_settled_channel_counts_passes_in_its_normalized_time() {
    let (mut player, [a, _]) = going();
    let mut debug = AnimatorDebug3D::default();
    let frame = (0..10)
        .map(|_| record(&mut player, &mut debug))
        .last()
        .unwrap();
    // Ten steps into a one-second loop: a quarter into its second pass.
    assert_eq!(player.cursor(a), 1.25);
    assert_eq!(sampled_cursor(&frame, a), Some(1.25));
    assert_eq!(
        channels(&debug),
        [PlaybackChannelDebug {
            node: channel_node(&player.graph, "a"),
            state: 0,
            normalized_time: Some(1.25),
            transition: None,
        }]
    );
}

#[test]
fn a_running_transition_reports_what_the_blob_holds() {
    let (mut player, [a, b]) = going();
    let mut debug = AnimatorDebug3D::default();
    let node = channel_node(&player.graph, "a");
    let offset = channel_offset(&player.graph, "a");
    record(&mut player, &mut debug);
    player.play(3, 1, 0.5);
    for progress in [0.25, 0.5, 0.75] {
        let frame = record(&mut player, &mut debug);
        let blob = &player.instance.state;
        let field = |field| read_u16(blob, offset + field);
        let elapsed = read_f32(blob, offset + PLAYBACK_CHANNEL_ELAPSED_OFFSET);
        let duration = read_f32(blob, offset + PLAYBACK_CHANNEL_DURATION_OFFSET);
        assert_eq!(elapsed / duration, progress);
        assert_eq!(
            (
                field(PLAYBACK_CHANNEL_PREVIOUS_OFFSET),
                field(PLAYBACK_CHANNEL_TARGET_OFFSET)
            ),
            (0, 1)
        );
        // One-second clips: normalized times are the cursors.
        let (from, to) = (player.cursor(a), player.cursor(b));
        assert_eq!(
            (sampled_cursor(&frame, a), sampled_cursor(&frame, b)),
            (Some(from), Some(to))
        );
        assert_eq!(
            channels(&debug),
            [PlaybackChannelDebug {
                node,
                state: field(PLAYBACK_CHANNEL_PREVIOUS_OFFSET),
                normalized_time: Some(from),
                transition: Some(TransitionDebug {
                    target: field(PLAYBACK_CHANNEL_TARGET_OFFSET),
                    target_normalized_time: Some(to),
                    progress,
                    frozen: false,
                }),
            }]
        );
    }
    // The evaluation that completes the blend leaves the channel on `b`.
    record(&mut player, &mut debug);
    assert_eq!(player.current("a"), 1);
    assert_eq!(player.cursor(b), 4.0 * DT);
    assert_eq!(
        channels(&debug),
        [PlaybackChannelDebug {
            node,
            state: 1,
            normalized_time: Some(4.0 * DT),
            transition: None,
        }]
    );
}

#[test]
fn an_interrupted_transition_blends_from_a_frozen_state_without_a_time() {
    let mut server = clip_server();
    let clips =
        [1.0, 2.0, 3.0].map(|height| ramp(&mut server, AssetId::NIL, 1.0, LoopMode::Loop, height));
    let graph = compile(
        Vec::new(),
        vec![
            clip(1, clips[0]),
            clip(2, clips[1]),
            clip(3, clips[2]),
            channel(4, vec![state("a", 1), state("b", 2), state("c", 3)]),
        ],
        4,
    );
    let mut player = Player::new(server, graph);
    let mut debug = AnimatorDebug3D::default();
    let node = channel_node(&player.graph, "a");
    record(&mut player, &mut debug);
    player.play(4, 1, 1.0);
    for _ in 0..3 {
        record(&mut player, &mut debug);
    }
    player.play(4, 2, 1.0);
    for step in [1.0, 2.0] {
        let frame = record(&mut player, &mut debug);
        assert!(player.frozen("a").is_some());
        // Only `c` runs: the frozen pose stands in for `b`.
        assert_eq!(sampled_cursor(&frame, clips[1]), None);
        assert_eq!(player.cursor(clips[2]), step * DT);
        assert_eq!(
            channels(&debug),
            [PlaybackChannelDebug {
                node,
                state: 1,
                normalized_time: None,
                transition: Some(TransitionDebug {
                    target: 2,
                    target_normalized_time: Some(step * DT),
                    progress: step * DT,
                    frozen: true,
                }),
            }]
        );
    }
}

#[test]
fn a_nested_channel_has_an_entry_only_while_its_state_runs() {
    let mut server = clip_server();
    let first = ramp(&mut server, AssetId::NIL, 4.0, LoopMode::Loop, 5.0);
    let second = ramp(&mut server, AssetId::NIL, 4.0, LoopMode::Loop, 6.0);
    let other = ramp(&mut server, AssetId::NIL, 4.0, LoopMode::Loop, 7.0);
    let graph = compile(
        Vec::new(),
        vec![
            clip(1, first),
            clip(2, second),
            channel(3, vec![state("i1", 1), state("i2", 2)]),
            clip(4, other),
            channel(5, vec![state("s", 3), state("t", 4)]),
        ],
        5,
    );
    let mut player = Player::new(server, graph);
    let mut debug = AnimatorDebug3D::default();
    let outer = channel_node(&player.graph, "s");
    let inner = channel_node(&player.graph, "i1");
    // The outer channel precedes the nodes its states own.
    assert!(outer < inner);
    let nodes = |debug: &AnimatorDebug3D| -> Vec<u16> {
        channels(debug).iter().map(|channel| channel.node).collect()
    };
    for _ in 0..2 {
        record(&mut player, &mut debug);
        assert_eq!(nodes(&debug), [outer, inner]);
    }
    // The evaluation leaving `s` still ran it.
    player.play(5, 1, 0.0);
    record(&mut player, &mut debug);
    assert_eq!(nodes(&debug), [outer, inner]);
    assert_eq!(channels(&debug)[0].state, 1);
    record(&mut player, &mut debug);
    assert_eq!(nodes(&debug), [outer]);
    // Entering `s` again restarts the inner channel.
    player.play(5, 0, 0.0);
    record(&mut player, &mut debug);
    assert_eq!(
        channels(&debug)[1],
        PlaybackChannelDebug {
            node: inner,
            state: 0,
            normalized_time: Some(DT / 4.0),
            transition: None,
        }
    );
}
