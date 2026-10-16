use super::*;

#[test]
fn native_and_dom_command_keys_keep_their_normalized_control_names() {
    for (key, dom, control) in [
        (KeyCode::SuperLeft, "MetaLeft", "LeftSuper"),
        (KeyCode::SuperRight, "MetaRight", "RightSuper"),
    ] {
        assert_eq!(keycode_to_control_name(key), control);
        assert!(KEYBOARD_CONTROLS
            .iter()
            .any(|&(native, browser, name)| native == key && browser == dom && name == control));
        assert!(keyboard_controls()
            .iter()
            .any(|candidate| candidate.name == control));
    }
}

#[test]
fn plain_shifted_and_option_presses_type() {
    for altgr in [false, true] {
        for modifiers in [
            ModifiersState::empty(),
            ModifiersState::SHIFT,
            ModifiersState::ALT,
        ] {
            assert!(!is_command_chord(modifiers, altgr), "{modifiers:?}");
        }
    }
}

#[test]
fn ctrl_and_super_presses_are_command_chords() {
    for altgr in [false, true] {
        for modifiers in [
            ModifiersState::CONTROL,
            ModifiersState::CONTROL | ModifiersState::SHIFT,
            ModifiersState::SUPER,
            ModifiersState::SUPER | ModifiersState::ALT,
            ModifiersState::SUPER | ModifiersState::CONTROL | ModifiersState::ALT,
        ] {
            assert!(is_command_chord(modifiers, altgr), "{modifiers:?}");
        }
    }
}

#[test]
fn ctrl_alt_types_only_where_it_reports_altgr() {
    let ctrl_alt = ModifiersState::CONTROL | ModifiersState::ALT;
    assert!(is_command_chord(ctrl_alt, false));
    assert!(!is_command_chord(ctrl_alt, true));
    assert!(!is_command_chord(ctrl_alt | ModifiersState::SHIFT, true));
}
