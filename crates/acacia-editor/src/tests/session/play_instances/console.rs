//! What the games of Play say, as the console shows it: each entry names its
//! game, and the last lines of one that ends are there with its end. Once Play
//! has more than one game, the console tells them apart and can show one alone.

use crate::play::PlayLogLevel;
use crate::presentation::activity::{LogGame, LogOptions};
use crate::session::EditorSession;
use crate::state::ConsoleEntry;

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
    assert_eq!(told_apart(&play), Some((names(["client", "server"]), LogGame::All)));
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

/// The rows of the Console, as the game each names and its text.
fn rows(play: &Play) -> Vec<(String, String)> {
    let rows = play.session.snapshot().log_panel.rows;
    rows.iter().map(|row| (row.game.clone(), row.summary.clone())).collect()
}

fn row(game: &str, text: &str) -> (String, String) {
    (game.to_owned(), text.to_owned())
}

fn names<const N: usize>(names: [&str; N]) -> Vec<String> {
    names.map(str::to_owned).into()
}

fn named(name: &str) -> LogGame {
    LogGame::Named(name.to_owned())
}

/// The games the Console tells apart, and whose entries it shows.
fn told_apart(play: &Play) -> Option<(Vec<String>, LogGame)> {
    let games = play.session.snapshot().log_panel.games?;
    Some((games.names, games.shown))
}

/// Have the game at `index` say `text` in the step this makes.
fn say(play: &mut Play, index: usize, text: &str) {
    play.change(index, |game| game.logs = vec![PlayLog::info(text)]);
    play.step().unwrap();
}

fn editor_says(play: &mut Play, text: &str) {
    play.session.push_console_entry(ConsoleEntry::info(text, "test"));
}

/// Play of `games` with an empty Console.
fn quiet<const N: usize>(games: [Game; N]) -> Play {
    let mut play = Play::running(games);
    play.session.clear_console();
    play
}

fn three_games() -> Play {
    quiet([Game::presenting(), Game::presenting(), Game::presenting()])
}

#[test]
fn the_console_names_no_game_while_play_has_one_alone() {
    let mut play = quiet([Game::presenting()]);
    play.session.log_view_mut().show_game(LogGame::Editor);
    editor_says(&mut play, "saved");

    say(&mut play, 0, "ready");

    assert_eq!(told_apart(&play), None);
    assert_eq!(rows(&play), [row("", "saved"), row("", "ready")]);
}

#[test]
fn the_console_names_the_game_of_each_line_once_play_has_had_several() {
    let mut play = three_games();
    assert_eq!(told_apart(&play), Some((Vec::new(), LogGame::All)));
    editor_says(&mut play, "saved");

    say(&mut play, 1, "listening");
    say(&mut play, 0, "ready");

    let told = Some((names(["server", "client"]), LogGame::All));
    let lines = [row("", "saved"), row("server", "listening"), row("client", "ready")];
    assert_eq!(told_apart(&play), told);
    assert_eq!(rows(&play), lines);
    play.session.log_view_mut().select(1);
    assert_eq!(play.session.snapshot().log_panel.selected.unwrap().game, "server");

    play.session.exit_play_mode().unwrap();
    assert_eq!(told_apart(&play), told);
    assert_eq!(rows(&play), lines);
}

#[test]
fn the_console_shows_the_editor_or_one_game_alone() {
    let mut play = three_games();
    editor_says(&mut play, "saved");
    say(&mut play, 0, "ready");
    say(&mut play, 1, "listening");

    for (game, lines) in [
        (LogGame::Editor, vec![row("", "saved")]),
        (named("server"), vec![row("server", "listening")]),
        (named("client"), vec![row("client", "ready")]),
        (
            LogGame::All,
            vec![row("", "saved"), row("client", "ready"), row("server", "listening")],
        ),
    ] {
        play.session.log_view_mut().show_game(game.clone());
        assert_eq!(told_apart(&play), Some((names(["client", "server"]), game)));
        assert_eq!(rows(&play), lines);
    }
}

#[test]
fn the_shown_game_works_together_with_the_levels_and_with_collapse() {
    let mut play = three_games();
    for index in [0, 1] {
        play.change(index, |game| {
            game.logs = vec![
                PlayLog::info("ready"),
                PlayLog::info("ready"),
                PlayLog::new(PlayLogLevel::Error, "lost", "net"),
            ];
        });
    }
    play.step().unwrap();
    let collapsed = LogOptions {
        collapse_duplicates: true,
        ..LogOptions::default()
    };

    play.session.log_view_mut().set_options(collapsed);
    assert_eq!(
        rows(&play),
        [
            row("client", "ready"),
            row("client", "lost"),
            row("server", "ready"),
            row("server", "lost"),
        ],
        "a line repeats only what the same game said"
    );
    play.session.log_view_mut().show_game(named("server"));
    assert_eq!(rows(&play), [row("server", "ready"), row("server", "lost")]);

    play.session.log_view_mut().set_options(LogOptions {
        show_info: false,
        ..LogOptions::default()
    });
    assert_eq!(rows(&play), [row("server", "lost")]);
    play.session.log_view_mut().show_game(LogGame::All);
    assert_eq!(rows(&play), [row("client", "lost"), row("server", "lost")]);
}

#[test]
fn a_cleared_console_still_shows_the_chosen_game_of_the_running_play() {
    let mut play = three_games();
    say(&mut play, 0, "ready");
    say(&mut play, 1, "listening");
    play.session.log_view_mut().show_game(named("server"));

    play.session.clear_console();
    assert_eq!(told_apart(&play), Some((names(["server"]), named("server"))));
    assert_eq!(rows(&play), []);

    say(&mut play, 0, "still ready");
    say(&mut play, 1, "still listening");
    assert_eq!(told_apart(&play), Some((names(["client", "server"]), named("server"))));
    assert_eq!(rows(&play), [row("server", "still listening")]);
}

#[test]
fn a_console_cleared_after_play_tells_no_games_apart_until_play_has_several_again() {
    let mut play = three_games();
    say(&mut play, 1, "listening");
    play.session.log_view_mut().show_game(named("server"));
    play.session.exit_play_mode().unwrap();

    play.session.clear_console();
    editor_says(&mut play, "saved");
    assert_eq!(told_apart(&play), None);
    assert_eq!(rows(&play), [row("", "saved")]);

    play.enter().unwrap();
    assert_eq!(told_apart(&play), Some((names(["server"]), named("server"))));
    assert_eq!(rows(&play), []);
}

#[test]
fn a_chosen_game_without_an_entry_waits_for_the_play_that_starts_it_again() {
    let mut play = three_games();
    say(&mut play, 0, "ready");
    play.session.log_view_mut().show_game(named("bot"));
    assert_eq!(told_apart(&play), Some((names(["client", "bot"]), named("bot"))));

    play.session.exit_play_mode().unwrap();
    assert_eq!(told_apart(&play), Some((names(["client"]), LogGame::All)));
    assert_eq!(rows(&play), [row("client", "ready")]);

    play.enter().unwrap();
    assert_eq!(told_apart(&play), Some((names(["client", "bot"]), named("bot"))));
}

#[test]
fn a_play_without_the_chosen_game_shows_all_entries_from_then_on() {
    let mut play = three_games();
    say(&mut play, 1, "listening");
    play.session.log_view_mut().show_game(named("server"));
    play.session.exit_play_mode().unwrap();
    play.session.enter_play_plan(Some("Client")).unwrap();
    assert_eq!(
        told_apart(&play),
        Some((names(["server"]), named("server"))),
        "its entries are still there"
    );

    play.session.clear_console();
    say(&mut play, 0, "ready");
    assert_eq!(told_apart(&play), None);
    assert_eq!(rows(&play), [row("", "ready")]);
    play.session.exit_play_mode().unwrap();

    play.enter().unwrap();
    assert_eq!(told_apart(&play), Some((names(["client"]), LogGame::All)));
}

#[test]
fn another_project_starts_with_the_entries_of_all_games() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let other = temp.path().join("another-game");
    EditorSession::create_project(&other, None).unwrap();
    let mut play = three_games();
    say(&mut play, 1, "listening");
    play.session.log_view_mut().show_game(named("server"));
    play.session.exit_play_mode().unwrap();

    play.session.replace_project(&other).unwrap();
    play.session.clear_console();
    let mut says = |game: &str| {
        play.session.push_console_entry(ConsoleEntry {
            instance: Some(game.to_owned()),
            ..ConsoleEntry::info("hello", "play")
        });
        told_apart(&play)
    };

    assert_eq!(says("server"), None);
    assert_eq!(says("client"), Some((names(["server", "client"]), LogGame::All)));
}

#[test]
fn play_logs_carry_frame_and_stack_trace_to_console_entries() {
    let mut play = three_games();
    play.session.clear_console();
    play.change(0, |game| {
        game.logs = vec![
            PlayLog::new(PlayLogLevel::Warn, "implicit frame", "play"),
            PlayLog::new(PlayLogLevel::Info, "boot frame zero", "scripts").with_frame(0),
            PlayLog::new(PlayLogLevel::Error, "explicit frame", "scripts")
                .with_frame(42)
                .with_stack_trace(Some("at Tick() in Game.cs:9".into())),
        ];
    });
    play.session.step_play_mode(3).unwrap();

    let snapshot = play.session.snapshot();
    let from_client: Vec<_> = snapshot
        .console_entries
        .iter()
        .filter(|entry| entry.instance.as_deref() == Some("client"))
        .collect();
    assert_eq!(from_client.len(), 3);
    assert_eq!(from_client[0].message, "implicit frame");
    assert_eq!(from_client[0].frame, Some(3));
    assert_eq!(from_client[0].stack_trace, None);
    assert_eq!(from_client[1].message, "boot frame zero");
    assert_eq!(from_client[1].frame, Some(0));
    assert_eq!(from_client[2].message, "explicit frame");
    assert_eq!(from_client[2].frame, Some(42));
    assert_eq!(from_client[2].stack_trace.as_deref(), Some("at Tick() in Game.cs:9"));
}
