//! The keys editor code declares. A `[Shortcut]` runs its command anywhere
//! in the editor, or, given a window, only while that window has focus: the
//! panel that keyboard focus or a pointer press last moved into.

use acacia_core::{Entity, WindowId};
use acacia_editor::dock::controller::DockLeaf;
use acacia_editor_host::{managed_editor::presentation::ShortcutEntry, session_thread::SessionHandle};
use acacia_script_rs::script::ScriptCtx;
use acacia_ui_mount::engine::element_focus_within;
use acacia_window::{WindowInputFrames, WindowKeyPress, WindowMenu, WindowMenuEntry, WindowMenus, Windows};

use crate::{
    EditorShell,
    authoring::EditorAuthoring,
    dock::{DockFrame, EditorDock},
    presentation::shown,
};

/// The panel with focus in one window. Keyboard focus moving into a panel
/// focuses it, and so does a press anywhere in one, as a press anywhere in a
/// Unity editor window focuses that window, even on a button that leaves
/// keyboard focus where it was. The later of the two wins, so window
/// shortcuts and window lifecycle hooks follow the same panel.
#[derive(Default, Clone, PartialEq)]
pub(crate) struct PanelFocus {
    /// The window, while it holds native keyboard focus.
    window: Option<WindowId>,
    /// The retained control holding UI focus, and the panel containing it.
    control: Option<Entity>,
    panel: Option<String>,
    /// Where the last press in a panel landed since keyboard focus moved, in
    /// the dock's coordinates. The panel showing there now has focus, so
    /// switching that pane's tab moves focus to the new tab.
    press: Option<[f32; 2]>,
}

impl PanelFocus {
    /// The panel with focus, if the window is active and `dock` shows it.
    pub(crate) fn panel<'a>(&self, dock: &'a DockFrame) -> Option<&'a str> {
        self.window?;
        let mut shown = dock.leaves.iter().filter(|leaf| !leaf.empty);
        let leaf = match self.press {
            Some(at) => shown.find(|leaf| contains(leaf, at)),
            None => {
                let panel = self.panel.as_deref()?;
                shown.find(|leaf| leaf.selected_panel == panel)
            }
        };
        leaf.map(|leaf| leaf.selected_panel.as_str())
    }
}

fn contains(leaf: &DockLeaf, [x, y]: [f32; 2]) -> bool {
    (leaf.x..leaf.x + leaf.w).contains(&x) && (leaf.y..leaf.y + leaf.h).contains(&y)
}

/// A window binding wins over a global binding, including a disabled binding:
/// disabling its command does not give its chord back to a built-in command.
fn binding<'a>(
    authoring: &'a EditorAuthoring,
    focused: Option<&str>,
    press: &WindowKeyPress,
) -> Option<&'a ShortcutEntry> {
    preferred_binding(authoring, focused, |entry| {
        crate::menus::model::shortcut(&entry.chord).matches(press, cfg!(target_os = "macos"))
    })
}

fn preferred_binding<'a>(
    authoring: &'a EditorAuthoring,
    focused: Option<&str>,
    matches: impl Fn(&ShortcutEntry) -> bool,
) -> Option<&'a ShortcutEntry> {
    let declarations = &authoring.declarations;
    let focused = focused.map(|id| {
        declarations
            .windows
            .iter()
            .find(|window| window.id == id && !window.declaration_id.is_empty())
            .map_or(id, |window| window.declaration_id.as_str())
    });
    let matching = |entry: &&ShortcutEntry| matches(entry);
    let shortcuts = || declarations.shortcuts.iter().filter(matching);
    shortcuts()
        .find(|entry| entry.context.is_some() && entry.context.as_deref() == focused)
        .or_else(|| shortcuts().find(|entry| entry.context.is_none()))
}

fn shortcut_enabled(authoring: &EditorAuthoring, entry: &ShortcutEntry, selected_asset_path: Option<&str>) -> bool {
    if !entry.enabled {
        return false;
    }
    authoring
        .declarations
        .asset_menus
        .iter()
        .find(|asset| asset.command_id == entry.command_id)
        .is_none_or(|asset| asset.matches_asset_path(selected_asset_path))
}

impl EditorShell {
    /// Follows this frame's keyboard focus and pointer presses in `window`.
    /// An inactive window has no focused panel, but keeps the one it had for
    /// when it is active again.
    pub(super) fn observe_panel_focus(&mut self, cx: &ScriptCtx, window: Option<WindowId>) -> bool {
        let previous = self.panel_focus.clone();
        self.panel_focus.window = None;
        let _ = (|| {
            let window = window?;
            let frames = cx.resource::<WindowInputFrames>()?;
            let input = frames.get(window);
            let active = input
                .map(|frame| frame.focused() && !frame.focus_lost())
                .or_else(|| cx.resource::<Windows>()?.get(window).map(|state| state.focused))
                .unwrap_or(false);
            if !active {
                return None;
            }
            let dock = cx.resource::<EditorDock>()?;
            let frame = dock.frames.get(&window.value())?;
            let doc = cx.ui_document(cx.entity());
            let control = doc.active_element().map(|el| el.entity());
            let panel = self.dock.focused_panel(&doc, frame).or_else(|| {
                crate::dock::PANEL_ELEMENTS.iter().find_map(|(panel, name)| {
                    doc.get_element_by_id(name)
                        .filter(|el| el.check_visibility(shown()) && element_focus_within(el))
                        .map(|_| *panel)
                })
            });
            let panel = panel.or_else(|| match &frame.owner {
                acacia_editor::dock::controller::DockWindow::Floating(panel) => Some(panel),
                acacia_editor::dock::controller::DockWindow::Main => None,
            });
            let focus = &mut self.panel_focus;
            focus.window = Some(window);
            if (focus.control, focus.panel.as_deref()) != (control, panel) {
                focus.control = control;
                focus.panel = panel.map(str::to_owned);
                focus.press = None;
            }
            let origin = dock.bounds.get(&window.value())?;
            let scale = cx
                .resource::<Windows>()
                .and_then(|windows| windows.get(window).map(|state| state.scale_factor as f32))
                .unwrap_or(1.0);
            let presses = input?
                .pointers()
                .flat_map(|pointer| pointer.transitions())
                .filter(|edge| edge.pressed && !edge.sample.outside);
            for edge in presses {
                let [x, y] = edge.sample.position;
                let at = [x / scale - origin[0], y / scale - origin[1]];
                if frame.leaves.iter().any(|leaf| !leaf.empty && contains(leaf, at)) {
                    focus.press = Some(at);
                }
            }
            Some(())
        })();
        self.panel_focus != previous
    }

    /// Replace the queued action of each declared chord with its declaration.
    /// The platform may have routed a chord using the preceding frame's menu;
    /// selection here uses the current window context instead. Clicks remain
    /// queued, and a declared menu chord still runs once per press.
    pub(super) fn take_menu_actions(
        &self,
        cx: &mut ScriptCtx,
        session: &SessionHandle,
        window: Option<WindowId>,
        text_focused: bool,
    ) -> (Vec<String>, crate::key_claims::KeyClaims) {
        let Some(window) = window else {
            return (Vec::new(), Default::default());
        };
        let presses = cx
            .resource::<WindowInputFrames>()
            .and_then(|frames| {
                frames
                    .get(window)
                    .filter(|frame| frame.focused() && !frame.focus_lost())
                    .map(|frame| frame.key_presses().to_vec())
            })
            .unwrap_or_default();
        let focused = cx.resource::<EditorDock>().and_then(|dock| {
            dock.frames
                .get(&window.value())
                .and_then(|frame| self.panel_focus.panel(frame))
                .map(str::to_owned)
        });
        let Some(mut menus) = cx.resource_mut::<WindowMenus>() else {
            return (Vec::new(), Default::default());
        };
        let mut queued = menus.take_actions(window);
        let mut claimed = crate::key_claims::KeyClaims::default();
        for press in &presses {
            if queued.iter().any(|action| {
                menus
                    .get(window)
                    .iter()
                    .find_map(|menu| menu.item(action))
                    .filter(|item| item.enabled_for(text_focused))
                    .and_then(|item| item.shortcut.as_ref())
                    .is_some_and(|shortcut| shortcut.matches(press, cfg!(target_os = "macos")))
            }) {
                claimed.claim(press);
            }
        }
        if text_focused || self.menus.popup_open() {
            return (queued, claimed);
        }
        let mut declared = Vec::new();
        let mut selected_asset_path: Option<Option<String>> = None;
        for press in &presses {
            let Some(entry) = binding(&self.authoring, focused.as_deref(), press) else {
                continue;
            };
            claimed.claim(press);
            if let Some(index) = queued.iter().position(|action| {
                menus
                    .get(window)
                    .iter()
                    .find_map(|menu| menu.item(action))
                    .and_then(|item| item.shortcut.as_ref())
                    .is_some_and(|shortcut| shortcut.matches(press, cfg!(target_os = "macos")))
            }) {
                queued.remove(index);
            }
            let selected = selected_asset_path.get_or_insert_with(|| {
                let snapshot = session.read().snapshot;
                acacia_editor::presentation::assets::selected_asset(&snapshot).map(|asset| asset.path.clone())
            });
            if shortcut_enabled(&self.authoring, entry, selected.as_deref()) {
                declared.push(format!("managed:{}", entry.command_id));
            }
        }
        queued.extend(declared);
        (queued, claimed)
    }
}

/// The menu exposes only the winning accelerators. Every shell shares the
/// reporting set, so a tear-off or a menu refresh cannot repeat a warning.
pub(crate) fn configure(
    authoring: &mut EditorAuthoring,
    menus: &mut [WindowMenu],
    focused: Option<&str>,
) -> Vec<String> {
    let mut reports = Vec::new();
    for menu in menus {
        configure_entries(authoring, &mut menu.entries, focused, &mut reports);
    }
    reports
}

fn configure_entries(
    authoring: &mut EditorAuthoring,
    entries: &mut [WindowMenuEntry],
    focused: Option<&str>,
    reports: &mut Vec<String>,
) {
    for entry in entries {
        let item = match entry {
            WindowMenuEntry::Menu(menu) => {
                configure_entries(authoring, &mut menu.entries, focused, reports);
                continue;
            }
            WindowMenuEntry::Item(item) => item,
            _ => continue,
        };
        let Some(shortcut) = item.shortcut.as_ref() else {
            continue;
        };
        let winner = preferred_binding(authoring, focused, |entry| {
            crate::menus::model::shortcut(&entry.chord) == *shortcut
        });
        if let Some(command) = item.id.strip_prefix("managed:") {
            if winner.is_some_and(|entry| entry.command_id != command) {
                item.shortcut = None;
            }
            continue;
        }
        let replaced = winner.is_some();
        for declaration in &authoring.declarations.shortcuts {
            if crate::menus::model::shortcut(&declaration.chord) != *shortcut {
                continue;
            }
            let chord = declaration.chord.to_string();
            if authoring.reported_shortcut_overrides.insert((
                declaration.command_id.clone(),
                declaration.context.clone(),
                chord.clone(),
            )) {
                let context = declaration
                    .context
                    .as_ref()
                    .map(|context| format!(" in '{context}'"))
                    .unwrap_or_default();
                reports.push(format!(
                    "Shortcut '{chord}' for '{}'{} replaces built-in '{}'.",
                    declaration.command_id, context, item.label,
                ));
            }
        }
        if replaced {
            item.shortcut = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_editor_host::managed_editor::{ShortcutChord, presentation::RegisteredWindowView};

    #[test]
    fn a_window_shortcut_applies_to_each_instance_of_its_declaration() {
        let mut authoring = EditorAuthoring::default();
        let chord = ShortcutChord::parse("F8").unwrap();
        let press = WindowKeyPress {
            control_path: chord.control_path(),
            modifiers: Default::default(),
            text_before: 0,
            pointer_sequence: 0,
            key_sequence: 0,
            repeat: false,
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
            binding(&authoring, Some("palette-second"), &press).map(|entry| entry.command_id.as_str()),
            Some("palette.next")
        );
        assert!(binding(&authoring, Some("viewport"), &press).is_none());
    }

    #[test]
    fn extension_filtered_asset_shortcut_is_enabled_only_for_matching_asset_paths() {
        use acacia_editor_host::managed_editor::presentation::ManagedMenuEntry;

        let mut authoring = EditorAuthoring::default();
        let entry = ShortcutEntry {
            command_id: "menu:Assets/Inspect Note".into(),
            chord: ShortcutChord::parse("F9").unwrap(),
            context: None,
            enabled: true,
        };
        authoring.declarations.asset_menus.push(ManagedMenuEntry {
            title: "Assets/Inspect Note".into(),
            command_id: "menu:Assets/Inspect Note".into(),
            unavailable: None,
            enabled: true,
            shortcut: Some(entry.chord.clone()),
            extensions: vec![".txt".into()],
        });

        assert!(!shortcut_enabled(&authoring, &entry, None));
        assert!(!shortcut_enabled(&authoring, &entry, Some("assets/icons/logo.png")));
        assert!(shortcut_enabled(&authoring, &entry, Some("assets/notes/readme.txt")));
        assert!(shortcut_enabled(&authoring, &entry, Some("assets\\notes\\README.TXT")));

        let disabled = ShortcutEntry {
            enabled: false,
            ..entry
        };
        assert!(!shortcut_enabled(
            &authoring,
            &disabled,
            Some("assets/notes/readme.txt")
        ));
    }
}
