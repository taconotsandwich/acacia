//! An Inertialize node softens what a channel cuts, and one a state owns starts
//! over when that state is entered.

use super::*;

/// Two loops at heights 1 and 3 on channel 3, shown directly or through an
/// Inertialize node that decays over four steps.
fn cutting(inertialized: bool) -> Player {
    let mut server = clip_server();
    let a = ramp(&mut server, AssetId::NIL, 4.0, LoopMode::Loop, 1.0);
    let b = ramp(&mut server, AssetId::NIL, 4.0, LoopMode::Loop, 3.0);
    let mut nodes = vec![
        clip(1, a),
        clip(2, b),
        channel(3, vec![state("a", 1), state("b", 2)]),
    ];
    let output = if inertialized {
        nodes.push(AnimationNodeDescriptor::Inertialize {
            id: node(4),
            input: node(3),
            duration: 4.0 * DT,
        });
        4
    } else {
        3
    };
    Player::new(server, compile(Vec::new(), nodes, output))
}

#[test]
fn a_cut_shows_at_once_without_an_inertialize_node() {
    let mut player = cutting(false);
    player.steps(4);
    player.play(3, 1, 0.0);
    close(player.step().translation.y, 3.0);
}

#[test]
fn an_inertialized_cut_leaves_from_the_pose_it_cut() {
    let mut player = cutting(true);
    close(player.steps(4).translation.y, 1.0);
    player.play(3, 1, 0.0);

    let mut shown = player.step().translation.y;
    assert_eq!(player.current("a"), 1, "the channel has already cut");
    assert!(shown < 1.5, "the cut frame stays by the old pose: {shown}");
    for _ in 0..3 {
        let next = player.step().translation.y;
        assert!(shown < next && next < 3.0, "{shown} then {next}");
        shown = next;
    }
    close(player.step().translation.y, 3.0);
}

#[test]
fn an_inertialize_a_state_owns_starts_over_when_the_state_is_entered() {
    let mut server = clip_server();
    let a = ramp(&mut server, AssetId::NIL, 4.0, LoopMode::Loop, 1.0);
    let b = ramp(&mut server, AssetId::NIL, 4.0, LoopMode::Loop, 3.0);
    let graph = compile(
        Vec::new(),
        vec![
            clip(1, a),
            AnimationNodeDescriptor::Inertialize {
                id: node(2),
                input: node(1),
                duration: 4.0 * DT,
            },
            clip(3, b),
            channel(4, vec![state("s", 2), state("t", 3)]),
        ],
        4,
    );
    let mut player = Player::new(server, graph);
    close(player.steps(8).translation.x, 1.0);
    player.play(4, 1, 0.0);
    player.steps(2);

    player.play(4, 0, 0.0);
    // The clip restarted a whole second back. A target kept from before the
    // state was left would read that as a jump to soften.
    let entered = player.step();
    close(entered.translation.x, DT);
    close(entered.translation.y, 1.0);
}
