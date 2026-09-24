//! A recorded evaluation reports each state machine that ran as the blob and
//! the sampled clips leave it.

use super::*;
use crate::debug::{AnimatorDebug3D, StateMachineDebug, TransitionDebug};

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

/// The node index of the machine whose first state is `first`.
fn machine_node(graph: &AnimationGraph, first: &str) -> u16 {
    let index = graph.nodes.iter().position(
        |node| matches!(node, GraphNode::StateMachine { states, .. } if states[0].name == first),
    );
    index.expect("state machine node") as u16
}

fn machines(debug: &AnimatorDebug3D) -> &[StateMachineDebug] {
    &debug.snapshot().expect("snapshot").state_machines
}

/// The sampled cursor of `clip` in `frame`.
fn sampled_cursor(frame: &Frame, clip: AssetId) -> Option<f32> {
    let range = frame.sampled.iter().find(|range| range.clip_id == clip);
    range.map(|range| range.cursor)
}

/// Two one-second loops: "go" blends `a` into `b` over half a second.
fn going() -> (Player, [AssetId; 2]) {
    let mut server = clip_server();
    let a = ramp(&mut server, AssetId::NIL, 1.0, LoopMode::Loop, 1.0);
    let b = ramp(&mut server, AssetId::NIL, 1.0, LoopMode::Loop, 2.0);
    let graph = compile(
        bools(&["go"]),
        vec![
            clip(1, a),
            clip(2, b),
            machine(
                3,
                vec![state("a", 1), state("b", 2)],
                vec![when(Some("a"), "b", 1, true, 0.5)],
            ),
        ],
        3,
    );
    (Player::new(server, graph), [a, b])
}

#[test]
fn a_settled_machine_counts_passes_in_its_normalized_time() {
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
        machines(&debug),
        [StateMachineDebug {
            node: machine_node(&player.graph, "a"),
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
    let node = machine_node(&player.graph, "a");
    let offset = machine_offset(&player.graph, "a");
    record(&mut player, &mut debug);
    player.set("go", true);
    for progress in [0.25, 0.5, 0.75] {
        let frame = record(&mut player, &mut debug);
        let blob = &player.instance.state;
        let field = |field| read_u16(blob, offset + field);
        let elapsed = read_f32(blob, offset + STATE_MACHINE_ELAPSED_OFFSET);
        let duration = read_f32(blob, offset + STATE_MACHINE_DURATION_OFFSET);
        assert_eq!(elapsed / duration, progress);
        assert_eq!(
            (
                field(STATE_MACHINE_PREVIOUS_OFFSET),
                field(STATE_MACHINE_TARGET_OFFSET),
                field(STATE_MACHINE_ACTIVE_TRANSITION_OFFSET)
            ),
            (0, 1, 0)
        );
        // One-second clips: normalized times are the cursors.
        let (from, to) = (player.cursor(a), player.cursor(b));
        assert_eq!(
            (sampled_cursor(&frame, a), sampled_cursor(&frame, b)),
            (Some(from), Some(to))
        );
        assert_eq!(
            machines(&debug),
            [StateMachineDebug {
                node,
                state: field(STATE_MACHINE_PREVIOUS_OFFSET),
                normalized_time: Some(from),
                transition: Some(TransitionDebug {
                    index: field(STATE_MACHINE_ACTIVE_TRANSITION_OFFSET),
                    target: field(STATE_MACHINE_TARGET_OFFSET),
                    target_normalized_time: Some(to),
                    progress,
                    frozen: false,
                }),
            }]
        );
    }
    // The evaluation that completes the blend leaves the machine on `b`.
    record(&mut player, &mut debug);
    assert_eq!(player.current("a"), 1);
    assert_eq!(player.cursor(b), 4.0 * DT);
    assert_eq!(
        machines(&debug),
        [StateMachineDebug {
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
    let interruptible =
        |transition: AnimationTransitionDescriptor, priority| AnimationTransitionDescriptor {
            priority,
            interruptible: true,
            ..transition
        };
    let graph = compile(
        bools(&["to_b", "to_c"]),
        vec![
            clip(1, clips[0]),
            clip(2, clips[1]),
            clip(3, clips[2]),
            machine(
                4,
                vec![state("a", 1), state("b", 2), state("c", 3)],
                vec![
                    interruptible(when(Some("a"), "b", 1, true, 1.0), 0),
                    interruptible(when(None, "c", 2, true, 1.0), 1),
                ],
            ),
        ],
        4,
    );
    let mut player = Player::new(server, graph);
    let mut debug = AnimatorDebug3D::default();
    let node = machine_node(&player.graph, "a");
    record(&mut player, &mut debug);
    player.set("to_b", true);
    for _ in 0..3 {
        record(&mut player, &mut debug);
    }
    player.set("to_c", true);
    for step in [1.0, 2.0] {
        let frame = record(&mut player, &mut debug);
        assert!(player.frozen("a").is_some());
        // Only `c` runs: the frozen pose stands in for `b`.
        assert_eq!(sampled_cursor(&frame, clips[1]), None);
        assert_eq!(player.cursor(clips[2]), step * DT);
        assert_eq!(
            machines(&debug),
            [StateMachineDebug {
                node,
                state: 1,
                normalized_time: None,
                transition: Some(TransitionDebug {
                    index: 1,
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
fn a_nested_machine_has_an_entry_only_while_its_state_runs() {
    let mut server = clip_server();
    let first = ramp(&mut server, AssetId::NIL, 4.0, LoopMode::Loop, 5.0);
    let second = ramp(&mut server, AssetId::NIL, 4.0, LoopMode::Loop, 6.0);
    let other = ramp(&mut server, AssetId::NIL, 4.0, LoopMode::Loop, 7.0);
    let graph = compile(
        bools(&["out"]),
        vec![
            clip(1, first),
            clip(2, second),
            machine(3, vec![state("i1", 1), state("i2", 2)], Vec::new()),
            clip(4, other),
            machine(
                5,
                vec![state("s", 3), state("t", 4)],
                vec![
                    when(Some("s"), "t", 1, true, 0.0),
                    when(Some("t"), "s", 1, false, 0.0),
                ],
            ),
        ],
        5,
    );
    let mut player = Player::new(server, graph);
    let mut debug = AnimatorDebug3D::default();
    let outer = machine_node(&player.graph, "s");
    let inner = machine_node(&player.graph, "i1");
    // The inner machine records first, as it runs inside the outer one.
    assert!(outer < inner);
    let nodes = |debug: &AnimatorDebug3D| -> Vec<u16> {
        machines(debug).iter().map(|machine| machine.node).collect()
    };
    for _ in 0..2 {
        record(&mut player, &mut debug);
        assert_eq!(nodes(&debug), [outer, inner]);
    }
    // The evaluation leaving `s` still ran it.
    player.set("out", true);
    record(&mut player, &mut debug);
    assert_eq!(nodes(&debug), [outer, inner]);
    assert_eq!(machines(&debug)[0].state, 1);
    record(&mut player, &mut debug);
    assert_eq!(nodes(&debug), [outer]);
    // Entering `s` again restarts the inner machine.
    player.set("out", false);
    record(&mut player, &mut debug);
    assert_eq!(
        machines(&debug)[1],
        StateMachineDebug {
            node: inner,
            state: 0,
            normalized_time: Some(DT / 4.0),
            transition: None,
        }
    );
}
