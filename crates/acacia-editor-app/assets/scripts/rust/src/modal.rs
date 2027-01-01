use super::*;

impl EditorShell {
    /// Queued actions can predate the modal's first rendered frame. Gate them
    /// before any panel handler, including actions from another editor window.
    pub(super) fn modal_event(
        &mut self,
        event: &UIEvent,
        cx: &mut ScriptCtx,
        session: &SessionHandle,
        metrics: Option<acacia_editor_host::render_coordinator::tick::EditorSurfaceMetrics>,
    ) -> Option<Result<(), crate::actions::ShellActionError>> {
        if let Some(mut platform) = cx.resource_mut::<EditorPlatform>() {
            if platform.dialog_open {
                return Some(Ok(()));
            }
            if platform.new_project.open {
                self.projects.handle(event, &mut platform);
                let action = match event.event_type() {
                    "command" => event.as_command().map(|command| command.command),
                    // Slint's name field creates on Enter (`new_project_dialog.slint`
                    // 70-73).
                    "submit" if event.authored_id() == "new-project-name" => {
                        Some(acacia_ui_api::UIActionId::from_name("--new-project-confirm"))
                    }
                    _ => None,
                };
                if let Some(action) = action.filter(|action| {
                    ["--new-project-cancel", "--new-project-confirm", "--new-project-browse"]
                        .iter()
                        .any(|name| acacia_ui_api::UIActionId::from_name(name) == *action)
                }) {
                    projects::Projects::command(action, event.window(), &mut platform, session);
                }
                return Some(Ok(()));
            }
            if platform.rename_project.open {
                self.projects.handle(event, &mut platform);
                let action = match event.event_type() {
                    "command" => event.as_command().map(|command| command.command),
                    "submit" if event.authored_id() == "rename-project-name" => {
                        Some(acacia_ui_api::UIActionId::from_name("--rename-project-confirm"))
                    }
                    _ => None,
                };
                if let Some(action) = action.filter(|action| {
                    ["--rename-project-cancel", "--rename-project-confirm"]
                        .iter()
                        .any(|name| acacia_ui_api::UIActionId::from_name(name) == *action)
                }) {
                    projects::Projects::command(action, event.window(), &mut platform, session);
                }
                return Some(Ok(()));
            }
        }
        let doc = cx.ui_document(cx.entity());
        let palette = self.palette.handle_event(event, &doc);
        if let Some(result) = palette {
            if let crate::command_palette::PaletteEvent::Activate(target) = result {
                self.execute_palette_target(
                    target,
                    cx,
                    session,
                    Some(acacia_core::engine::window_id_from_raw(event.window())),
                    metrics,
                );
            }
            return Some(Ok(()));
        }
        if self.inspector.take_picker_build(event, session) {
            return self.command(
                acacia_ui_api::UIActionId::from_name("--build-scripts"),
                cx,
                session,
                metrics,
            );
        }
        self.inspector
            .picker_open()
            .then(|| self.inspector.handle(event, session, &doc).unwrap_or(Ok(())))
    }
}
