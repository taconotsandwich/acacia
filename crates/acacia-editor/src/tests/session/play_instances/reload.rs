//! Script reloads across Play instances: a refused reload preserves the live
//! game's window state and loop mode.

use super::*;

#[test]
fn a_refused_script_reload_keeps_the_games_cursor_and_text_input() {
    let locked = PlayCursor {
        visible: false,
        lock: acacia_core::CursorLockMode::Locked,
        ..PlayCursor::FREE
    };
    let writing = PlayTextInput {
        enabled: true,
        ..PlayTextInput::default()
    };
    let mut play = Play::running([
        Game {
            scripts: Some(ScriptReloadMode::Full),
            cursor: locked,
            text_input: writing,
            refuses: vec!["reload_scripts"],
            ..Game::default()
        },
        Game {
            scripts: Some(ScriptReloadMode::Full),
            refuses: vec!["reload_scripts"],
            ..Game::looping()
        },
    ]);
    play.step().unwrap();
    play.calls();
    assert_eq!(play.session.play_cursor(), Some(locked));
    assert_eq!(play.session.play_text_input(), Some(writing));

    assert!(play.session.reload_active_play_scripts().is_err());
    assert_eq!(
        play.calls(),
        [
            "0 reload_scripts",
            "1 set_run_mode Paused",
            "1 reload_scripts",
            "1 set_run_mode Running",
        ],
        "a refused reload resumes a looping game's own loop"
    );
    assert_eq!(
        play.session.play_cursor(),
        Some(locked),
        "a refused reload keeps the live game's cursor"
    );
    assert_eq!(
        play.session.play_text_input(),
        Some(writing),
        "a refused reload keeps the live game's text input"
    );
}
