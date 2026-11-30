use super::super::play::update_play_buttons;

#[test]
fn play_buttons_name_every_mapped_pointer_button_and_ignore_the_rest() {
    // Each pointer button the Game View bridge forwards has one runtime name,
    // and pressing then releasing it round-trips the held set to empty.
    for (button, name) in [
        ("left", "LeftButton"),
        ("right", "RightButton"),
        ("middle", "MiddleButton"),
        ("back", "Button4"),
        ("forward", "Button5"),
    ] {
        let mut held = Vec::new();
        assert_eq!(
            update_play_buttons(&mut held, button, "down"),
            vec![name.to_string()],
            "{button} down"
        );
        assert_eq!(held, vec![name.to_string()], "{button} held");
        assert!(
            update_play_buttons(&mut held, button, "up").is_empty(),
            "{button} up"
        );
        assert!(held.is_empty(), "{button} released");
    }

    // Anything else -- an empty name or a differently cased one -- has no
    // runtime mapping and must leave the held set untouched.
    for unknown in ["", "Left", "Back"] {
        let mut held = vec!["LeftButton".to_string()];
        let expected = vec!["LeftButton".to_string()];
        assert_eq!(
            update_play_buttons(&mut held, unknown, "down"),
            expected,
            "{unknown:?} down"
        );
        assert_eq!(
            update_play_buttons(&mut held, unknown, "up"),
            expected,
            "{unknown:?} up"
        );
        assert_eq!(held, expected, "{unknown:?} held");
    }
}

/// The back and forward buttons reach the game by the names a built game
/// reads them by, `Mouse/Button4` and `Mouse/Button5`.
#[test]
fn back_button_reaches_the_child_as_button4() {
    crate::initialize_editor_registry();
    use acacia_editor::play::{PlayInput, PlayViewport};
    let backend = acacia_editor::test_play_backend::Backend::default();
    let inputs = std::sync::Arc::clone(&backend.inputs);
    let mut session = acacia_editor::test_play_backend::session(backend);
    session.enter_play_mode().unwrap();
    session
        .set_play_viewport(PlayViewport {
            focused: true,
            ..PlayViewport::default()
        })
        .unwrap();
    inputs.lock().unwrap().clear();
    let mut input = crate::viewport_input::ViewportInput::default();
    for edge in [("back", "down"), ("forward", "down"), ("back", "up")] {
        input.forward_game_pointer(&mut session, [2.0, 4.0], Some(edge));
    }
    let held = inputs
        .lock()
        .unwrap()
        .iter()
        .filter_map(|sent| match sent {
            PlayInput::Pointer { buttons, .. } => Some(buttons.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        held,
        [vec!["Button4"], vec!["Button4", "Button5"], vec!["Button5"]]
    );
}

#[test]
fn play_buttons_stay_unique_and_release_on_any_non_down_kind() {
    let mut held = Vec::new();
    update_play_buttons(&mut held, "left", "down");
    update_play_buttons(&mut held, "right", "down");

    // An auto-repeated press must not duplicate the held entry.
    let pressed = update_play_buttons(&mut held, "left", "down");
    assert_eq!(
        pressed,
        vec!["LeftButton".to_string(), "RightButton".to_string()]
    );

    // Releasing a button that is not held is a no-op, and every kind other
    // than "down" counts as a release -- there is no third pointer phase.
    assert_eq!(update_play_buttons(&mut held, "middle", "up"), pressed);
    assert_eq!(
        update_play_buttons(&mut held, "left", "cancel"),
        vec!["RightButton".to_string()]
    );
    assert!(update_play_buttons(&mut held, "right", "").is_empty());
}
