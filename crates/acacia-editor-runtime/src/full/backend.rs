use std::path::Path;

use acacia_editor_play::{
    InspectionReply, InspectionRequest, LiveNodeEdit, NavBakeParams, NavBakeReport, PlayError,
    PlayInput, PlayInputState, PlayModeBackend, PlaySessionId, PlayStepResult,
    PlayUiCanvasSnapshot, PlayViewport, PlayWorldDiff, PlayWorldQuery, PresentTarget,
    RenderedFrame, ScriptReloadResult, SharedFrameSlots,
};
use acacia_node::{NodeData, NodeFile};
use acacia_scripting_ffi::ffi::debug::set_current_frame;

use super::{
    RuntimePlayBackend, input, live_world, logs, navmesh, node_hierarchy, offscreen_render,
    project_config, script_command, script_reload, ui_bridge, world_node,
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
        #[cfg(not(feature = "editor-package-acacia-rendering"))]
        {
            let _ = present;
            Err(PlayError::backend(
                "this play backend was built without rendering, so it cannot present frames",
            ))
        }

        #[cfg(feature = "editor-package-acacia-rendering")]
        {
            self.present_into(present)
        }
    }

    fn share_frame_slots(&mut self, slots: SharedFrameSlots) -> Result<(), PlayError> {
        self.ensure_drivable()?;
        #[cfg(not(feature = "editor-package-acacia-rendering"))]
        {
            let _ = slots;
            Err(PlayError::FramesNotShared(
                "this play backend was built without rendering, so it draws no frames to share"
                    .to_string(),
            ))
        }

        #[cfg(feature = "editor-package-acacia-rendering")]
        {
            self.frame_slots = Some(slots);
            Ok(())
        }
    }

    fn enter(
        &mut self,
        node_file: &NodeFile,
        project_root: &Path,
    ) -> Result<PlayStepResult, PlayError> {
        self.enter_with(node_file, project_root, |_| Ok(()))
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        self.ensure_drivable()?;
        let controlled_clock = self.controlled_clock;
        for _ in 0..frames {
            let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
            if let Some(clock) = controlled_clock {
                super::clock::advance(&mut session.app, clock);
            } else {
                session
                    .app
                    .world
                    .resource_mut::<acacia_app::Time>()
                    .update_before_schedule();
            }
            input::apply_pending_input(session)?;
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
                return Err(self.end_panicked_session(format!(
                    "script panic on frame {frame_no}: {}",
                    panic.message
                )));
            }
            session.frame += 1;
        }
        let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
        // The editor shows the frame the last tick drew.
        #[cfg(feature = "editor-package-acacia-rendering")]
        if frames > 0 {
            super::present::present_frame(&mut session.app.world)?;
        }
        let logs = logs::drain_session_logs(session);
        Ok(PlayStepResult {
            frame: session.frame,
            logs,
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

    #[cfg(feature = "editor-package-acacia-rendering")]
    fn camera_status(&self) -> Option<String> {
        let session = self.session.as_ref()?;
        let screen = self.game_screen();
        Some(super::camera_status::describe(
            &session.app.world,
            screen.width,
            screen.height,
        ))
    }

    #[cfg(feature = "editor-package-acacia-window")]
    fn cursor(&self) -> acacia_editor_play::PlayCursor {
        self.session
            .as_ref()
            .map_or_else(acacia_editor_play::PlayCursor::default, |session| {
                super::cursor::requested(&session.app.world)
            })
    }

    #[cfg(feature = "editor-package-acacia-window")]
    fn text_input(&self) -> acacia_editor_play::PlayTextInput {
        self.session
            .as_ref()
            .map_or_else(acacia_editor_play::PlayTextInput::default, |session| {
                super::text_input::requested(&session.app.world)
            })
    }

    fn ui_canvas_snapshots(&self) -> Result<Vec<PlayUiCanvasSnapshot>, PlayError> {
        self.ensure_drivable()?;
        let session = self.session.as_ref().ok_or(PlayError::NotActive)?;
        ui_bridge::canvas_snapshots(session)
    }

    fn input_state_since(
        &mut self,
        query: acacia_editor_play::PlayInputQuery,
    ) -> Result<acacia_editor_play::PlayInputDiff, PlayError> {
        self.ensure_drivable()?;
        let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
        let state = input::debug_state(session)?;
        Ok(session.sent_input.diff(query, state))
    }

    fn input_state(&self) -> Result<PlayInputState, PlayError> {
        self.ensure_drivable()?;
        let session = self.session.as_ref().ok_or(PlayError::NotActive)?;
        input::debug_state(session)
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
        let managed_runtime_was_terminated = result.is_err()
            && had_managed_runtime
            && !acacia_runtime::managed_play_is_loaded(&session.app.world);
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
        let had_managed_runtime = session.scripting.is_some();
        let result = script_reload::reload_scripts(session);
        let managed_runtime_was_terminated = result.is_err()
            && had_managed_runtime
            && !acacia_runtime::managed_play_is_loaded(&session.app.world);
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
        project_config::mount_project_imports(&mut session.app, &session.project_root)
    }

    fn send_command(&mut self, script: &str, field: &str, value: &str) -> Result<(), PlayError> {
        self.ensure_drivable()?;
        let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
        script_command::send(session, script, field, value)
    }

    fn send_input(&mut self, play_input: PlayInput) -> Result<(), PlayError> {
        self.ensure_drivable()?;
        let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
        match play_input {
            PlayInput::KeyLabels(labels) => input::set_key_labels(session, labels),
            PlayInput::Keys(keys) => input::queue_keyboard_held(session, &keys),
            PlayInput::Text(text) => input::queue_keyboard_text(session, &text),
            PlayInput::Pointer { x, y, buttons } => {
                input::queue_pointer_held(session, x, y, &buttons)
            }
            PlayInput::Scroll { x, y } => input::queue_scroll(session, [x, y]),
            PlayInput::MouseMotion { x, y } => input::queue_mouse_motion(session, [x, y]),
            PlayInput::Composition(step) => input::queue_composition(session, &step),
            PlayInput::Gamepad {
                pad,
                control,
                value,
            } => input::queue_gamepad(session, pad, &control, value),
            // A session without a window holds no cursor to free.
            PlayInput::FreeCursor => {
                #[cfg(feature = "editor-package-acacia-window")]
                super::cursor::free(&mut session.app.world);
                Ok(())
            }
        }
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
        // A session that presents answers with the frame it drew last, which
        // is the frame the Game View shows.
        #[cfg(feature = "editor-package-acacia-rendering")]
        if let Some(session) = self.session.as_ref()
            && let Some(frame) =
                super::present::save_presented_frame(&session.app.world, width, height, output)?
        {
            return Ok(frame);
        }
        offscreen_render::render_frame(node_file, project_root, width, height, output)
    }

    fn bake_navmesh(
        &mut self,
        vertices: &[f32],
        indices: &[u32],
        params: &NavBakeParams,
    ) -> Result<NavBakeReport, PlayError> {
        navmesh::bake(vertices, indices, params)
    }

    /// The player settings' target frame rate. A rate that is not positive
    /// leaves the pace to the loop, as it leaves it to vsync in the player.
    fn target_frame_rate(&self) -> Option<u32> {
        let session = self.session.as_ref()?;
        let config = session
            .app
            .world
            .get_resource::<acacia_app::PlayerConfig>()?;
        u32::try_from(config.target_frame_rate)
            .ok()
            .filter(|rate| *rate > 0)
    }

    fn inspection_session(&self) -> Option<PlaySessionId> {
        self.session.as_ref().map(|session| session.id)
    }

    fn inspect(&mut self, request: InspectionRequest) -> InspectionReply {
        self.answer_inspection(request)
    }

    fn inspection_command(&mut self, request: InspectionRequest) -> InspectionReply {
        self.answer_inspection_command(request)
    }

    fn is_active(&self) -> bool {
        self.session.is_some() || self.cleanup_pending.is_some()
    }

    fn scripts_loaded(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|session| session.scripting.is_some())
            || self
                .cleanup_pending
                .as_ref()
                .is_some_and(|pending| pending.scripts_loaded)
    }
}
