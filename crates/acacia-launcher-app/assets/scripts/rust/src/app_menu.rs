use acacia_ui_api::input_port::UiInputTextEditCommand;
use acacia_window::{WindowMenu, WindowMenuEntry, WindowMenuItem, WindowShortcut, WindowSystemMenuItem};

fn item(id: &str, label: &str, enabled: bool, shortcut: Option<(&str, bool)>, allow_in_text: bool) -> WindowMenuEntry {
    let mut entry = WindowMenuItem::new(id, label, enabled);
    entry.shortcut = shortcut.map(|(key, shift)| WindowShortcut::new(key, true, shift));
    entry.allow_in_text = allow_in_text;
    WindowMenuEntry::Item(entry)
}

/// Build the launcher's native menu bar with Edit commands enabled only while
/// a text field holds focus.
pub(crate) fn build(text_focused: bool) -> Vec<WindowMenu> {
    let application = WindowMenu::new(
        "menu-application",
        "Acacia",
        vec![
            WindowMenuEntry::System(WindowSystemMenuItem::About),
            WindowMenuEntry::Separator,
            item("settings", "Settings…", true, Some(("Keyboard/Comma", false)), true),
            WindowMenuEntry::Separator,
            WindowMenuEntry::System(WindowSystemMenuItem::Hide),
            WindowMenuEntry::System(WindowSystemMenuItem::HideOthers),
            WindowMenuEntry::System(WindowSystemMenuItem::ShowAll),
            WindowMenuEntry::Separator,
            item("quit", "Quit Acacia", true, Some(("Keyboard/KeyQ", false)), true),
        ],
    );
    let edit = WindowMenu::new(
        "menu-edit",
        "Edit",
        vec![
            item("undo", "Undo", text_focused, Some(("Keyboard/KeyZ", false)), true),
            item("redo", "Redo", text_focused, Some(("Keyboard/KeyZ", true)), true),
            WindowMenuEntry::Separator,
            item("cut", "Cut", text_focused, Some(("Keyboard/KeyX", false)), true),
            item("copy", "Copy", text_focused, Some(("Keyboard/KeyC", false)), true),
            item("paste", "Paste", text_focused, Some(("Keyboard/KeyV", false)), true),
            item(
                "select-all",
                "Select All",
                text_focused,
                Some(("Keyboard/KeyA", false)),
                true,
            ),
        ],
    );
    let window = WindowMenu::new(
        "menu-window",
        "Window",
        vec![
            WindowMenuEntry::System(WindowSystemMenuItem::Minimize),
            WindowMenuEntry::System(WindowSystemMenuItem::Zoom),
        ],
    );
    vec![application, edit, window]
}

/// Map a native Edit menu command id onto the UI text-edit command.
pub(crate) fn text_edit_command(id: &str) -> Option<UiInputTextEditCommand> {
    match id {
        "undo" => Some(UiInputTextEditCommand::Undo),
        "redo" => Some(UiInputTextEditCommand::Redo),
        "cut" => Some(UiInputTextEditCommand::Cut),
        "copy" => Some(UiInputTextEditCommand::Copy),
        "paste" => Some(UiInputTextEditCommand::Paste),
        "select-all" => Some(UiInputTextEditCommand::SelectAll),
        _ => None,
    }
}
