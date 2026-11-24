use super::*;

impl EditorShell {
    pub(super) fn menu_actions(
        &mut self,
        cx: &mut ScriptCtx,
        session: &SessionHandle,
        window: Option<acacia_window::WindowId>,
        text_focused: bool,
        metrics: Option<acacia_editor_host::render_coordinator::tick::EditorSurfaceMetrics>,
    ) -> (bool, crate::key_claims::KeyClaims) {
        let (actions, claimed) = self.take_menu_actions(cx, window, text_focused);
        let mut changed = false;
        for action in actions {
            if cx
                .resource::<EditorPlatform>()
                .is_some_and(|platform| platform.dialog_open || platform.new_project.open)
                || self.inspector.picker_open()
            {
                continue;
            }
            if let Some(result) = authoring::execute(&action, session) {
                self.notifications.report(cx.elapsed(), result);
                changed = true;
                continue;
            }
            if let Some(path) = action.strip_prefix("recent:") {
                if let Some(mut platform) = cx.resource_mut::<EditorPlatform>()
                    && !platform.dialog_open
                    && !platform.new_project.open
                {
                    platform
                        .requests
                        .push(platform::PlatformRequest::OpenRecentProject(path.into()));
                }
                changed = true;
                continue;
            }
            if let Some(window) = window {
                let dock_action = action
                    .strip_prefix("panel:")
                    .map(|panel| dock::DockAction::Toggle(panel.into()))
                    .or_else(|| (action == "reset-layout").then_some(dock::DockAction::Reset));
                if let Some(action) = dock_action {
                    if let Some(mut dock) = cx.resource_mut::<EditorDock>() {
                        dock.requests.push(dock::DockRequest {
                            window: window.0,
                            action,
                        });
                    }
                    changed = true;
                    continue;
                }
            }
            if let Some(result) = self.command(
                acacia_ui_api::UiActionId::from_name(&action),
                cx,
                session,
                metrics,
            ) {
                self.notifications.report(cx.elapsed(), result);
                changed = true;
            }
        }
        (changed, claimed)
    }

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
        if action == acacia_ui_api::UiActionId::from_name("save") {
            // Slint posts every save's outcome as a main window toast
            // (`app/project_actions/world.rs` 58-71). The session's failure
            // already reads "Save failed: ...", so it is not prefixed again.
            use acacia_editor_host::notifications::{EditorNotification, NotificationKind};
            let notification = match actions::execute(action, session)? {
                Ok(()) => EditorNotification {
                    kind: NotificationKind::Info,
                    message: "World saved".into(),
                },
                Err(message) => EditorNotification {
                    kind: NotificationKind::Error,
                    message,
                },
            };
            if let Some(mut platform) = cx.resource_mut::<EditorPlatform>() {
                platform.notifications.push(notification);
            }
            if let Some(mut commands) = cx.resource_mut::<UiPresentationCommands>() {
                self.follow_up.request(
                    &mut commands,
                    "the save notification shows on the next frame",
                );
            }
            return Some(Ok(()));
        }
        if action == acacia_ui_api::UiActionId::from_name("add-component") {
            self.inspector.open_components();
            return Some(Ok(()));
        }
        // The inspector's asset band opens and reimports the selected asset,
        // as the asset menu's items of the same name do.
        for (name, key) in [
            ("inspector-open-asset", "asset-open"),
            ("inspector-reimport-asset", "asset-reimport"),
        ] {
            if action == acacia_ui_api::UiActionId::from_name(name) {
                return Some(asset_actions::execute(key, session).map(|request| {
                    if let (Some(request), Some(mut platform)) =
                        (request, cx.resource_mut::<EditorPlatform>())
                    {
                        platform.requests.push(request);
                    }
                }));
            }
        }
        if cx
            .resource_mut::<EditorPlatform>()
            .is_some_and(|mut platform| platform.command(action))
        {
            return Some(Ok(()));
        }
        if action == acacia_ui_api::UiActionId::from_name("open-build") {
            let snapshot = session.read();
            let capabilities =
                acacia_editor::project_capabilities::editor_package_capabilities_for_project(
                    std::path::Path::new(&snapshot.snapshot.project_path),
                );
            if capabilities.can_open_build_window
                && !snapshot.snapshot.play_session_state.is_active()
                && !cx
                    .resource::<EditorWorkflow>()
                    .is_some_and(|workflow| workflow.is_building)
            {
                session.with_session(|session| session.presentation_mut().build.error.clear());
                if let Some(mut dock) = cx.resource_mut::<EditorDock>() {
                    dock.requests.push(dock::DockRequest {
                        window,
                        action: dock::DockAction::Select("build".into()),
                    });
                }
            }
            return Some(Ok(()));
        }
        if let Some(result) = cx
            .resource_mut::<EditorWorkflow>()
            .and_then(|mut workflow| build::command(action, session, &mut workflow))
        {
            return Some(result);
        }
        if let Some(metrics) = metrics
            && let Some(result) = cx
                .resource::<EditorWorkflow>()
                .and_then(|workflow| workflow.dispatch(action, session, metrics))
        {
            return Some(result);
        }
        if let Some(result) = tree_input::command(action, session) {
            return Some(result);
        }
        #[cfg(feature = "editor-package-acacia-graph")]
        {
            if let Some(result) = self.graph.command(action, session) {
                return Some(result);
            }
        }
        actions::execute(action, session)
    }
}
