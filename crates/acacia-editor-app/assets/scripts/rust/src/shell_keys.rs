//! The keys of an editor window, taken in Slint's order: a menu shortcut,
//! then an open popup, then the editor's shortcut scope, then the focused
//! panel. Declared chords have already claimed their keys before this pass.

use acacia_editor_host::session_thread::SessionHandle;
use acacia_script_rs::ScriptCtx;
use acacia_ui::script::{UiPresentationCommands, UiPresentationSnapshot};
use acacia_window::{WindowId, WindowInputFrames, WindowKeyPress, WindowMenus, Windows};

use crate::{EditorShell, menus::MenuFrame};

impl EditorShell {
    /// Runs this frame's keys and the open menu's timers. Each scope claims
    /// its presses before the focused panel sees the remaining keys.
    pub(super) fn keyboard(
        &mut self,
        cx: &mut ScriptCtx,
        session: &SessionHandle,
        window: Option<WindowId>,
        text_focused: bool,
        mut claimed: crate::key_claims::KeyClaims,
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
        let popup_before = self.menus.popup_open();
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
        #[cfg(feature = "editor-package-acacia-graph")]
        let menu_open = self.menus.is_open();
        let blocked = popup_before | self.menus.take_escaped() | self.menus.popup_open();
        // The graph owns its text palette's keys. Only the menu and selection
        // scopes precede it; the World View must also yield to text input.
        #[cfg(feature = "editor-package-acacia-graph")]
        let shortcut = !claimed.is_empty();
        if blocked || text_focused {
            for press in &presses {
                claimed.claim(press);
            }
        }
        let scope = if blocked || text_focused {
            None
        } else {
            presses.iter().find_map(|press| {
                if claimed.contains(&press.control_path, press.modifiers) {
                    return None;
                }
                scope_key(press).map(|escape| (press, escape))
            })
        };
        #[cfg(feature = "editor-package-acacia-graph")]
        let mut scope_took = false;
        if let Some((press, escape)) = scope {
            let model = session.read().snapshot;
            if !model.play_session_state.is_active() && !model.selected_node_id.is_empty() {
                #[cfg(feature = "editor-package-acacia-graph")]
                {
                    scope_took = true;
                }
                claimed.claim(press);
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
        let (Some(frames), Some(snapshot)) = (
            cx.resource::<WindowInputFrames>(),
            cx.resource::<UiPresentationSnapshot>(),
        ) else {
            return changed;
        };
        let windows = cx.resource::<Windows>();
        let windows = windows.as_deref();
        self.viewport
            .keyboard(&frames, windows, &snapshot, session, &claimed);
        if let Some(result) = self.asset_preview.input(&frames, windows, session) {
            self.notifications.report(now, result);
            changed = true;
        }
        #[cfg(feature = "editor-package-acacia-graph")]
        {
            if !shortcut
                && !scope_took
                && !menu_open
                && let Some(result) = self.graph.keyboard(&frames, windows, &snapshot, session)
            {
                self.notifications.report(now, result);
                changed = true;
            }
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
