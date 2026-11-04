//! The profiler window following a game and what leaves it: what a user sees,
//! from the window's own box.

use super::game::{Game, editor, enter_play, exit_play, type_into};
use crate::*;

const WINDOW: &str = "acacia-audio.profiler";
const STATUS: &str = "profiler-status";
const FOLLOWED: &str = "profiler-followed";

#[test]
fn the_window_reads_a_game_and_follows_a_voice_until_it_goes() {
    let _turn = managed_session_turn();
    let mut editor = editor(WINDOW);
    editor.settle("the window says nothing is playing", |editor| {
        editor.shown(STATUS).contains("Not playing")
    });

    let game = Game::start(editor.project.path());
    let voice = game.borrow_mut().tone(1000.0, 0.5);
    enter_play(&mut editor);
    let row = format!("Voice {} on Master", voice.0);
    editor.settle("the game is live with its voice", |editor| {
        game.borrow_mut().frame();
        editor.shown(STATUS).contains("Live.") && editor.shown("profiler-voices").contains(&row)
    });
    assert!(
        editor
            .shown("profiler-summary")
            .starts_with("1 voices, 0 events, ")
    );
    assert!(editor.shown("profiler-buses").contains("Master: peak "));
    assert!(editor.shown("profiler-render").starts_with("Render "));
    assert!(editor.shown("profiler-memory").starts_with("Samples "));
    assert!(
        editor
            .shown("profiler-trouble")
            .contains("Output starved: ")
    );
    assert_eq!(editor.shown("profiler-events"), "The game runs no events.");

    type_into(&mut editor, "profiler-follow", &voice.0.to_string());
    editor.settle("the box follows the voice", |editor| {
        game.borrow_mut().frame();
        editor.shown(FOLLOWED).starts_with(&row)
    });

    game.borrow_mut().silence(voice);
    editor.settle("the box says the voice has gone", |editor| {
        game.borrow_mut().frame();
        editor.shown(FOLLOWED).contains("has gone. Last read: ")
    });

    exit_play(&mut editor);
    editor.settle("the window says the game has stopped", |editor| {
        game.borrow_mut().frame();
        editor.shown(STATUS).contains("Not playing")
    });
    assert_eq!(editor.shown(FOLLOWED), "");
    editor.stop();
}
