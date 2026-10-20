//! The keys editor code declares. A `[Shortcut]` runs its command anywhere
//! in the editor, or, given a window, only while that window has focus: the
//! panel containing its keyboard focus.

use acacia_editor_host::managed_editor::presentation::ShortcutEntry;
use acacia_script_rs::ScriptCtx;
use acacia_ui::script::UiPresentationSnapshot;
use acacia_ui_api::UiElementId;
use acacia_window::{
    WindowId, WindowInputFrames, WindowKeyPress, WindowMenu, WindowMenuEntry, WindowMenus, Windows,
};

use crate::{
    authoring::EditorAuthoring,
    dock::{DockFrame, EditorDock},
    EditorShell,
};

/// Native keyboard ownership and the retained control holding its UI focus.
#[derive(Default, Clone, PartialEq)]
pub(crate) struct PanelFocus {
    window: Option<WindowId>,
    control: Option<UiElementId>,
    panel: Option<String>,
}

impl PanelFocus {
    /// The panel containing keyboard focus, if it is still shown in `dock`.
    pub(crate) fn panel<'a>(&self, dock: &'a DockFrame) -> Option<&'a str> {
        let panel = self.panel.as_deref()?;
        dock.leaves
            .iter()
            .find(|leaf| !leaf.empty && leaf.selected_panel == panel)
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
    preferred_binding(authoring, focused, |entry| {
        crate::menus::model::shortcut(&entry.chord).matches(press, cfg!(target_os = "macos"))
    })
}

fn preferred_binding<'a>(
    authoring: &'a EditorAuthoring,
    focused: Option<&str>,
    matches: impl Fn(&ShortcutEntry) -> bool,
) -> Option<&'a ShortcutEntry> {
    let matching = |entry: &&ShortcutEntry| matches(entry);
    let shortcuts = || authoring.declarations.shortcuts.iter().filter(matching);
    shortcuts()
        .find(|entry| entry.context.is_some() && entry.context.as_deref() == focused)
        .or_else(|| shortcuts().find(|entry| entry.context.is_none()))
}

impl EditorShell {
    pub(super) fn observe_panel_focus(&mut self, cx: &ScriptCtx, window: Option<WindowId>) -> bool {
        let next = (|| {
            let window = window?;
            let frames = cx.resource::<WindowInputFrames>()?;
            let active = frames
                .get(window)
                .map(|frame| frame.focused() && !frame.focus_lost())
                .or_else(|| {
                    cx.resource::<Windows>()?
                        .get(window)
                        .map(|state| state.focused)
                })
                .unwrap_or(false);
            if !active {
                return None;
            }
            let dock = cx.resource::<EditorDock>()?;
            let frame = dock.frames.get(&window.0)?;
            let snapshot = cx.resource::<UiPresentationSnapshot>()?;
            let control = snapshot
                .documents()
                .iter()
                .find(|document| document.canvas == cx.entity())
                .and_then(|document| document.focused.get());
            let panel = self.dock.focused_panel(&snapshot, frame).or_else(|| {
                crate::dock::PANEL_ELEMENTS
                    .iter()
                    .find_map(|(panel, name)| {
                        snapshot
                            .element(self.elements.get(name)?)
                            .filter(|element| element.visible.get() && element.focus_within.get())
                            .map(|_| *panel)
                    })
            });
            let panel = panel.or_else(|| match &frame.owner {
                acacia_editor::dock::controller::DockWindow::Floating(panel) => Some(panel),
                acacia_editor::dock::controller::DockWindow::Main => None,
            });
            Some(PanelFocus {
                window: Some(window),
                control,
                panel: panel.map(str::to_owned),
            })
        })()
        .unwrap_or_default();
        let changed = self.panel_focus != next;
        self.panel_focus = next;
        changed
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
                .get(&window.0)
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
