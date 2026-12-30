use std::path::Path;

use acacia_editor_play::{
    LiveNodeEdit, NavBakeParams, NavBakeReport, PlayError, PlayInput, PlayInputState, PlayModeBackend,
    PlaySessionStart, PlayStepResult, PlayUICanvasSnapshot, PlayViewport, PlayWorldDiff, PlayWorldQuery, PresentTarget,
    RenderedFrame, ScriptReloadResult, SharedFrameSlots,
};
use acacia_inspection::{
    InspectionReply, InspectionRequest, InspectionTransport, InspectionUnavailable, PlaySessionId,
};
use acacia_node::{NodeData, NodeFile};
use acacia_scripting_ffi::ffi::debug::set_current_frame;

use super::{
    RuntimePlayBackend, failed_loads, launch_values, live_world, logs, nav_mesh, node_hierarchy, offscreen_render,
    play_ui, presenter, project_config, script_command, script_reload, session_extension, world_node,
};

impl PlayModeBackend for RuntimePlayBackend {
    fn set_viewport(&mut self, requested: PlayViewport) -> Result<(), PlayError> {
        self.ensure_drivable()?;
        self.viewport = PlayViewport {
            width: requested.width.max(1),
            height: requested.height.max(1),
            ..requested
        };
        self.sync_game_screen();
        Ok(())
    }

    fn set_present(&mut self, present: PresentTarget) -> Result<(), PlayError> {
        self.ensure_drivable()?;

        self.present_into(present)
    }

    fn share_frame_slots(&mut self, slots: SharedFrameSlots) -> Result<(), PlayError> {
        self.ensure_drivable()?;

        {
            self.frame_slots = Some(slots);
            Ok(())
        }
    }

    fn enter(&mut self, start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
        self.enter_with(start, |_| Ok(()))
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        self.ensure_drivable()?;
        let controlled_clock = self.controlled_clock;
        for _ in 0..frames {
            let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
            if let Some(clock) = controlled_clock {
                super::clock::advance(&mut session.app, clock);
            } else {
                acacia_app::engine::TimeState::of_mut(&mut session.app.world.resource_mut::<acacia_app::Time>())
                    .update_before_schedule();
            }
            session_extension::before_frame(session)?;
            // Stamp the frame number so captured logs carry it, then tick.
            if session.scripting.is_some() {
                set_current_frame(session.frame + 1);
            }
            let frame_no = session.frame + 1;
            #[cfg(feature = "project-tests")]
            super::testing::prepare_frame(&mut session.app.world, frame_no);
            // Guard the tick: a panicking script must not abort the editor.
            let outcome = session.app.update_guarded();
            #[cfg(feature = "project-tests")]
            super::testing::capture_logs(&mut session.app.world);
            if let Err(panic) = outcome {
                return Err(self.end_panicked_session(format!("script panic on frame {frame_no}: {}", panic.message)));
            }
            session.frame += 1;
            failed_loads::collect(&mut session.app.world);
        }
        let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
        // The editor shows the frame the last tick drew.
        if frames > 0
            && !session.headless
            && let Some(presenter) = presenter::linked()
        {
            presenter.present(&mut session.app.world)?;
        }
        let logs = logs::drain_session_logs(session);
        Ok(PlayStepResult {
            frame: session.frame,
            logs,
            failed_loads: failed_loads::take(&mut session.app.world),
            published_values: launch_values::take_published(&mut session.app.world),
        })
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.present = None;
        self.frame_slots = None;
        if self.cleanup_pending.is_some() {
            return self.retry_pending_cleanup();
        }
        let Some(mut session) = self.session.take() else {
            return Ok(());
        };
        let scripts_loaded = session.scripting.is_some();
        if let Err(error) = session.app.finish() {
            return Err(self.handle_finish_failure(
                session.app,
                scripts_loaded,
                "play session exit failed".to_string(),
                error,
            ));
        }
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        self.ensure_drivable()?;
        let session = self.session.as_ref().ok_or(PlayError::NotActive)?;
        live_world::snapshot(session)
    }

    fn snapshot_since(&mut self, query: PlayWorldQuery) -> Result<PlayWorldDiff, PlayError> {
        self.ensure_drivable()?;
        let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
        live_world::diff(session, query)
    }

    fn camera_status(&self) -> Option<String> {
        let session = self.session.as_ref().filter(|session| !session.headless)?;
        let screen = self.game_screen();
        Some(super::camera_status::describe(
            &session.app.world,
            screen.width,
            screen.height,
        ))
    }

    fn cursor(&self) -> acacia_editor_play::PlayCursor {
        self.session
            .as_ref()
            .map_or_else(acacia_editor_play::PlayCursor::default, session_extension::cursor)
    }

    fn text_input(&self) -> acacia_editor_play::PlayTextInput {
        self.session.as_ref().map_or_else(
            acacia_editor_play::PlayTextInput::default,
            session_extension::text_input,
        )
    }

    fn ui_canvas_snapshots(&self) -> Result<Vec<PlayUICanvasSnapshot>, PlayError> {
        self.ensure_drivable()?;
        let session = self.session.as_ref().ok_or(PlayError::NotActive)?;
        play_ui::canvas_snapshots(session.world())
    }

    fn input_state_since(
        &mut self,
        query: acacia_editor_play::PlayInputQuery,
    ) -> Result<acacia_editor_play::PlayInputDiff, PlayError> {
        self.ensure_drivable()?;
        let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
        let state = session_extension::input_state(session)?;
        Ok(session.sent_input.diff(query, state))
    }

    fn input_state(&self) -> Result<PlayInputState, PlayError> {
        self.ensure_drivable()?;
        let session = self.session.as_ref().ok_or(PlayError::NotActive)?;
        session_extension::input_state(session)
    }

    fn apply_node(&mut self, node: &NodeData, edit: &LiveNodeEdit) -> Result<(), PlayError> {
        self.ensure_drivable()?;
        let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
        let had_managed_runtime = session.scripting.is_some();
        #[cfg(feature = "native-play")]
        let native_registry = acacia_runtime::NativeScriptHost::registry(&session.app);
        let result = world_node::apply_to_live_world(
            &mut session.app.world,
            node,
            edit,
            #[cfg(feature = "native-play")]
            native_registry.as_deref(),
        );
        let managed_runtime_was_terminated =
            result.is_err() && had_managed_runtime && !acacia_runtime::managed_play_is_loaded(&session.app.world);
        if managed_runtime_was_terminated {
            self.session = None;
        }
        result
    }

    fn delete_nodes(&mut self, ids: &[uuid::Uuid]) -> Result<(), PlayError> {
        self.ensure_drivable()?;
        let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
        node_hierarchy::delete(&mut session.app.world, ids)
    }

    fn duplicate_nodes(&mut self, ids: &[uuid::Uuid]) -> Result<Vec<uuid::Uuid>, PlayError> {
        self.ensure_drivable()?;
        let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
        node_hierarchy::duplicate(&mut session.app.world, ids)
    }

    fn reload_scripts(&mut self, _project_root: &Path) -> Result<ScriptReloadResult, PlayError> {
        self.ensure_drivable()?;
        let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
        let had_managed_runtime = acacia_runtime::managed_play_is_loaded(&session.app.world);
        let result = script_reload::reload_scripts(session);
        let managed_runtime_was_terminated =
            result.is_err() && had_managed_runtime && !acacia_runtime::managed_play_is_loaded(&session.app.world);
        if managed_runtime_was_terminated {
            self.session = None;
        }
        result
    }

    /// Mount the import generation the editor published last. The asset
    /// server compares it with the one it served, so the game's next frame
    /// loads again whatever changed and loses whatever went away.
    fn refresh_imports(&mut self) -> Result<(), PlayError> {
        self.ensure_drivable()?;
        let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
        let presenter = presenter::linked().filter(|_| !session.headless);
        project_config::mount_project_imports(&mut session.app, &session.project_root, presenter)
    }

    fn send_command(&mut self, script: &str, field: &str, value: &str) -> Result<(), PlayError> {
        self.ensure_drivable()?;
        let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
        script_command::send(session, script, field, value)
    }

    fn send_input(&mut self, play_input: PlayInput) -> Result<(), PlayError> {
        self.ensure_drivable()?;
        let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
        session_extension::send_input(session, &play_input)
    }

    fn render_frame(
        &mut self,
        node_file: &NodeFile,
        project_root: &Path,
        width: u32,
        height: u32,
        output: &Path,
    ) -> Result<RenderedFrame, PlayError> {
        self.ensure_drivable()?;
        if self.session.as_ref().is_some_and(|session| session.headless) {
            return Err(presenter::no_picture());
        }
        // A session that presents answers with the frame it drew last, which
        // is the frame the Game View shows.
        if let Some(session) = self.session.as_ref()
            && let Some(presenter) = presenter::linked()
            && let Some(frame) = presenter.save_presented(&session.app.world, width, height, output)?
        {
            return Ok(frame);
        }
        offscreen_render::render_frame(node_file, project_root, width, height, output)
    }

    fn bake_nav_mesh(
        &mut self,
        vertices: &[f32],
        indices: &[u32],
        params: &NavBakeParams,
    ) -> Result<NavBakeReport, PlayError> {
        nav_mesh::bake(vertices, indices, params)
    }

    /// The player settings' target frame rate. A rate that is not positive
    /// leaves the pace to the loop, as the player leaves it to its present mode.
    fn target_frame_rate(&self) -> Option<u32> {
        let session = self.session.as_ref()?;
        let config = session.app.world.get_resource::<acacia_app::PlayerSettings>()?;
        u32::try_from(config.target_frame_rate).ok().filter(|rate| *rate > 0)
    }

    fn inspection_session(&self) -> Option<PlaySessionId> {
        InspectionTransport::session(self)
    }

    fn inspect(&mut self, request: InspectionRequest) -> InspectionReply {
        InspectionTransport::capture(self, request)
    }

    fn inspection_command(&mut self, request: InspectionRequest) -> InspectionReply {
        InspectionTransport::command(self, request)
    }

    fn is_active(&self) -> bool {
        self.session.is_some() || self.cleanup_pending.is_some()
    }

    fn scripts_loaded(&self) -> bool {
        self.session.as_ref().is_some_and(|session| session.scripting.is_some())
            || self
                .cleanup_pending
                .as_ref()
                .is_some_and(|pending| pending.scripts_loaded)
    }
}

impl InspectionTransport for RuntimePlayBackend {
    fn session(&self) -> Option<PlaySessionId> {
        self.session.as_ref().map(|session| session.id)
    }

    fn capture(&mut self, request: InspectionRequest) -> InspectionReply {
        let Some(session) = self.session.as_ref() else {
            return Err(InspectionUnavailable::NoSession);
        };
        session
            .inspection
            .answer_capture(Some(session.id), session.frame, request, &session.app.world)
    }

    fn command(&mut self, request: InspectionRequest) -> InspectionReply {
        let Some(session) = self.session.as_mut() else {
            return Err(InspectionUnavailable::NoSession);
        };
        session
            .inspection
            .answer_command(Some(session.id), session.frame, request, &mut session.app.world)
    }
}
