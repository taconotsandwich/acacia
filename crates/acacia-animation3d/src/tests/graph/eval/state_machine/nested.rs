use super::*;

#[test]
fn entering_a_state_restarts_its_nested_machine() {
    let mut server = clip_server();
    let first = ramp(&mut server, AssetId::NIL, 4.0, LoopMode::Loop, 5.0);
    let second = ramp(&mut server, AssetId::NIL, 4.0, LoopMode::Loop, 6.0);
    let other = ramp(&mut server, AssetId::NIL, 4.0, LoopMode::Loop, 7.0);
    let graph = compile(
        bools(&["inner", "out"]),
        vec![
            clip(1, first),
            clip(2, second),
            machine(
                3,
                vec![state("i1", 1), state("i2", 2)],
                vec![when(Some("i1"), "i2", 1, true, 0.0)],
            ),
            clip(4, other),
            machine(
                5,
                vec![state("s", 3), state("t", 4)],
                vec![
                    when(Some("s"), "t", 2, true, 0.0),
                    when(Some("t"), "s", 2, false, 0.0),
                ],
            ),
        ],
        5,
    );
    let mut player = Player::new(server, graph);
    player.steps(2);
    player.set("inner", true);
    player.steps(2);
    assert_eq!(player.current("i1"), 1);
    player.set("out", true);
    player.steps(3);
    assert_eq!(player.current("s"), 1);

    player.set("inner", false);
    player.set("out", false);
    let entered = player.step();
    assert_eq!(player.current("s"), 0);
    assert_eq!(player.current("i1"), 0);
    close(player.cursor(first), DT);
    assert_eq!(player.cursor(second), 0.0);
    close(entered.translation.x, DT);
    close(entered.translation.y, 5.0);
}
