//! The analysis window reading a clip and a game's bus: what a user sees, from
//! the window's own buttons and boxes.

use super::game::{
    Game, RATE, bound_text, click, editor, enter_play, exit_play, laid_out_size, sine, type_into,
    wav_of,
};
use crate::*;

const WINDOW: &str = "acacia-audio.analysis";
const STATUS: &str = "analysis-status";
const LEVELS: &str = "analysis-levels";
const LOUDNESS: &str = "analysis-loudness";
const SPECTRUM: &str = "analysis-spectrum";

#[test]
fn the_window_reads_a_clip_and_a_game_with_a_known_tone() {
    let _turn = managed_session_turn();
    let mut editor = editor(WINDOW);
    editor.settle("the window says nothing is playing", |editor| {
        editor.shown(STATUS).contains("Not playing")
    });
    assert_eq!(laid_out_size(&mut editor, "analysis-graph"), [480.0, 160.0]);

    // A clip reads with no game at all.
    std::fs::write(
        editor.project.path().join("tone.wav"),
        wav_of(&sine(1500.0, 0.5, RATE)),
    )
    .unwrap();
    type_into(&mut editor, "analysis-clip", "tone.wav");
    type_into(&mut editor, "analysis-window", "rectangular");
    click(&mut editor, "analysis-read-clip");
    editor.settle("the clip is read", |editor| {
        editor.shown(STATUS).starts_with("Read ")
    });
    assert_eq!(editor.shown(LEVELS), "Peak -6.0 dB, RMS -9.0 dB");
    assert!(
        editor
            .shown(SPECTRUM)
            .contains("Strongest 1500 Hz at -6.0 dB")
    );
    let line = bound_text(&mut editor, "analysis-graph", "analysis_graph");
    assert!(line.matches(" L ").count() > 10, "{line}");
    click(&mut editor, "analysis-units");
    editor.settle("the units change", |editor| {
        editor.shown(LEVELS) == "Peak 0.5000, RMS 0.3535"
    });
    click(&mut editor, "analysis-units");
    click(&mut editor, "analysis-stop");

    // A game's bus reads through the live link.
    let game = Game::start(editor.project.path());
    let voice = game.borrow_mut().tone(1500.0, 0.5);
    enter_play(&mut editor);
    editor.settle("the game is live", |editor| {
        game.borrow_mut().frame();
        editor.shown(STATUS).contains("Live.")
    });
    click(&mut editor, "analysis-read-bus");
    editor.settle("the tone reads", |editor| {
        game.borrow_mut().frame();
        editor
            .shown(SPECTRUM)
            .contains("Strongest 1500 Hz at -9.0 dB")
            && editor.shown(LOUDNESS).contains("Momentary -")
            && editor.shown(LEVELS).contains("Channel 2: peak -9.0 dB")
    });
    assert!(editor.shown(STATUS).contains("Reading Master."));

    game.borrow_mut().silence(voice);
    click(&mut editor, "analysis-reset");
    editor.settle("the reset forgets it", |editor| {
        game.borrow_mut().frame();
        editor
            .shown(LOUDNESS)
            .contains("Momentary not measured, loudest not measured")
    });

    click(&mut editor, "analysis-stop");
    editor.settle("the analyzers stop", |editor| {
        game.borrow_mut().frame();
        editor.shown(LOUDNESS).is_empty()
    });

    exit_play(&mut editor);
    editor.settle("the window says the game has stopped", |editor| {
        game.borrow_mut().frame();
        editor.shown(STATUS).contains("Not playing")
    });
    editor.stop();
}
