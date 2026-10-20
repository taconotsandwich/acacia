//! The keys of an editor window, taken in Slint's order: a menu shortcut,
//! then an open popup, then the editor's shortcut scope, then a shortcut
//! editor code declares, then the focused panel.

use acacia_editor_host::session_thread::SessionHandle;
use acacia_script_rs::ScriptCtx;
use acacia_ui::script::{UiPresentationCommands, UiPresentationSnapshot};
use acacia_window::{WindowId, WindowInputFrames, WindowKeyPress, WindowMenus, Windows};

use crate::{dock::EditorDock, menus::MenuFrame, EditorShell};

impl EditorShell {
    /// Runs this frame's keys and the open menu's timers. `shortcut` says a
    /// menu shortcut took this frame's key, which nothing else then sees.
    pub(super) fn keyboard(
        &mut self,
        cx: &mut ScriptCtx,
        session: &SessionHandle,
        window: Option<WindowId>,
        text_focused: bool,
        shortcut: bool,
    ) -> bool {
        let now = cx.elapsed();
        let canvas = cx.entity();
        let (presses, moved) = window
            .and_then(|window| {
                let frames = cx.resource::<WindowInputFrames>()?;
                let frame = frames.get(window)?;
                // Every press, auto-repeats included, as Slint delivers each
                // repeat as another `KeyPressed`.
                let presses: Vec<WindowKeyPress> = if frame.focused() && !frame.focus_lost() {
                    frame.key_presses().to_vec()
                } else {
                    Vec::new()
                };
                let moved = frame.pointers().any(|pointer| pointer.moved());
                Some((presses, moved))
            })
            .unwrap_or_default();
        if let (Some(window), Some(frames), Some(dock)) = (
            window,
            cx.resource::<WindowInputFrames>(),
            cx.resource::<EditorDock>(),
        ) {
            if let (Some(frame), Some(origin)) = (frames.get(window), dock.bounds.get(&window.0)) {
                let windows = cx.resource::<Windows>();
                self.panel_focus.observe(frame, windows.as_deref(), *origin);
            }
        }
        let focus_changed = self.update_window_focus(cx, session, window);
        let focused = cx
            .resource::<UiPresentationSnapshot>()
            .and_then(|snapshot| {
                snapshot
                    .documents()
                    .iter()
                    .find(|document| document.canvas == canvas)
                    .and_then(|document| document.focused.get())
            });
        let mut changed = focus_changed
            | cx.resource_mut::<UiPresentationCommands>()
                .is_some_and(|mut commands| {
                    self.menus.frame(
                        MenuFrame {
                            now,
                            presses: &presses,
                            moved,
                            focused,
                        },
                        &self.elements,
                        &mut commands,
                    )
                });
        if let Some(window) = window {
            let playing = session.read().snapshot.play_session_state.is_active();
            let live = cx
                .resource::<UiPresentationSnapshot>()
                .is_some_and(|snapshot| {
                    crate::viewport::game_view::GameView::live(&snapshot, &self.elements)
                });
            if let Some(mut commands) = cx.resource_mut::<UiPresentationCommands>() {
                self.viewport.game.focus_play(
                    &mut commands,
                    &self.elements,
                    window.0,
                    focused,
                    playing,
                    live,
                );
            }
            self.run_menu_item(cx, session, window);
        }
        // An open popup takes the keys, and the Escape that closed one is
        // spent, as Slint hands keys to the popup before the window.
        let menu_open = self.menus.is_open();
        let blocked = self.menus.take_escaped() | self.menus.popup_open();
        let scope = if shortcut || blocked || text_focused {
            None
        } else {
            presses.iter().find_map(scope_key)
        };
        let mut scope_took = false;
        if let Some(escape) = scope {
            let model = session.read().snapshot;
            if !model.play_session_state.is_active() && !model.selected_node_id.is_empty() {
                scope_took = true;
                if let Some(result) = session.command(move |session| {
                    if escape {
                        session.clear_selection()
                    } else {
                        session.delete_node_selection()
                    }
                }) {
                    self.notifications
                        .report(now, crate::actions::result(result));
                }
                changed = true;
            }
        }
        let declared = match window {
            Some(window) if !shortcut && !blocked && !text_focused && !scope_took => {
                let dock = cx.resource::<EditorDock>();
                let focused = dock
                    .as_deref()
                    .and_then(|dock| dock.frames.get(&window.0))
                    .and_then(|frame| self.panel_focus.panel(frame));
                crate::extension_keys::commands(&self.authoring, focused, &presses)
            }
            _ => Vec::new(),
        };
        let declared_took = !declared.is_empty();
        for command in declared {
            if let Some(result) = crate::authoring::execute(&format!("managed:{command}"), session)
            {
                self.notifications.report(now, result);
            }
            changed = true;
        }
        let escape_used = blocked || (scope_took && scope == Some(true));
        let (Some(frames), Some(snapshot)) = (
            cx.resource::<WindowInputFrames>(),
            cx.resource::<UiPresentationSnapshot>(),
        ) else {
            return changed;
        };
        let windows = cx.resource::<Windows>();
        let windows = windows.as_deref();
        self.viewport
            .keyboard(&frames, windows, &snapshot, session, escape_used);
        let mut results = vec![self.asset_preview.input(&frames, windows, session)];
        if !shortcut && !scope_took && !declared_took && !menu_open {
            results.push(self.graph.keyboard(&frames, windows, &snapshot, session));
        }
        for result in results.into_iter().flatten() {
            self.notifications.report(now, result);
            changed = true;
        }
        changed
    }

    /// Runs the context menu item chosen this frame, and hands the bar menu
    /// item chosen to the window's menus, which run it on the next update,
    /// and asks for that update.
    pub(super) fn run_menu_item(
        &mut self,
        cx: &mut ScriptCtx,
        session: &SessionHandle,
        window: WindowId,
    ) {
        if let Some((popup, command)) = self.menus.take_chosen() {
            let outcome = self.choose_context(cx, session, popup, &command);
            if self.hierarchy.take_component_picker() {
                self.inspector.open_components();
            }
            self.notifications.report(cx.elapsed(), outcome);
        }
        let Some((action, text_focused)) = self.menus.take_action() else {
            return;
        };
        if let Some(mut menus) = cx.resource_mut::<WindowMenus>() {
            menus.activate(window, &action, text_focused);
        }
        if let Some(mut commands) = cx.resource_mut::<UiPresentationCommands>() {
            self.follow_up
                .request(&mut commands, "a chosen menu action runs on the next frame");
        }
    }
}

/// The keys of Slint's `EditorShortcutScope`: Delete or Backspace, Shift
/// allowed, delete the world selection, and a bare Escape clears it (`true`).
fn scope_key(key: &WindowKeyPress) -> Option<bool> {
    let modifiers = &key.modifiers;
    if modifiers.control || modifiers.meta || modifiers.alt {
        return None;
    }
    match key.control_path.as_str() {
        "Keyboard/Delete" | "Keyboard/Backspace" => Some(false),
        "Keyboard/Escape" if !modifiers.shift => Some(true),
        _ => None,
    }
}
