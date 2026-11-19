use super::*;

#[test]
fn entering_a_state_restarts_its_nested_channel() {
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
    player.steps(2);
    player.play(3, 1, 0.0);
    player.steps(2);
    assert_eq!(player.current("i1"), 1);
    player.play(5, 1, 0.0);
    player.steps(3);
    assert_eq!(player.current("s"), 1);

    player.play(5, 0, 0.0);
    let entered = player.step();
    assert_eq!(player.current("s"), 0);
    assert_eq!(player.current("i1"), 0);
    close(player.cursor(first), DT);
    assert_eq!(player.cursor(second), 0.0);
    close(entered.translation.x, DT);
    close(entered.translation.y, 5.0);
}
