use super::*;
use crate::{WindowEvent, WindowEventKind, WindowInputFrames};
use acacia_core::engine::window_id_from_raw;

#[test]
fn menu_commands_respect_the_originating_window_and_text_owner() {
    let mut menus = WindowMenus::default();
    let mut undo = WindowMenuItem::new("undo", "Undo", true);
    undo.shortcut = Some(WindowShortcut::new("Keyboard/KeyZ", true, false));
    undo.allow_in_text = false;
    menus.set(
        window_id_from_raw(2),
        vec![WindowMenu::new("edit", "Edit", vec![WindowMenuEntry::Item(undo)])],
    );
    let mut inputs = WindowInputFrames::default();
    for key in ["Keyboard/ControlLeft", "Keyboard/KeyZ"] {
        inputs.ingest(&WindowEvent {
            id: window_id_from_raw(2),
            kind: WindowEventKind::KeyboardInput {
                control_path: key.into(),
                pressed: true,
            },
        });
    }
    let input = inputs.get(window_id_from_raw(2)).unwrap();
    assert!(!menus.route_shortcut(input, true, false));
    assert!(!menus.activate(window_id_from_raw(2), "undo", true));
    assert!(!menus.activate(window_id_from_raw(0), "undo", false));
    assert!(menus.route_shortcut(input, false, false));
    assert_eq!(menus.take_actions(window_id_from_raw(2)), vec!["undo"]);
    menus.remove(window_id_from_raw(2));
    assert!(!menus.activate(window_id_from_raw(2), "undo", false));
}

#[test]
fn disabled_submenus_cannot_activate_their_children() {
    let mut menu = WindowMenu::new(
        "new",
        "New",
        vec![WindowMenuEntry::Item(WindowMenuItem::new("world", "World", true))],
    );
    menu.enabled = false;
    let mut menus = WindowMenus::default();
    menus.set(
        window_id_from_raw(0),
        vec![WindowMenu::new("file", "File", vec![WindowMenuEntry::Menu(menu)])],
    );
    assert!(!menus.activate(window_id_from_raw(0), "world", false));
    assert!(menus.take_actions(window_id_from_raw(0)).is_empty());
}

#[test]
fn a_shortcut_uses_modifiers_at_its_key_press_not_at_the_end_of_the_frame() {
    let mut input = WindowInputFrame::new(window_id_from_raw(0));
    for (key, pressed) in [
        ("ControlLeft", true),
        ("KeyS", true),
        ("KeyS", false),
        ("ControlLeft", false),
    ] {
        input.ingest(&WindowEventKind::KeyboardInput {
            control_path: format!("Keyboard/{key}"),
            pressed,
        });
    }
    let press = &input.key_presses()[1];
    assert_eq!(press.control_path, "Keyboard/KeyS");
    assert!(WindowShortcut::new("Keyboard/KeyS", true, false).matches(press, false));
    assert!(!WindowShortcut::new("Keyboard/KeyS", false, false).matches(press, false));
    assert!(!WindowShortcut::new("Keyboard/KeyS", true, false).matches(press, true));
    input.begin_frame();
    assert!(input.key_presses().is_empty());
}

#[test]
fn a_held_chord_activates_its_item_once_per_repeat() {
    let mut menus = WindowMenus::default();
    let mut undo = WindowMenuItem::new("undo", "Undo", true);
    undo.shortcut = Some(WindowShortcut::new("Keyboard/KeyZ", true, false));
    undo.allow_in_text = false;
    menus.set(
        window_id_from_raw(0),
        vec![WindowMenu::new("edit", "Edit", vec![WindowMenuEntry::Item(undo)])],
    );
    // Control held, then Z going down and auto-repeating twice.
    let mut input = WindowInputFrame::new(window_id_from_raw(0));
    for key in ["ControlLeft", "KeyZ", "KeyZ", "KeyZ"] {
        input.ingest(&WindowEventKind::KeyboardInput {
            control_path: format!("Keyboard/{key}"),
            pressed: true,
        });
    }
    assert!(!menus.route_shortcut(&input, true, false));
    assert!(
        menus.take_actions(window_id_from_raw(0)).is_empty(),
        "the focused text field keeps the chord, repeats and all"
    );
    assert!(menus.route_shortcut(&input, false, false));
    assert_eq!(menus.take_actions(window_id_from_raw(0)), vec!["undo"; 3]);
}
