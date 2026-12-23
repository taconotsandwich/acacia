//! What the games of Play say, as the console shows it: each entry names its
//! game, and the last lines of one that ends are there with its end.

use super::*;

/// What the console says of the games, as the game's name, the source and the
/// message.
fn heard(play: &Play) -> Vec<(String, String, String)> {
    play.session
        .snapshot()
        .console_entries
        .iter()
        .filter_map(|entry| Some((entry.instance.clone()?, entry.source.clone(), entry.message.clone())))
        .collect()
}

/// `game` with frames the Game View can show, so the editor has nothing of its
/// own to say about it.
fn drawing(game: Game) -> Game {
    Game { presents: true, ..game }
}

fn line(game: &str, source: &str, message: &str) -> (String, String, String) {
    (game.to_owned(), source.to_owned(), message.to_owned())
}

#[test]
fn the_console_names_the_game_of_each_log_and_stderr_line() {
    let mut play = Play::running([Game::presenting(), drawing(Game::looping())]);
    play.change(0, |game| {
        game.logs = vec![PlayLog::info("ready")];
        game.stderr = vec!["first", "second"];
    });
    play.change(1, |game| {
        game.logs = vec![PlayLog::info("ready")];
        game.stderr = vec!["first"];
    });

    play.step().unwrap();
    play.step().unwrap();

    assert_eq!(
        heard(&play),
        [
            line("client", "play", "ready"),
            line("client", "stderr", "first"),
            line("client", "stderr", "second"),
            line("server", "play", "ready"),
            line("server", "stderr", "first"),
        ]
    );
}

#[test]
fn a_line_on_stderr_does_not_pause_play() {
    let mut play = Play::running([drawing(Game::looping())]);
    play.session.set_console_error_pause_enabled(true);
    play.change(0, |game| game.stderr = vec!["error: nobody knows how bad this is"]);

    play.step().unwrap();

    assert_eq!(heard(&play).len(), 1);
    assert_eq!(play.session.play_session_state(), Playing);
}

#[test]
fn what_the_games_said_is_in_the_console_when_one_of_them_does_not_start() {
    let mut play = Play::with([
        Game {
            logs: vec![PlayLog::info("entered")],
            ..Game::presenting()
        },
        Game {
            stderr: vec!["entering", "no such level"],
            ..drawing(Game::refusing("enter"))
        },
        Game {
            stderr: vec!["never started"],
            ..Game::presenting()
        },
    ]);

    play.enter().unwrap_err();

    assert_eq!(
        heard(&play),
        [
            line("client", "play", "entered"),
            line("server", "stderr", "entering"),
            line("server", "stderr", "no such level"),
        ]
    );
}

#[test]
fn the_last_lines_of_a_game_that_dies_in_a_step_are_in_the_console() {
    let mut play = Play::running([Game::presenting(), drawing(Game::looping())]);
    play.change(1, |game| game.stderr = vec!["the last line"]);

    assert_eq!(blamed(play.end(1, End::Crashed)), ["server"]);
    assert_eq!(heard(&play), [line("server", "stderr", "the last line")]);

    play.change(0, |game| game.stderr = vec!["the very last line"]);
    assert_eq!(blamed(play.end(0, End::Crashed)), ["client"]);

    assert_eq!(
        heard(&play),
        [
            line("server", "stderr", "the last line"),
            line("client", "stderr", "the very last line"),
        ]
    );
}

#[test]
fn what_a_game_writes_as_its_loop_does_not_start_is_in_the_console() {
    let mut play = Play::running([Game::presenting(), drawing(Game::looping())]);
    play.change(1, |game| {
        game.stderr = vec!["no loop"];
        game.refuses = vec!["set_run_mode"];
    });

    assert_eq!(blamed(play.step()), ["server"]);

    assert_eq!(heard(&play), [line("server", "stderr", "no loop")]);
}

#[test]
fn what_a_game_writes_as_it_stops_is_in_the_console() {
    let mut play = Play::running([Game::presenting(), Game::presenting()]);
    play.change(0, |game| game.stderr = vec!["the client stops"]);
    play.change(1, |game| game.stderr = vec!["the server stops"]);

    play.session.exit_play_mode().unwrap();

    assert_eq!(
        heard(&play),
        [
            line("client", "stderr", "the client stops"),
            line("server", "stderr", "the server stops"),
        ]
    );
}

#[test]
fn what_a_game_writes_in_a_script_reload_is_in_the_console() {
    let mut play = Play::running([drawing(Game::scripted(ScriptReloadMode::Full))]);
    play.change(0, |game| game.stderr = vec!["the old process stops"]);

    play.session.reload_active_play_scripts().unwrap();

    assert_eq!(heard(&play), [line("client", "stderr", "the old process stops")]);
}
