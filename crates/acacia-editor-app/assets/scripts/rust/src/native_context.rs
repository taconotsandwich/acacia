use acacia_editor_host::session_thread::SessionHandle;
use acacia_script_rs::script::ScriptCtx;
use acacia_ui_api::{UIEventId, UIEventPhase};
use acacia_ui_script::{UIActionEvent, UIPresentationCommands, UIPresentationSnapshot};
use acacia_window::{WindowContextMenuId, WindowId, WindowInputFrames, WindowMenus, Windows};

#[derive(Clone)]
pub(super) struct NativeContext {
    id: WindowContextMenuId,
    window: WindowId,
    popup: &'static str,
}

impl crate::EditorShell {
    pub(super) fn native_context_event(&mut self, event: &UIActionEvent, cx: &mut ScriptCtx) -> bool {
        let native_menus = cx.resource::<WindowMenus>().is_some_and(|menus| menus.native());
        if event.what() == (UIEventId::Press, UIEventPhase::Start) {
            self.switcher_pressed = false;
        }
        if native_menus && event.authored_id() == "project-switcher" {
            match event.what() {
                (UIEventId::Press, UIEventPhase::Start) => {
                    self.switcher_pressed = true;
                    self.pending_native_context = Some(event.clone());
                    return true;
                }
                (UIEventId::Command, UIEventPhase::End) => {
                    let show = !std::mem::take(&mut self.switcher_pressed);
                    if show {
                        self.pending_native_context = Some(event.clone());
                    }
                    return true;
                }
                _ => {}
            }
        }
        if event.what() == (UIEventId::Popup, UIEventPhase::End)
            && self
                .pending_native_context
                .as_ref()
                .is_some_and(|pending| pending.source() == event.source())
        {
            self.pending_native_context = None;
        }
        if event.what() == (UIEventId::Popup, UIEventPhase::End)
            && self
                .native_context
                .as_ref()
                .is_some_and(|active| active.popup == event.authored_id())
        {
            // Closing the authored popup transfers presentation to the OS;
            // preserve the captured command target until its result arrives.
            return true;
        }
        if event.what() != (UIEventId::Popup, UIEventPhase::Start) || !native_menus {
            return false;
        }
        let known_popup = matches!(
            event.authored_id(),
            "hierarchy-menu"
                | "structure-menu"
                | "asset-context"
                | "inspector-component-menu"
                | "inspector-overrides-menu"
                | "inspector-more-menu"
        ) || self
            .panels
            .iter()
            .any(|panel| panel.context_popups().contains(&event.authored_id()));
        if !known_popup {
            return false;
        }
        // PopupOpened can precede the pointer event that captures the edit
        // target. Build the immutable native menu after this input batch.
        self.pending_native_context = Some(event.clone());
        true
    }

    pub(super) fn open_native_context(&mut self, cx: &mut ScriptCtx, session: &SessionHandle) -> bool {
        let Some(event) = self.pending_native_context.take() else {
            return false;
        };
        let popup = match event.authored_id() {
            "hierarchy-menu" => "hierarchy-menu",
            "structure-menu" => "structure-menu",
            "asset-context" => "asset-context",
            "inspector-component-menu" => "inspector-component-menu",
            "inspector-overrides-menu" => "inspector-overrides-menu",
            "inspector-more-menu" => "inspector-more-menu",
            "project-switcher" => "project-switcher-menu",
            authored => {
                let Some(popup) = self
                    .panels
                    .iter()
                    .find_map(|panel| panel.context_popups().iter().copied().find(|popup| *popup == authored))
                else {
                    return false;
                };
                popup
            }
        };
        let snapshot = session.read().snapshot;
        let menu = match popup {
            "hierarchy-menu" => Some(self.hierarchy.menu(&snapshot, &self.authoring)),
            "structure-menu" => Some(self.structure_authoring.menu(&snapshot)),
            "asset-context" => Some(self.asset_actions.menu(&snapshot)),
            "inspector-component-menu" | "inspector-overrides-menu" | "inspector-more-menu" => {
                self.inspector.menus.menu(&snapshot, popup)
            }
            "project-switcher-menu" => Some(crate::menus::model::switcher(&snapshot)),
            _ => {
                let Some(panel) = self
                    .panels
                    .iter_mut()
                    .find(|panel| panel.context_popups().contains(&popup))
                else {
                    return false;
                };
                panel.refresh(session);
                panel.context_menu(popup)
            }
        };
        let Some(menu) = menu else {
            return false;
        };
        let window = WindowId(event.window());
        let scale = cx
            .resource::<Windows>()
            .and_then(|windows| windows.get(window).map(|state| state.scale_factor))
            .unwrap_or(1.0);
        let position = cx
            .resource::<WindowInputFrames>()
            .and_then(|frames| frames.get(window).and_then(|frame| frame.cursor_position()))
            .map(|point| [point[0] as f64 / scale, point[1] as f64 / scale])
            .unwrap_or([0.0, 0.0]);
        let switcher_position = (popup == "project-switcher-menu")
            .then(|| {
                cx.resource::<UIPresentationSnapshot>().and_then(|snapshot| {
                    let rect = snapshot.element(self.elements.get("project-switcher")?)?.rect.get()?;
                    Some([rect.x as f64, (rect.y + rect.height.get()) as f64])
                })
            })
            .flatten();
        let position = switcher_position
            .or_else(|| self.panels.iter().find_map(|panel| panel.context_menu_position(popup)))
            .unwrap_or(position);
        let id = cx
            .resource_mut::<WindowMenus>()
            .and_then(|mut menus| menus.open_context(window, position, menu, false));
        let Some(id) = id else {
            return false;
        };
        self.native_context = Some(NativeContext { id, window, popup });
        if popup != "project-switcher-menu"
            && let Some(mut commands) = cx.resource_mut::<UIPresentationCommands>()
        {
            commands.declare_access(event.source());
            commands.close_popup(event.source());
        }
        true
    }

    pub(super) fn poll_native_context(
        &mut self,
        cx: &mut ScriptCtx,
        session: &SessionHandle,
        window: WindowId,
    ) -> bool {
        let results = cx
            .resource_mut::<WindowMenus>()
            .map(|mut menus| menus.take_context_results(window))
            .unwrap_or_default();
        let mut changed = false;
        for result in results {
            if !self
                .native_context
                .as_ref()
                .is_some_and(|active| active.id == result.id && active.window == window)
            {
                continue;
            }
            let active = self.native_context.take().unwrap();
            let blocked = (active.popup != "project-switcher-menu"
                && session.read().snapshot.play_session_state.is_active())
                || self.inspector.picker_open()
                || cx
                    .resource::<crate::platform::EditorPlatform>()
                    .is_some_and(|platform| platform.dialog_open || platform.new_project.open);
            let result = if blocked && matches!(result.result, Ok(Some(_))) {
                Err("The editor state changed; the menu action was discarded.".to_string())
            } else {
                result.result.map_err(|error| error.to_string())
            };
            let outcome = match result {
                Ok(Some(command)) if active.popup == "project-switcher-menu" => {
                    if self.run_menu_command(&command, cx, session, Some(window), None) {
                        Ok(())
                    } else {
                        Err(crate::actions::ShellActionError::refused(
                            "Unknown project switcher command.",
                        ))
                    }
                }
                Ok(Some(command)) => self.choose_context(cx, session, active.popup, &command),
                result => {
                    match active.popup {
                        "hierarchy-menu" => self.hierarchy.cancel(),
                        "structure-menu" => self.structure_authoring.cancel(),
                        "asset-context" => self.asset_actions.cancel(),
                        "inspector-component-menu" | "inspector-overrides-menu" | "inspector-more-menu" => {
                            self.inspector.menus.cancel();
                        }
                        "project-switcher-menu" => {}
                        popup => {
                            for panel in self.panels.iter_mut() {
                                panel.cancel_context(popup, session);
                            }
                        }
                    }
                    result
                        .map(|_| ())
                        .map_err(crate::actions::ShellActionError::ContextMenuMessage)
                }
            };
            if self.hierarchy.take_component_picker() || self.inspector.menus.take_add_component() {
                self.inspector.open_components();
            }
            self.notifications.report(cx.elapsed(), outcome);
            changed = true;
        }
        changed
    }

    /// Runs `command` from the context menu `popup`, shown by the platform
    /// or by the editor.
    pub(super) fn choose_context(
        &mut self,
        cx: &mut ScriptCtx,
        session: &SessionHandle,
        popup: &str,
        command: &str,
    ) -> Result<(), crate::actions::ShellActionError> {
        use crate::actions::ShellActionError;
        match popup {
            "hierarchy-menu" => self
                .hierarchy
                .choose(command, session)
                .unwrap_or_else(|| Err(ShellActionError::refused("The hierarchy menu has no target."))),
            "structure-menu" => self
                .structure_authoring
                .choose(command, session)
                .unwrap_or_else(|| Err(ShellActionError::refused("Unknown asset structure command."))),
            "inspector-component-menu" | "inspector-overrides-menu" | "inspector-more-menu" => {
                self.inspector.menus.choose(command, session)
            }
            "asset-context" => self.asset_actions.choose(command, session).map(|request| {
                if let Some(request) = request
                    && let Some(mut platform) = cx.resource_mut::<crate::platform::EditorPlatform>()
                {
                    platform.requests.push(request);
                }
            }),
            _ => self
                .panels
                .iter_mut()
                .find_map(|panel| panel.choose_context(popup, command, session))
                .unwrap_or_else(|| Err(ShellActionError::refused("Unknown context menu."))),
        }
    }
}
