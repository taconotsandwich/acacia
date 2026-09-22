use super::*;

impl EditorShell {
    pub(super) fn command(
        &mut self,
        action: acacia_ui_api::UiActionId,
        cx: &mut ScriptCtx,
        session: &SessionHandle,
        metrics: Option<acacia_editor_host::render_coordinator::tick::EditorSurfaceMetrics>,
    ) -> Option<Result<(), String>> {
        let window = cx
            .resource::<UiPresentationSnapshot>()
            .and_then(|snapshot| {
                snapshot
                    .element(self.elements.get("dock-area")?)?
                    .rect
                    .get()
                    .map(|rect| rect.window)
            })
            .unwrap_or(0);
        if cx
            .resource_mut::<EditorPlatform>()
            .is_some_and(|mut platform| {
                projects::Projects::command(action, window, &mut platform, session)
            })
        {
            return Some(Ok(()));
        }
        if cx
            .resource::<EditorPlatform>()
            .is_some_and(|platform| platform.dialog_open || platform.new_project.open)
        {
            return Some(Ok(()));
        }
        if action == acacia_ui_api::UiActionId::from_name("add-component") {
            self.inspector.open_components();
            return Some(Ok(()));
        }
        if cx
            .resource_mut::<EditorPlatform>()
            .is_some_and(|mut platform| platform.command(action))
        {
            return Some(Ok(()));
        }
        if let Some(metrics) = metrics {
            if let Some(result) = cx
                .resource_mut::<EditorWorkflow>()
                .and_then(|mut workflow| workflow.dispatch(action, session, metrics))
            {
                return Some(result);
            }
        }
        self.graph
            .command(action, session)
            .or_else(|| actions::execute(action, session))
    }
}
