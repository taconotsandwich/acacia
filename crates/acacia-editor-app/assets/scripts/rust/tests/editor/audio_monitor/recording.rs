//! The recording window on a game: a capture from its own buttons, proven by
//! replaying it, and looks that it will not call a replay.

use super::game::{Game, click, editor, enter_play, exit_play, type_into};
use crate::*;

const WINDOW: &str = "acacia-audio.recording";
const STATUS: &str = "recording-status";
const VERDICT: &str = "recording-verdict";
const DETAIL: &str = "recording-detail";

#[test]
fn the_window_captures_a_game_and_tells_a_replay_from_looks() {
    let _turn = managed_session_turn();
    let mut editor = editor(WINDOW);
    editor.settle("the window says nothing is playing", |editor| {
        editor.shown(STATUS).contains("Not playing")
    });
    click(&mut editor, "recording-capture");
    editor.settle("a capture needs a game", |editor| {
        editor.shown(STATUS).contains("enter Play first")
    });

    let game = Game::start(editor.project.path());
    game.borrow_mut().keep_captures(editor.project.path());
    game.borrow_mut().tone(1000.0, 0.25);
    enter_play(&mut editor);
    editor.settle("the game is live", |editor| {
        game.borrow_mut().frame();
        editor.shown(STATUS).contains("Live.")
    });

    click(&mut editor, "recording-capture");
    editor.settle("the capture runs", |editor| {
        game.borrow_mut().frame();
        editor.shown(STATUS).contains("Capturing")
    });
    game.borrow_mut().tone(1500.0, 0.25);
    game.borrow_mut().frame();
    click(&mut editor, "recording-capture-stop");
    editor.settle("the capture is proven", |editor| {
        game.borrow_mut().frame();
        editor.shown(VERDICT).contains(": exact replay.")
    });
    assert!(editor.shown(DETAIL).contains("Commands: 1 accepted"));

    click(&mut editor, "recording-looks");
    editor.settle("looks are taken", |editor| {
        game.borrow_mut().frame();
        editor.shown(STATUS).contains("Taking looks")
    });
    game.borrow_mut().frame();
    click(&mut editor, "recording-looks-stop");
    editor.settle("the looks are not called a replay", |editor| {
        game.borrow_mut().frame();
        editor.shown(VERDICT).contains("not an exact replay")
    });
    assert!(editor.shown(DETAIL).contains(" looks over "));

    // What it saved is what any reader gets again.
    let saved = std::fs::read_dir(editor.project.path().join("caches").join("audio_captures"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .find(|name| name.starts_with("looks-"))
        .unwrap();
    click(&mut editor, "recording-newest");
    editor.settle("the newest capture is proven again", |editor| {
        game.borrow_mut().frame();
        editor.shown(VERDICT).contains(": exact replay.")
    });
    type_into(&mut editor, "recording-file", &saved);
    click(&mut editor, "recording-open");
    editor.settle("the looks are still only looks", |editor| {
        game.borrow_mut().frame();
        editor.shown(VERDICT).contains("not an exact replay")
    });

    exit_play(&mut editor);
    editor.settle("the window says the game has stopped", |editor| {
        game.borrow_mut().frame();
        editor.shown(STATUS).contains("Not playing")
    });
    editor.stop();
}
