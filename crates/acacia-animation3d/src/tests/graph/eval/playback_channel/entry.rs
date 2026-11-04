use super::*;

const ONCE_CHANNEL: u32 = 4;

/// `wait` shows the rest pose, `play` a half-second clip once and `done` the
/// rest pose again.
fn once_after_wait() -> (Player, AssetId) {
    let mut server = clip_server();
    let play = ramp(&mut server, AssetId::NIL, 0.5, LoopMode::Once, 1.0);
    let graph = compile(
        Vec::new(),
        vec![
            AnimationNodeDescriptor::RestPose { id: node(1) },
            clip(2, play),
            AnimationNodeDescriptor::RestPose { id: node(3) },
            channel(
                ONCE_CHANNEL,
                vec![state("wait", 1), state("play", 2), state("done", 3)],
            ),
        ],
        ONCE_CHANNEL,
    );
    (Player::new(server, graph), play)
}

#[test]
fn a_once_state_entered_after_its_clip_length_plays_from_the_start() {
    let (mut player, play) = once_after_wait();
    player.steps(8);
    let played = player.play(ONCE_CHANNEL, 1, 0.0);
    player.then(ONCE_CHANNEL, played, 2);

    let entered = player.step();
    assert_eq!(player.current("wait"), 1);
    close(entered.translation.x, DT);
    close(player.cursor(play), DT);

    let mut playing = 1;
    while player.current("wait") == 1 {
        assert!(playing < 8, "the clip never ends");
        player.step();
        playing += 1;
    }
    assert_eq!(player.current("wait"), 2);
    assert_eq!(
        playing, 4,
        "the follow-on waits until its own 0.5 s have played"
    );
}

const RUN_CHANNEL: u32 = 3;

/// `idle` shows the rest pose; `run` shows a four-second loop at twice its
/// speed.
fn idle_and_run() -> (Player, AssetId, AnimationGraph) {
    let mut server = clip_server();
    let run = ramp(&mut server, AssetId::NIL, 4.0, LoopMode::Loop, 2.0);
    let parameters = vec![AnimationParameterDescriptor {
        id: AnimationParameterId(1),
        name: "speed".into(),
        default_value: AnimationParameterDefault::Float(2.0),
    }];
    let running = AnimationNodeDescriptor::Clip {
        id: node(2),
        clip: run.into(),
        speed_parameter: Some(AnimationParameterId(1)),
    };
    let alone = compile(parameters.clone(), vec![running.clone()], 2);
    let graph = compile(
        parameters,
        vec![
            AnimationNodeDescriptor::RestPose { id: node(1) },
            running,
            channel(RUN_CHANNEL, vec![state("idle", 1), state("run", 2)]),
        ],
        RUN_CHANNEL,
    );
    (Player::new(server, graph), run, alone)
}

#[test]
fn a_looping_state_restarts_on_each_entry() {
    let (mut player, run, alone) = idle_and_run();
    let first = player.first_frame(&alone).translation;
    close(first.x, DT * 2.0);

    player.steps(2);
    player.play(RUN_CHANNEL, 1, 0.0);
    assert_eq!(player.step().translation, first);
    close(player.cursor(run), DT * 2.0);
    player.steps(2);

    player.play(RUN_CHANNEL, 0, 0.0);
    player.steps(3);
    player.play(RUN_CHANNEL, 1, 0.0);
    assert_eq!(player.step().translation, first);
    close(player.cursor(run), DT * 2.0);
}

#[test]
fn an_inactive_state_is_not_sampled() {
    let (mut player, run, _) = idle_and_run();
    for _ in 0..3 {
        let frame = player.step();
        assert_eq!(player.cursor(run), 0.0);
        assert_eq!(frame.weight(run), None);
    }

    player.play(RUN_CHANNEL, 1, 0.0);
    player.steps(2);
    player.play(RUN_CHANNEL, 0, 0.0);
    player.step();
    assert_eq!(player.current("idle"), 0);
    let left = player.cursor(run);
    for _ in 0..3 {
        let frame = player.step();
        assert_eq!(player.cursor(run), left);
        assert_eq!(frame.weight(run), None);
    }
}

#[test]
fn a_clip_shared_by_two_states_keeps_running_across_entries() {
    let mut server = clip_server();
    let shared = ramp(&mut server, AssetId::NIL, 4.0, LoopMode::Loop, 1.0);
    let owned = ramp(&mut server, AssetId::NIL, 4.0, LoopMode::Loop, 3.0);
    let graph = compile(
        vec![AnimationParameterDescriptor {
            id: AnimationParameterId(1),
            name: "mix".into(),
            default_value: AnimationParameterDefault::Float(0.5),
        }],
        vec![
            clip(1, shared),
            clip(2, owned),
            AnimationNodeDescriptor::Blend {
                id: node(3),
                a: node(1),
                b: node(2),
                alpha_parameter: AnimationParameterId(1),
            },
            channel(4, vec![state("a", 1), state("b", 3)]),
        ],
        4,
    );
    let mut player = Player::new(server, graph);
    let mut frames = 0;
    let mut step = |player: &mut Player, count: usize| {
        for _ in 0..count {
            player.step();
            frames += 1;
            close(player.cursor(shared), frames as f32 * DT);
        }
    };

    step(&mut player, 3);
    assert_eq!(player.cursor(owned), 0.0);
    player.play(4, 1, 0.0);
    step(&mut player, 1);
    close(player.cursor(owned), DT);
    step(&mut player, 2);
    player.play(4, 0, 0.0);
    step(&mut player, 1);
    let left = player.cursor(owned);
    step(&mut player, 2);
    assert_eq!(player.cursor(owned), left);
    player.play(4, 1, 0.0);
    step(&mut player, 1);
    close(player.cursor(owned), DT);
}

#[test]
fn parameters_do_not_change_what_a_channel_shows() {
    let mut server = clip_server();
    let a = ramp(&mut server, AssetId::NIL, 4.0, LoopMode::Loop, 1.0);
    let b = ramp(&mut server, AssetId::NIL, 4.0, LoopMode::Loop, 3.0);
    let graph = compile(
        bools(&["go"]),
        vec![
            clip(1, a),
            clip(2, b),
            channel(3, vec![state("a", 1), state("b", 2)]),
        ],
        3,
    );
    let mut player = Player::new(server, graph);
    player.step();
    player.set("go", true);
    let frame = player.steps(4);
    assert_eq!(player.current("a"), 0);
    assert_eq!(player.cursor(b), 0.0);
    close(frame.translation.y, 1.0);
}
