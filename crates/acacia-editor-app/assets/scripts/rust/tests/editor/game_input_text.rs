//! The game's text input in the Game View. While the Game View has the
//! keyboard in Play and the game takes text, the editor's window composes
//! for the game, as a built game's window does, and what the platform
//! composes and commits there reaches the game.

use super::*;
use acacia_editor::play::{PlayComposition, PlayTextInput};
use acacia_window::{TextInputClaims, TextInputOwner, WindowCandidateArea, WindowTextEvent};

/// The platform reports `events` for the editor's window in one frame.
fn compose(play: &mut Play, events: &[WindowTextEvent]) {
    let frames = play.app.world.resource_mut::<WindowInputFrames>();
    for event in events {
        frames.ingest(&WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: WindowEventKind::Text(event.clone()),
        });
    }
    run_until_idle(&mut play.app);
}

/// Whether the editor's window takes text, and where it composes.
fn window_text(play: &Play) -> (bool, Option<WindowCandidateArea>) {
    let windows = play.app.world.resource::<Windows>();
    let state = windows.get(PRIMARY_WINDOW_ID).unwrap();
    (state.text_input_enabled, state.ime_candidate_area)
}

#[test]
fn preedit_in_the_game_view_reaches_the_game_session() {
    let backend = Backend::default();
    let asked = backend.text_input.clone();
    let mut play = Play::with(backend);
    play.app
        .world
        .resource_mut::<Windows>()
        .get_mut(PRIMARY_WINDOW_ID)
        .unwrap()
        .scale_factor = 2.0;
    play.step();
    assert_eq!(
        window_text(&play),
        (false, None),
        "a game that takes no text leaves the window none"
    );

    let takes_text = PlayTextInput {
        enabled: true,
        candidate_area: Some([0.25, 0.5, 0.0, 0.1]),
    };
    *asked.lock().unwrap() = takes_text;
    play.step();
    let [x, y, width, height] = play.rect("game-input");
    assert_eq!(
        window_text(&play),
        (
            true,
            Some(WindowCandidateArea {
                x: (x + 0.25 * width) * 2.0,
                y: (y + 0.5 * height) * 2.0,
                width: 0.0,
                height: 0.1 * height * 2.0,
            })
        ),
        "the window composes for the game, its candidates at the game's caret \
         over the frame, in the window's physical pixels"
    );
    assert_eq!(
        play.app
            .world
            .resource::<TextInputClaims>()
            .get(PRIMARY_WINDOW_ID, TextInputOwner::Ui),
        None,
        "the game's text is not an editor field's, so the editor keeps its shortcuts"
    );

    play.sent();
    compose(
        &mut play,
        &[
            WindowTextEvent::CompositionStarted,
            WindowTextEvent::CompositionUpdated {
                text: "にほん".into(),
                selection: Some((0, 9)),
            },
            WindowTextEvent::Committed("日本".into()),
            WindowTextEvent::CompositionEnded,
        ],
    );
    assert_eq!(
        play.sent(),
        [
            PlayInput::Composition(PlayComposition::Started),
            PlayInput::Composition(PlayComposition::Updated {
                text: "にほん".into(),
                selection: Some((0, 9)),
            }),
            PlayInput::Text("日本".into()),
            PlayInput::Composition(PlayComposition::Ended),
        ],
        "the game takes what the platform composed and committed, in order"
    );

    *asked.lock().unwrap() = PlayTextInput::default();
    play.step();
    assert_eq!(
        window_text(&play),
        (false, None),
        "a game that stops taking text gives the window's input method back"
    );

    *asked.lock().unwrap() = takes_text;
    play.step();
    assert!(window_text(&play).0);
    let status = play.point("status");
    click_at(&mut play.app, status);
    assert_eq!(
        window_text(&play),
        (false, None),
        "a Game View that loses the keyboard takes no text for the game"
    );
    play.sent();
    compose(&mut play, &[WindowTextEvent::Committed("a".into())]);
    assert!(
        play.sent().is_empty(),
        "and hands the game nothing typed elsewhere"
    );
    play.finish();
}
