use super::*;
use crate::{WindowEvent, WindowEventKind, WindowInputFrames};

#[test]
fn menu_commands_respect_the_originating_window_and_text_owner() {
    let mut menus = WindowMenus::default();
    let mut undo = WindowMenuItem::new("undo", "Undo", true);
    undo.shortcut = Some(WindowShortcut::new("Keyboard/Z", true, false));
    undo.allow_in_text = false;
    menus.set(
        WindowId(2),
        vec![WindowMenu::new(
            "edit",
            "Edit",
            vec![WindowMenuEntry::Item(undo)],
        )],
    );
    let mut inputs = WindowInputFrames::default();
    for key in ["Keyboard/LeftCtrl", "Keyboard/Z"] {
        inputs.ingest(&WindowEvent {
            id: WindowId(2),
            kind: WindowEventKind::KeyboardInput {
                control_path: key.into(),
                pressed: true,
            },
        });
    }
    let input = inputs.get(WindowId(2)).unwrap();
    assert!(!menus.route_shortcut(input, true, false));
    assert!(!menus.activate(WindowId(2), "undo", true));
    assert!(!menus.activate(WindowId(0), "undo", false));
    assert!(menus.route_shortcut(input, false, false));
    assert_eq!(menus.take_actions(WindowId(2)), vec!["undo"]);
    menus.remove(WindowId(2));
    assert!(!menus.activate(WindowId(2), "undo", false));
}

#[test]
fn disabled_submenus_cannot_activate_their_children() {
    let mut menu = WindowMenu::new(
        "new",
        "New",
        vec![WindowMenuEntry::Item(WindowMenuItem::new(
            "world", "World", true,
        ))],
    );
    menu.enabled = false;
    let mut menus = WindowMenus::default();
    menus.set(
        WindowId(0),
        vec![WindowMenu::new(
            "file",
            "File",
            vec![WindowMenuEntry::Menu(menu)],
        )],
    );
    assert!(!menus.activate(WindowId(0), "world", false));
    assert!(menus.take_actions(WindowId(0)).is_empty());
}

#[test]
fn a_shortcut_uses_modifiers_at_its_key_edge_not_at_the_end_of_the_frame() {
    let mut input = WindowInputFrame::new(WindowId(0));
    for (key, pressed) in [
        ("LeftCtrl", true),
        ("S", true),
        ("S", false),
        ("LeftCtrl", false),
    ] {
        input.ingest(&WindowEventKind::KeyboardInput {
            control_path: format!("Keyboard/{key}"),
            pressed,
        });
    }
    assert!(WindowShortcut::new("Keyboard/S", true, false).matches(&input, false));
    assert!(!WindowShortcut::new("Keyboard/S", false, false).matches(&input, false));
    assert!(!WindowShortcut::new("Keyboard/S", true, false).matches(&input, true));
    input.begin_frame();
    assert!(!WindowShortcut::new("Keyboard/S", true, false).matches(&input, false));
}
