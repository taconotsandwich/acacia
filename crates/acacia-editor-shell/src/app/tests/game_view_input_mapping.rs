use super::super::viewport_play_input::update_play_buttons;
use super::*;

fn assert_point((x, y): (f32, f32), (want_x, want_y): (f32, f32)) {
    assert!((x - want_x).abs() < 1.0e-2, "x was {x}, wanted {want_x}");
    assert!((y - want_y).abs() < 1.0e-2, "y was {y}, wanted {want_y}");
}

#[test]
fn play_buttons_name_every_mapped_pointer_button_and_ignore_the_rest() {
    // Each pointer button the Game View bridge forwards has one runtime name,
    // and pressing then releasing it round-trips the held set to empty.
    for (button, name) in [
        ("left", "LeftButton"),
        ("right", "RightButton"),
        ("middle", "MiddleButton"),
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

    // Anything else -- extra mouse buttons, an empty kind, a differently cased
    // name -- has no runtime mapping and must leave the held set untouched.
    for unknown in ["back", "forward", "", "Left"] {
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

#[test]
fn play_key_names_uppercase_letters_and_prefix_digits() {
    for (text, name) in [("w", "W"), ("W", "W"), ("a", "A"), ("z", "Z")] {
        assert_eq!(play_key_name(text).as_deref(), Some(name), "key {text:?}");
    }
    for (text, name) in [("0", "Alpha0"), ("7", "Alpha7"), ("9", "Alpha9")] {
        assert_eq!(play_key_name(text).as_deref(), Some(name), "key {text:?}");
    }
}

#[test]
fn play_key_names_cover_every_named_key_alias() {
    for (text, name) in [
        ("Return", "Enter"),
        ("Enter", "Enter"),
        ("Escape", "Escape"),
        ("Esc", "Escape"),
        ("Tab", "Tab"),
        ("Backspace", "Backspace"),
        ("Left", "ArrowLeft"),
        ("ArrowLeft", "ArrowLeft"),
        ("Right", "ArrowRight"),
        ("ArrowRight", "ArrowRight"),
        ("Up", "ArrowUp"),
        ("ArrowUp", "ArrowUp"),
        ("Down", "ArrowDown"),
        ("ArrowDown", "ArrowDown"),
        ("Shift", "LeftShift"),
        ("LeftShift", "LeftShift"),
        ("RightShift", "RightShift"),
        ("Control", "LeftControl"),
        ("Ctrl", "LeftControl"),
        ("LeftControl", "LeftControl"),
        ("RightControl", "RightControl"),
        ("Alt", "LeftAlt"),
        ("Option", "LeftAlt"),
        ("LeftAlt", "LeftAlt"),
        ("RightAlt", "RightAlt"),
        ("Meta", "Command"),
        ("Command", "Command"),
        ("Super", "Command"),
    ] {
        assert_eq!(play_key_name(text).as_deref(), Some(name), "key {text:?}");
    }

    // The lookup trims first, so padded key text still resolves.
    assert_eq!(play_key_name(" Tab ").as_deref(), Some("Tab"));
}

#[test]
fn play_key_names_treat_a_lone_space_as_the_space_key() {
    assert_eq!(play_key_name(" ").as_deref(), Some("Space"));

    // Every other blank text -- empty, padded, or another whitespace glyph --
    // is not a key press at all.
    for text in ["", "  ", "\t", "\n", "\r\n"] {
        assert_eq!(play_key_name(text), None, "key {text:?}");
    }
}

#[test]
fn play_key_names_reject_typing_and_keep_raw_control_text() {
    // Printable text that is neither a single alphanumeric nor a named key is
    // typing, so it is routed as text input instead of a key name.
    for text in ["Hero", "F1", "ab", "-", "\u{e9}"] {
        assert_eq!(play_key_name(text), None, "key {text:?}");
    }

    // Control text can never be typed, so the key name falls through to the
    // trimmed text rather than dropping the event.
    assert_eq!(play_key_name("\u{1b}").as_deref(), Some("\u{1b}"));
    assert_eq!(play_key_name("\u{8}").as_deref(), Some("\u{8}"));
}

#[test]
fn play_text_input_rejects_empty_named_and_control_text() {
    assert_eq!(play_text_input(""), None);
    for text in ["Return", "Escape", "Ctrl", "Command"] {
        assert_eq!(play_text_input(text), None, "text {text:?}");
    }
    for text in ["\n", "\u{1b}", "a\u{7}b"] {
        assert_eq!(play_text_input(text), None, "text {text:?}");
    }
    for text in ["Hero", " ", "w", "-"] {
        assert_eq!(
            play_text_input(text).as_deref(),
            Some(text),
            "text {text:?}"
        );
    }
}

#[test]
fn panel_point_maps_boundaries_and_out_of_bounds_without_clamping() {
    // A 1:1 buffer on a 2x display: the panel corners land exactly on the
    // buffer corners, and points past the panel keep running past the buffer
    // because the mapping is affine with no clamp of its own.
    let panel = |x: f32, y: f32| panel_point_to_buffer_px(735.0, 438.0, 2.0, 1470, 876, x, y);
    assert_point(panel(0.0, 0.0), (0.0, 0.0));
    assert_point(panel(735.0, 438.0), (1470.0, 876.0));
    assert_point(panel(-10.0, -5.0), (-20.0, -10.0));
    assert_point(panel(800.0, 500.0), (1600.0, 1000.0));
}

#[test]
fn panel_point_maps_letterbox_bars_outside_the_buffer() {
    // A 1920x1080 buffer contained in an 800x600-logical panel on a 2x display
    // (1600x1200 device) leaves 150-device-pixel bars above and below. The
    // image's own edges map to 0 and to the buffer extent, while a point in a
    // bar maps outside the buffer so gameplay can tell it missed the image.
    let panel = |x: f32, y: f32| panel_point_to_buffer_px(800.0, 600.0, 2.0, 1920, 1080, x, y);
    assert_point(panel(0.0, 75.0), (0.0, 0.0));
    assert_point(panel(800.0, 525.0), (1920.0, 1080.0));
    assert_point(panel(400.0, 0.0), (960.0, -180.0));
    assert_point(panel(400.0, 600.0), (960.0, 1260.0));
}

#[test]
fn panel_point_mapping_survives_degenerate_panel_and_buffer_sizes() {
    // A zero panel, a zero buffer and a zero scale are all clamped away, so a
    // pointer event that arrives before the panel has a size stays finite.
    let (x, y) = panel_point_to_buffer_px(0.0, 0.0, 0.0, 0, 0, 12.0, 8.0);
    assert!((x - 0.012).abs() < 1.0e-6, "x was {x}");
    assert!((y - 0.008).abs() < 1.0e-6, "y was {y}");

    // A sized panel with an empty buffer contains a single pixel, so the panel
    // center still maps to that pixel's center.
    assert_point(
        panel_point_to_buffer_px(800.0, 600.0, 2.0, 0, 0, 400.0, 300.0),
        (0.5, 0.5),
    );
}
