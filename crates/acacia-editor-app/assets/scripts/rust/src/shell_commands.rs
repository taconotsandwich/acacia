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
                || self.palette.is_open()
                || self.inspector.picker_open()
            {
                continue;
            }
            changed |= self.run_menu_command(&action, cx, session, window, metrics);
        }
        (changed, claimed)
    }

    pub(super) fn run_menu_command(
        &mut self,
        action: &str,
        cx: &mut ScriptCtx,
        session: &SessionHandle,
        window: Option<acacia_window::WindowId>,
        metrics: Option<acacia_editor_host::render_coordinator::tick::EditorSurfaceMetrics>,
    ) -> bool {
        if let Some(result) = authoring::execute(action, session) {
            self.notifications.report(cx.elapsed(), result);
            return true;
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
            return true;
        }
        if action == "command-palette" {
            self.open_command_palette(cx, session, window.map_or(0, |id| id.0));
            return true;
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
                return true;
            }
        }
        if let Some(result) = self.command(
            acacia_ui_api::UIActionId::from_name(&format!("--{action}")),
            cx,
            session,
            metrics,
        ) {
            self.notifications.report(cx.elapsed(), result);
            return true;
        }
        false
    }

    pub(super) fn execute_palette_target(
        &mut self,
        target: crate::command_palette::PaletteTarget,
        cx: &mut ScriptCtx,
        session: &SessionHandle,
        window: Option<acacia_window::WindowId>,
        metrics: Option<acacia_editor_host::render_coordinator::tick::EditorSurfaceMetrics>,
    ) {
        match target {
            crate::command_palette::PaletteTarget::Command(action) => {
                self.run_menu_command(&action, cx, session, window, metrics);
            }
            crate::command_palette::PaletteTarget::Panel(panel) => {
                if let Some(mut dock) = cx.resource_mut::<EditorDock>() {
                    dock.requests.push(dock::DockRequest {
                        window: window.map_or(0, |id| id.0),
                        action: dock::DockAction::Select(panel),
                    });
                }
            }
            crate::command_palette::PaletteTarget::Node(node) => {
                if let Some(result) = session.command(move |session| session.select_node(&node)) {
                    self.notifications.report(cx.elapsed(), actions::result(result));
                }
            }
            crate::command_palette::PaletteTarget::Asset(asset) => {
                if let Some(result) = session.command(move |session| session.select_asset(&asset)) {
                    self.notifications.report(cx.elapsed(), actions::result(result));
                }
            }
        }
    }

    fn open_command_palette(&mut self, cx: &mut ScriptCtx, session: &SessionHandle, window: u64) {
        if cx
            .resource::<EditorPlatform>()
            .is_some_and(|platform| platform.dialog_open || platform.new_project.open)
            || self.inspector.picker_open()
        {
            return;
        }
        let dock_frame = cx
            .resource::<EditorDock>()
            .and_then(|dock| dock.frames.get(&window).cloned());
        let snapshot = session.read();
        let mut fallback;
        let menus = if self.menus.entries().is_empty() {
            fallback = menus::model::build(
                &snapshot.snapshot,
                &self.workflow,
                dock_frame.as_ref(),
                &self.authoring,
                self.native_menus,
            );
            if self.native_menus {
                fallback.insert(0, menus::model::application_menu());
            }
            &fallback
        } else {
            self.menus.entries()
        };
        self.palette
            .open(&snapshot.snapshot, menus, dock_frame.as_ref(), &self.authoring);
    }

    pub(super) fn command(
        &mut self,
        action: acacia_ui_api::UIActionId,
        cx: &mut ScriptCtx,
        session: &SessionHandle,
        metrics: Option<acacia_editor_host::render_coordinator::tick::EditorSurfaceMetrics>,
    ) -> Option<Result<(), crate::actions::ShellActionError>> {
        let doc = cx.ui_document(cx.entity());
        let window = acacia_ui_mount::engine::document_window(&doc).unwrap_or(0);
        if cx
            .resource_mut::<EditorPlatform>()
            .is_some_and(|mut platform| projects::Projects::command(action, window, &mut platform, session))
        {
            return Some(Ok(()));
        }
        if cx
            .resource::<EditorPlatform>()
            .is_some_and(|platform| platform.dialog_open || platform.new_project.open)
        {
            return Some(Ok(()));
        }
        if action == acacia_ui_api::UIActionId::from_name("--save") {
            // Slint posts every save's outcome as a main window toast
            // (`app/project_actions/world.rs` 58-71). The session's failure
            // already reads "Save failed: ...", so it is not prefixed again.
            use acacia_editor_host::notifications::{EditorNotification, NotificationKind};
            let notification = match actions::execute(action, session)? {
                Ok(()) => EditorNotification {
                    kind: NotificationKind::Info,
                    message: "World saved".into(),
                },
                Err(error) => EditorNotification {
                    kind: NotificationKind::Error,
                    message: error.to_string(),
                },
            };
            if let Some(mut platform) = cx.resource_mut::<EditorPlatform>() {
                platform.notifications.push(notification);
            }
            self.follow_up
                .request(&doc, "the save notification shows on the next frame");
            return Some(Ok(()));
        }
        if action == acacia_ui_api::UIActionId::from_name("--add-component") {
            self.inspector.open_components();
            return Some(Ok(()));
        }
        // The inspector's asset band opens and reimports the selected asset,
        // as the asset menu's items of the same name do.
        for (name, key) in [
            ("--inspector-open-asset", "asset-open"),
            ("--inspector-reimport-asset", "asset-reimport"),
        ] {
            if action == acacia_ui_api::UIActionId::from_name(name) {
                return Some(asset_actions::execute(key, session).map(|request| {
                    if let (Some(request), Some(mut platform)) = (request, cx.resource_mut::<EditorPlatform>()) {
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
        if action == acacia_ui_api::UIActionId::from_name("--command-palette") {
            self.open_command_palette(cx, session, window);
            return Some(Ok(()));
        }
        if action == acacia_ui_api::UIActionId::from_name("--open-notifications") {
            self.notifications.clear_unread();
            if let Some(mut dock) = cx.resource_mut::<EditorDock>() {
                dock.requests.push(dock::DockRequest {
                    window,
                    action: dock::DockAction::Select("log".into()),
                });
            }
            return Some(Ok(()));
        }
        if action == acacia_ui_api::UIActionId::from_name("--open-build") {
            let snapshot = session.read();
            let capabilities = acacia_editor::project_capabilities::editor_package_capabilities_for_project(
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
        if action == acacia_ui_api::UIActionId::from_name("--play-plan") {
            return Some(if self.plans.ask(&doc) {
                Ok(())
            } else {
                Err(crate::actions::ShellActionError::refused(
                    "The play plan is chosen beside the Play button, which this window does not show.",
                ))
            });
        }
        for (name, direction) in [
            ("--next-game", play_games::Direction::Next),
            ("--previous-game", play_games::Direction::Previous),
        ] {
            if action == acacia_ui_api::UIActionId::from_name(name) {
                return Some(self.viewport.game.show_beside(session, direction));
            }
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
        if let Some(result) = self.panels.iter_mut().find_map(|panel| panel.command(action, session)) {
            return Some(result);
        }
        actions::execute(action, session)
    }
}
