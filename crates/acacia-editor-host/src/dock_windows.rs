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

/// The native effects of a layout mutation. Moving a mounted extension between
/// windows does not close and reopen its managed state.
#[derive(Default, Debug, PartialEq, Eq)]
pub struct DockEffects {
    pub create_windows: Vec<String>,
    pub close_windows: Vec<String>,
    pub open_extensions: Vec<String>,
    pub close_extensions: Vec<String>,
    pub reset_input: Vec<acacia_editor::dock::controller::DockWindow>,
}

#[derive(Default)]
pub struct DockSnapshot {
    floating: Vec<String>,
    extensions: Vec<String>,
    visible: Vec<(String, acacia_editor::dock::controller::DockWindow)>,
}

impl DockSnapshot {
    pub fn capture(dock: &DockState) -> Self {
        use acacia_editor::dock::controller::DockWindow;
        Self {
            floating: dock.floating_panels(),
            extensions: dock.mounted_extension_panels(),
            visible: dock
                .window_menu_entries()
                .into_iter()
                .filter(|entry| dock.is_panel_visible(&entry.id))
                .map(|entry| {
                    let window = if dock.is_floating(&entry.id) {
                        DockWindow::Floating(entry.id.clone())
                    } else {
                        DockWindow::Main
                    };
                    (entry.id, window)
                })
                .collect(),
        }
    }

    pub fn effects(self, dock: &DockState) -> DockEffects {
        let after = Self::capture(dock);
        let mut reset_input = Vec::new();
        for (panel, window) in &self.visible {
            if !after.visible.contains(&(panel.clone(), window.clone()))
                && !reset_input.contains(window)
            {
                reset_input.push(window.clone());
            }
        }
        DockEffects {
            create_windows: added(&self.floating, &after.floating),
            close_windows: added(&after.floating, &self.floating),
            open_extensions: added(&self.extensions, &after.extensions),
            close_extensions: added(&after.extensions, &self.extensions),
            reset_input,
        }
    }
}

fn added(before: &[String], after: &[String]) -> Vec<String> {
    after
        .iter()
        .filter(|id| !before.contains(id))
        .cloned()
        .collect()
}

#[cfg(test)]
#[path = "tests/dock_windows.rs"]
mod tests;
