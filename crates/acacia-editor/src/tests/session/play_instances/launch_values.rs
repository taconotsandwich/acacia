//! The launch values each game is given, and those it publishes for others.

use crate::play::PlayLaunchValue;

use super::*;

/// The values the game at `index` published, as the session holds them.
fn published(play: &Play, index: usize) -> Vec<(&str, &str)> {
    play.session
        .play_published_values(index)
        .iter()
        .map(|value| (value.key.as_str(), value.value.as_str()))
        .collect()
}

#[test]
fn each_game_is_given_its_own_launch_values() {
    let mut play = Play::with([
        Game::default(),
        Game {
            launch_values: vec![
                PlayLaunchValue::new("net.role", "server"),
                PlayLaunchValue::new("net.port", "0"),
            ],
            ..Game::default()
        },
    ]);

    play.enter().unwrap();

    assert_eq!(
        play.calls(),
        [entered(0, ""), entered(1, " net.port=0 net.role=server")]
    );
}

#[test]
fn the_newest_value_of_each_key_a_game_published_is_kept_until_play_ends() {
    let mut play = Play::with([
        Game {
            publishes: vec![PlayLaunchValue::new("net.address", "entering")],
            ..Game::default()
        },
        Game::looping(),
    ]);
    play.enter().unwrap();
    assert_eq!(published(&play, 0), [("net.address", "entering")]);
    assert_eq!(published(&play, 1), []);
    assert_eq!(published(&play, 2), []);

    play.change(0, |game| {
        game.publishes = vec![
            PlayLaunchValue::new("net.token", "first"),
            PlayLaunchValue::new("net.address", "stepping"),
            PlayLaunchValue::new("net.token", "second"),
        ];
    });
    play.change(1, |game| {
        game.publishes = vec![PlayLaunchValue::new("net.address", "looping")]
    });
    play.step().unwrap();
    play.step().unwrap();
    assert_eq!(
        published(&play, 0),
        [("net.address", "stepping"), ("net.token", "second")]
    );
    assert_eq!(published(&play, 1), [("net.address", "looping")]);

    play.end(1, End::Crashed).unwrap_err();
    assert_eq!(
        published(&play, 1),
        [("net.address", "looping")],
        "a game that ended is still one of Play"
    );
    play.session.exit_play_mode().unwrap();
    assert_eq!(published(&play, 0), []);
    assert_eq!(published(&play, 1), []);
}

#[test]
fn a_game_that_starts_over_published_nothing_yet() {
    let mut play = Play::with([
        Game {
            publishes: vec![PlayLaunchValue::new("net.address", "before")],
            ..Game::default()
        },
        Game::refusing("exit"),
    ]);
    play.enter().unwrap();
    play.session.exit_play_mode().unwrap_err();
    assert_eq!(published(&play, 0), [("net.address", "before")], "Play has not ended");

    play.change(1, |game| game.refuses.clear());
    play.session.exit_play_mode().unwrap();
    play.enter().unwrap();

    assert_eq!(published(&play, 0), []);
}

#[test]
fn a_published_value_reaches_neither_the_console_nor_a_log() {
    let mut play = Play::with([Game {
        publishes: vec![PlayLaunchValue::new("net.token", "hunter2")],
        launch_values: vec![PlayLaunchValue::new("net.password", "swordfish")],
        ..Game::default()
    }]);
    play.enter().unwrap();
    play.step().unwrap();
    assert_eq!(published(&play, 0), [("net.token", "hunter2")]);
    // The fake game's own list of calls spells what it was given, and this
    // empties it: whatever still shows the value is the editor's.
    assert_eq!(play.calls_to("enter"), [entered(0, " net.password=swordfish")]);

    let shown = format!("{:?}{:?}", play.session.snapshot(), play.session);

    assert!(!shown.contains("hunter2"), "a published value is shown");
    assert!(!shown.contains("swordfish"), "a given value is shown");
}
