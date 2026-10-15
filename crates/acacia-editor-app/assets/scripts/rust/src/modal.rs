use super::*;
use acacia_ui_api::UiActionKind;

impl EditorShell {
    /// Queued actions can predate the modal's first rendered frame. Gate them
    /// before any panel handler, including actions from another editor window.
    pub(super) fn modal_event(
        &mut self,
        event: &UiActionEvent,
        cx: &mut ScriptCtx,
        session: &SessionHandle,
        metrics: Option<acacia_editor_host::render_coordinator::tick::EditorSurfaceMetrics>,
    ) -> Option<Result<(), String>> {
        // Slint's New Project fields let go of the keyboard on Escape
        // (`flat_field.slint` 115-125), and the dialog stays open.
        if event.kind() == UiActionKind::Cancel
            && matches!(
                event.authored_id(),
                "new-project-name" | "new-project-location"
            )
            && cx
                .resource::<EditorPlatform>()
                .is_some_and(|platform| platform.new_project.open && !platform.dialog_open)
        {
            if let Some(mut commands) = cx.resource_mut::<UiPresentationCommands>() {
                commands.clear_focus(event.window());
            }
        }
        if let Some(mut platform) = cx.resource_mut::<EditorPlatform>() {
            if platform.dialog_open {
                return Some(Ok(()));
            }
            if platform.new_project.open {
                projects::Projects::handle(event, &mut platform);
                let action = match (event.kind(), event.payload()) {
                    (UiActionKind::Command, Some(UiActionPayloadData::Command(command))) => {
                        Some(command.action)
                    }
                    // Slint's name field creates on Enter (`new_project_dialog.slint`
                    // 70-73).
                    (UiActionKind::Submit, _) if event.authored_id() == "new-project-name" => {
                        Some(acacia_ui_api::UiActionId::from_name("new-project-confirm"))
                    }
                    _ => None,
                };
                if let Some(action) = action.filter(|action| {
                    [
                        "new-project-cancel",
                        "new-project-confirm",
                        "new-project-browse",
                    ]
                    .iter()
                    .any(|name| acacia_ui_api::UiActionId::from_name(name) == *action)
                }) {
                    projects::Projects::command(action, event.window(), &mut platform, session);
                }
                return Some(Ok(()));
            }
        }
        if let Some(mut workflow) = cx.resource_mut::<EditorWorkflow>() {
            if workflow.rebuild.is_some() {
                if let (Some(UiActionPayloadData::Command(command)), Some(metrics)) =
                    (event.payload(), metrics)
                {
                    if ["rebuild", "play-anyway", "cancel-rebuild"]
                        .iter()
                        .any(|name| acacia_ui_api::UiActionId::from_name(name) == command.action)
                    {
                        return workflow.dispatch(command.action, session, metrics);
                    }
                }
                return Some(Ok(()));
            }
        }
        if self.inspector.take_picker_build(event, session) {
            return self.command(
                acacia_ui_api::UiActionId::from_name("build-scripts"),
                cx,
                session,
                metrics,
            );
        }
        self.inspector.picker_open().then(|| {
            cx.resource_mut::<UiPresentationCommands>()
                .and_then(|mut commands| {
                    self.inspector
                        .handle(event, session, &self.elements, &mut commands)
                })
                .unwrap_or(Ok(()))
        })
    }
}
