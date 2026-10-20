//! The keys editor code declares. A `[Shortcut]` runs its command anywhere
//! in the editor, or, given a window, only while that window has focus: the
//! panel the last pointer press in the window landed in.

use acacia_editor_host::managed_editor::presentation::ShortcutEntry;
use acacia_script_rs::ScriptCtx;
use acacia_window::{
    WindowId, WindowInputFrame, WindowInputFrames, WindowKeyPress, WindowMenu, WindowMenuEntry,
    WindowMenus, Windows,
};

use crate::{
    authoring::EditorAuthoring,
    dock::{DockFrame, EditorDock},
    EditorShell,
};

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
    ) -> bool {
        let previous = self.0;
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
        self.0 != previous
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

/// A window binding wins over a global binding, including a disabled binding:
/// disabling its command does not give its chord back to a built-in command.
fn binding<'a>(
    authoring: &'a EditorAuthoring,
    focused: Option<&str>,
    press: &WindowKeyPress,
) -> Option<&'a ShortcutEntry> {
    let pressed = |entry: &&ShortcutEntry| {
        crate::menus::model::shortcut(&entry.chord).matches(press, cfg!(target_os = "macos"))
    };
    let shortcuts = || authoring.declarations.shortcuts.iter().filter(pressed);
    shortcuts()
        .find(|entry| entry.context.is_some() && entry.context.as_deref() == focused)
        .or_else(|| shortcuts().find(|entry| entry.context.is_none()))
}

impl EditorShell {
    pub(super) fn observe_panel_focus(&mut self, cx: &ScriptCtx, window: Option<WindowId>) -> bool {
        let (Some(window), Some(frames), Some(dock)) = (
            window,
            cx.resource::<WindowInputFrames>(),
            cx.resource::<EditorDock>(),
        ) else {
            return false;
        };
        let (Some(frame), Some(origin)) = (frames.get(window), dock.bounds.get(&window.0)) else {
            return false;
        };
        let windows = cx.resource::<Windows>();
        self.panel_focus.observe(frame, windows.as_deref(), *origin)
    }

    /// Replace the queued action of each declared chord with its declaration.
    /// The platform may have routed a chord using the preceding frame's menu;
    /// selection here uses the current window context instead. Clicks remain
    /// queued, and a declared menu chord still runs once per press.
    pub(super) fn take_menu_actions(
        &self,
        cx: &mut ScriptCtx,
        window: Option<WindowId>,
        text_focused: bool,
    ) -> (Vec<String>, bool) {
        let Some(window) = window else {
            return (Vec::new(), false);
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
                .get(&window.0)
                .and_then(|frame| self.panel_focus.panel(frame))
                .map(str::to_owned)
        });
        let Some(mut menus) = cx.resource_mut::<WindowMenus>() else {
            return (Vec::new(), false);
        };
        let mut queued = menus.take_actions(window);
        if text_focused || self.menus.popup_open() {
            return (queued, false);
        }
        let mut declared = Vec::new();
        let mut claimed = false;
        for press in &presses {
            let Some(entry) = binding(&self.authoring, focused.as_deref(), press) else {
                continue;
            };
            claimed = true;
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
            if entry.enabled {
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
            WindowMenuEntry::Item(item) if !item.id.starts_with("managed:") => item,
            _ => continue,
        };
        let Some(shortcut) = item.shortcut.as_ref() else {
            continue;
        };
        let mut replaced = false;
        for declaration in &authoring.declarations.shortcuts {
            if crate::menus::model::shortcut(&declaration.chord) != *shortcut {
                continue;
            }
            replaced |= declaration.context.is_none() || declaration.context.as_deref() == focused;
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
