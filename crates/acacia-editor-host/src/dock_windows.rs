use acacia_editor::{dock::controller::DockState, session::EditorSession, state::ConsoleEntry};

/// Complete a native window request. A failed creation returns the panel to the
/// dock before persisting or reporting the failure to the frontend.
pub fn complete_floating_window(
    dock: &mut DockState,
    session: &mut EditorSession,
    panel: &str,
    result: Result<(), String>,
) {
    if let Err(error) = result {
        dock.dock_floating_panel(panel);
        // Extension panels that always open in a native window have no dock
        // home to restore. Leave them closed so they can be opened again.
        if dock.is_floating(panel) {
            dock.toggle_panel(panel);
        }
        session.push_console_entry(ConsoleEntry::error(error, "dock"));
    }
    if let Err(error) = dock.save() {
        session.push_console_entry(ConsoleEntry::error(
            format!("Failed to save dock layout: {error}"),
            "dock",
        ));
    }
}

#[cfg(test)]
#[path = "tests/dock_windows.rs"]
mod tests;
