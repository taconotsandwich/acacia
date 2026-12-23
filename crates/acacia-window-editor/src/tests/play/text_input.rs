//! The text input the game asks its window for, as Play reports it to the
//! editor.

use acacia_core::Rect;
use acacia_editor_play::PlayTextInput;
use acacia_window::{PRIMARY_WINDOW_ID, TextInputClaim, TextInputOwner, claim_text_input};

use super::*;

fn claim(backend: &mut RuntimePlayBackend, claim: Option<TextInputClaim>) {
    let world = backend.play_session_mut().unwrap().world_mut();
    claim_text_input(world, PRIMARY_WINDOW_ID, TextInputOwner::Game, claim);
}

/// A game that takes text reaches the editor with where it composes, as
/// fractions of its window's size, so the Game View can place the editor's
/// candidates over the game's caret at whatever size it shows the game.
#[test]
fn the_text_input_is_the_one_the_game_asks_its_window_for() {
    let mut backend = backend();
    assert_eq!(backend.text_input(), PlayTextInput::default(), "no game asks for text");
    backend
        .set_viewport(PlayViewport {
            width: 640,
            height: 360,
            scale_factor: 1.0,
            focused: true,
        })
        .unwrap();
    let project = acacia_editor_runtime::test_support::TestProjectDir::new();
    backend
        .enter(PlaySessionStart::new(&two_root_world(), project.path()))
        .unwrap();
    backend.step(1).unwrap();
    assert_eq!(
        backend.text_input(),
        PlayTextInput::default(),
        "a game that asked for nothing takes no text"
    );

    claim(
        &mut backend,
        Some(TextInputClaim {
            candidate_area: Some(Rect {
                x: 160.0,
                y: 270.0,
                width: 0.0,
                height: 18.0,
            }),
            ..Default::default()
        }),
    );
    backend.step(1).unwrap();
    assert_eq!(
        backend.text_input(),
        PlayTextInput {
            enabled: true,
            candidate_area: Some([0.25, 0.75, 0.0, 0.05]),
        }
    );

    claim(&mut backend, Some(TextInputClaim::default()));
    assert_eq!(
        backend.text_input(),
        PlayTextInput {
            enabled: true,
            candidate_area: None,
        },
        "a game that leaves the platform to place its candidates says so"
    );

    claim(&mut backend, None);
    backend.step(1).unwrap();
    assert_eq!(
        backend.text_input(),
        PlayTextInput::default(),
        "a game that stops taking text says so"
    );
    backend.exit().unwrap();
}
