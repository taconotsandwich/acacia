//! The keys editor code declares. A `[Shortcut]` runs its command anywhere
//! in the editor, or, given a window, only while that window has focus: the
//! panel the last pointer press in the window landed in.

use acacia_editor_host::managed_editor::presentation::ShortcutEntry;
use acacia_window::{WindowInputFrame, WindowKeyPress, Windows};

use crate::{authoring::EditorAuthoring, dock::DockFrame};

/// Where the last pointer press in this window landed, in its dock's
/// coordinates. The panel showing there now has focus, so switching a
/// pane's tab moves focus to the new tab.
#[derive(Default, Clone)]
pub(crate) struct PanelFocus(Option<[f32; 2]>);

impl PanelFocus {
    /// Follows this frame's pointer presses inside the dock at `origin`.
    pub(crate) fn observe(
        &mut self,
        frame: &WindowInputFrame,
        windows: Option<&Windows>,
        origin: [f32; 4],
    ) {
        let scale = windows
            .and_then(|windows| windows.get(frame.window()))
            .map_or(1.0, |state| state.scale_factor as f32);
        let presses = frame
            .pointers()
            .flat_map(|pointer| pointer.transitions())
            .filter(|edge| edge.pressed && !edge.sample.outside);
        for edge in presses {
            let [x, y] = edge.sample.position;
            self.0 = Some([x / scale - origin[0], y / scale - origin[1]]);
        }
    }

    /// The panel with focus in `dock`, if a press landed in one.
    pub(crate) fn panel<'a>(&self, dock: &'a DockFrame) -> Option<&'a str> {
        let [x, y] = self.0?;
        dock.leaves
            .iter()
            .find(|leaf| {
                !leaf.empty
                    && (leaf.x..leaf.x + leaf.w).contains(&x)
                    && (leaf.y..leaf.y + leaf.h).contains(&y)
            })
            .map(|leaf| leaf.selected_panel.as_str())
    }
}

/// The commands the declared shortcuts among `presses` run. One limited to
/// the focused window comes before an editor-wide one; an editor-wide one
/// that a menu item carries is left to the menu, which runs it; a disabled
/// command's shortcut does nothing.
pub(crate) fn commands(
    authoring: &EditorAuthoring,
    focused: Option<&str>,
    presses: &[WindowKeyPress],
) -> Vec<String> {
    let declarations = &authoring.declarations;
    let focused = focused.map(|id| {
        declarations
            .windows
            .iter()
            .find(|window| window.id == id && !window.declaration_id.is_empty())
            .map_or(id, |window| window.declaration_id.as_str())
    });
    let on_menu = |command: &str| {
        declarations
            .menus
            .iter()
            .chain(&declarations.asset_menus)
            .any(|entry| entry.command_id == command && entry.shortcut.is_some())
    };
    presses
        .iter()
        .filter_map(|press| {
            let pressed = |entry: &&ShortcutEntry| {
                crate::menus::model::shortcut(&entry.chord)
                    .matches(press, cfg!(target_os = "macos"))
            };
            let shortcuts = || declarations.shortcuts.iter().filter(pressed);
            shortcuts()
                .find(|entry| entry.context.is_some() && entry.context.as_deref() == focused)
                .or_else(|| {
                    shortcuts().find(|entry| entry.context.is_none() && !on_menu(&entry.command_id))
                })
                .filter(|entry| entry.enabled)
                .map(|entry| entry.command_id.clone())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_editor_host::managed_editor::{presentation::RegisteredWindowView, ShortcutChord};

    #[test]
    fn a_window_shortcut_applies_to_each_instance_of_its_declaration() {
        let mut authoring = EditorAuthoring::default();
        let chord = ShortcutChord::parse("F8").unwrap();
        let press = WindowKeyPress {
            control_path: chord.control_path(),
            modifiers: Default::default(),
            text_before: 0,
            pointer_sequence: 0,
        };
        authoring.declarations.shortcuts.push(ShortcutEntry {
            command_id: "palette.next".into(),
            chord,
            context: Some("palette".into()),
            enabled: true,
        });
        authoring.declarations.windows.push(RegisteredWindowView {
            id: "palette-second".into(),
            declaration_id: "palette".into(),
            ..Default::default()
        });
        assert_eq!(
            commands(
                &authoring,
                Some("palette-second"),
                std::slice::from_ref(&press)
            ),
            vec!["palette.next"]
        );
        assert!(commands(&authoring, Some("viewport"), &[press]).is_empty());
    }
}
