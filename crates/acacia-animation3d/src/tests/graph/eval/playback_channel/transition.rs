use super::*;

/// Four-second loops, one per state, each at its own height.
fn loops<const N: usize>(server: &mut AssetServer) -> [AssetId; N] {
    std::array::from_fn(|index| {
        ramp(
            server,
            AssetId::NIL,
            4.0,
            LoopMode::Loop,
            (index + 1) as f32,
        )
    })
}

/// `a` blends into `b` over half a second after four steps.
fn blending() -> (Player, [AssetId; 2]) {
    let mut server = clip_server();
    let [a, b] = loops(&mut server);
    let graph = compile(
        Vec::new(),
        vec![
            clip(1, a),
            clip(2, b),
            channel(3, vec![state("a", 1), state("b", 2)]),
        ],
        3,
    );
    let mut player = Player::new(server, graph);
    player.steps(4);
    player.play(3, 1, 0.5);
    (player, [a, b])
}

#[test]
fn a_blended_transition_starts_its_target_from_zero() {
    let (mut player, [_, b]) = blending();
    let started = player.step();
    close(player.cursor(b), DT);
    // A quarter of the way from `a` at 0.625 s to `b` at its first frame.
    close(started.translation.x, 0.5);
    close(started.translation.y, 1.25);
}

#[test]
fn a_blended_transition_runs_its_source_until_it_completes() {
    let (mut player, [a, _]) = blending();
    for frame in 5..=8 {
        player.step();
        close(player.cursor(a), frame as f32 * DT);
    }
    assert_eq!(player.current("a"), 1);
    player.steps(2);
    close(player.cursor(a), 8.0 * DT);
}

const INTERRUPTED_CHANNEL: u32 = 5;

/// `a` blends into `b` for three steps; a one-second blend into `c` then
/// interrupts it.
fn interrupting() -> (Player, [AssetId; 4]) {
    let mut server = clip_server();
    let clips = loops(&mut server);
    let graph = compile(
        Vec::new(),
        vec![
            clip(1, clips[0]),
            clip(2, clips[1]),
            clip(3, clips[2]),
            clip(4, clips[3]),
            channel(
                INTERRUPTED_CHANNEL,
                vec![state("a", 1), state("b", 2), state("c", 3), state("d", 4)],
            ),
        ],
        INTERRUPTED_CHANNEL,
    );
    let mut player = Player::new(server, graph);
    player.steps(2);
    player.play(INTERRUPTED_CHANNEL, 1, 1.0);
    let blending = player.steps(3);
    close(blending.translation.y, 1.375);
    player.play(INTERRUPTED_CHANNEL, 2, 1.0);
    (player, clips)
}

#[test]
fn an_interruption_restarts_its_target() {
    let (mut player, [.., c, _]) = interrupting();
    let interrupted = player.step();
    close(player.cursor(c), DT);
    // An eighth of the way from the frozen blend to `c` at its first frame.
    close(interrupted.translation.y, 1.375 + (3.0 - 1.375) * 0.125);
}

#[test]
fn a_frozen_blend_samples_no_clips_and_stops_its_states() {
    let (mut player, [a, b, c, _]) = interrupting();
    let interrupted = player.step();
    assert_eq!(interrupted.weight(a), None);
    assert_eq!(interrupted.weight(b), None);
    close(interrupted.weight(c).expect("target samples"), 0.125);
    let [left_a, left_b] = [a, b].map(|clip| player.cursor(clip));
    let frame = player.step();
    assert_eq!(frame.weight(b), None);
    assert_eq!([a, b].map(|clip| player.cursor(clip)), [left_a, left_b]);
}

#[test]
fn a_second_interruption_starts_from_the_pose_shown() {
    let (mut player, _) = interrupting();
    player.step();
    let shown = player.step().translation.y;
    player.play(INTERRUPTED_CHANNEL, 3, 1.0);
    let jumped = player.step();
    let from = player.frozen("a").expect("frozen pose").transforms[0].translation;
    close(from.y, shown);
    close(jumped.translation.y, shown + (4.0 - shown) * 0.125);
}

/// One looping state, played again after four steps.
fn again(duration: f32) -> (Player, AssetId) {
    let mut server = clip_server();
    let [a] = loops(&mut server);
    let graph = compile(
        Vec::new(),
        vec![clip(1, a), channel(2, vec![state("a", 1)])],
        2,
    );
    let mut player = Player::new(server, graph);
    player.steps(4);
    player.play(2, 0, duration);
    (player, a)
}

#[test]
fn an_instant_self_transition_restarts_its_state() {
    let (mut player, a) = again(0.0);
    let restarted = player.step();
    close(player.cursor(a), DT);
    close(restarted.translation.x, DT);
    close(player.step().translation.x, 2.0 * DT);
}

#[test]
fn a_blended_self_transition_restarts_from_the_pose_it_leaves() {
    let (mut player, a) = again(0.5);
    let restarted = player.step();
    close(player.cursor(a), DT);
    // A quarter of the way from the pose left at 0.625 s to the first frame.
    close(restarted.translation.x, 0.625 + (DT - 0.625) * 0.25);
    for frame in 2..=4 {
        let shown = player.step();
        let alpha = frame as f32 * 0.25;
        close(
            shown.translation.x,
            0.625 + (frame as f32 * DT - 0.625) * alpha,
        );
    }
    assert!(player.frozen("a").is_none());
    close(player.step().translation.x, 5.0 * DT);
}
