use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::{
    play::{
        LiveNodeEdit, NavBakeParams, NavBakeReport, PlayComposition, PlayCursor, PlayError, PlayGamepadValue,
        PlayInput, PlayInputState, PlayLaunchValue, PlayLogLevel, PlayModeBackend, PlaySessionState, PlayTextInput,
        PlayViewport, PlayWorldView, RenderedFrame, ScriptReloadResult, frame_ring::FrameRing,
    },
    session::{EditorCommandResult, EditorRefreshHint, EditorSession},
    state::{ConsoleEntry, ConsoleLevel, EditorPanelSnapshot},
};

use super::{FrameSlotExporter, GameStart, InstanceLog, PlayFrame, PlayInstanceStatus, PlayStatus, SessionPlayError};

impl EditorSession {
    pub fn install_play_backend<B>(&mut self, backend: B) -> Result<(), SessionPlayError>
    where
        B: PlayModeBackend + Send + 'static,
    {
        self.play.install_backend(backend)
    }

    pub fn play_session_state(&self) -> PlaySessionState {
        self.play.state()
    }

    pub fn play_backend_active(&self) -> bool {
        self.play.is_runtime_active()
    }

    pub fn play_status(&self) -> PlayStatus {
        self.play.status()
    }

    pub fn set_console_error_pause_enabled(&mut self, enabled: bool) {
        self.play.set_console_error_pause_enabled(enabled);
    }

    pub fn set_console_collapse_enabled(&mut self, enabled: bool) {
        self.play.set_console_collapse_enabled(enabled);
    }

    pub fn console_collapse_enabled(&self) -> bool {
        self.play.collapse_console_entries()
    }

    pub fn set_console_clear_on_play(&mut self, enabled: bool) {
        self.play.set_console_clear_on_play(enabled);
    }

    pub fn console_clear_on_play(&self) -> bool {
        self.play.clears_console_on_enter()
    }

    /// Enter Play with `games`, in their order.
    pub(super) fn enter_games(&mut self, games: Vec<GameStart>) -> Result<EditorCommandResult, PlayError> {
        let project_root = PathBuf::from(self.project_path());
        let open_world = self.workspace.state.to_expanded_node_file().ok();
        let entered = self.play.enter(games, &project_root, open_world.as_ref());
        self.forward_play_logs();
        entered?;
        self.sync_previews_with_play();
        self.sync_profiler_target_with_play();
        self.publish_snapshot();
        Ok(project_console_command("Entered play mode."))
    }

    pub fn pause_play_mode(&mut self) -> Result<EditorCommandResult, SessionPlayError> {
        self.play.pause()?;
        self.publish_snapshot();
        Ok(project_command("Paused play mode."))
    }

    pub fn resume_play_mode(&mut self) -> Result<EditorCommandResult, SessionPlayError> {
        self.play.resume()?;
        self.publish_snapshot();
        Ok(project_command("Resumed play mode."))
    }

    /// The Game View the play session draws into, as last sent to it.
    pub fn play_viewport(&self) -> PlayViewport {
        self.play.viewport()
    }

    pub fn set_play_viewport(&mut self, viewport: PlayViewport) -> Result<(), SessionPlayError> {
        self.play.set_viewport(viewport)
    }

    pub fn step_play_mode(&mut self, frames: u32) -> Result<EditorCommandResult, SessionPlayError> {
        let shown = self.play.focused_index();
        let project_root = PathBuf::from(self.project_path());
        let outcome = self.play.step(frames, &project_root);
        self.forward_play_logs();
        self.show_focused_game(shown);
        self.sync_previews_with_play();
        self.sync_profiler_target_with_play();
        self.publish_snapshot_if_changed();
        outcome?;
        Ok(project_console_command(&format!("Stepped {frames} frame(s).")))
    }

    pub fn exit_play_mode(&mut self) -> Result<EditorCommandResult, SessionPlayError> {
        let result = self.play.exit().map(project_command);
        self.forward_play_logs();
        self.workspace.state.forget_running_nodes();
        self.sync_previews_with_play();
        self.sync_profiler_target_with_play();
        self.publish_snapshot();
        result
    }

    /// The games of Play in the order of their plan, those that wait and
    /// those that ended included. There is none outside Play.
    pub fn play_instances(&self) -> Vec<PlayInstanceStatus> {
        self.play.instance_statuses()
    }

    /// The newest value of each key the game `index` of
    /// [`play_instances`](Self::play_instances) published. There is none
    /// outside Play. A value can be a secret, so it goes to a game that waits
    /// for it and never to the Console or a log.
    pub fn play_published_values(&self, index: usize) -> &[PlayLaunchValue] {
        self.play.published_values(index)
    }

    /// The index in [`play_instances`](Self::play_instances) of the game the
    /// Game View and the panels show, and that input and edits go to. It is
    /// `None` outside Play.
    pub fn focused_play_instance(&self) -> Option<usize> {
        self.play_session_state()
            .is_active()
            .then_some(self.play.focused_index())
    }

    /// Give the running game `index` of
    /// [`play_instances`](Self::play_instances) the focus. The game before it
    /// lets go of every key and button it holds.
    pub fn focus_play_instance(&mut self, index: usize) -> Result<(), SessionPlayError> {
        let shown = self.play.focused_index();
        let outcome = self.play.focus(index);
        self.show_focused_game(shown);
        outcome
    }

    /// Give the running game `name` the focus, as
    /// [`focus_play_instance`](Self::focus_play_instance) does by its place.
    pub fn focus_play_game(&mut self, name: &str) -> Result<EditorCommandResult, SessionPlayError> {
        self.focus_play_instance(self.play.running_game(name)?)?;
        Ok(project_command(&format!("Focused the game '{name}'.")))
    }

    /// Show the focused game once it is another one than `shown`, the game
    /// the panels showed. What is selected stays so where this game's world
    /// holds it.
    fn show_focused_game(&mut self, shown: usize) {
        if self.play.focused_index() == shown {
            return;
        }
        if self.play_session_state().is_active() && self.workspace.state.targets_node() {
            let world = self.read_running_nodes();
            self.workspace.state.keep_selection_in(&world);
            self.reconcile_presentation_selection();
        } else {
            self.workspace.state.forget_running_nodes();
        }
        self.publish_snapshot();
    }

    pub fn play_snapshot(&self) -> Result<acacia_node::NodeFile, SessionPlayError> {
        self.play.focused().snapshot()
    }

    /// The whole running world with its UI canvases, read from the session
    /// now, for a surface that draws it outside a tick.
    pub fn play_frame(&mut self) -> Result<PlayFrame, SessionPlayError> {
        let (frame, changed) = self.play.focused_mut().fetch_frame()?;
        if changed {
            self.publish_snapshot();
        }
        Ok(frame)
    }

    /// Say what of the running world the panels shown now read: the
    /// Hierarchy reads its tree, the Inspector one node whole, and a view
    /// that draws the world its transforms and UI canvases. `None` while
    /// none of them is shown, and the session is then not asked for it.
    pub fn set_play_world_view(&mut self, view: Option<PlayWorldView>) {
        self.play.focused_mut().set_world_view(view);
    }

    /// Bring the running world up to date for a panel that reads what the
    /// editor does not hold, while the session does not advance, and say
    /// whether the world the editor holds changed.
    pub fn sync_play_world(&mut self) -> Result<bool, SessionPlayError> {
        self.play.focused_mut().sync_world()
    }

    /// The running world as the editor holds it, for a surface that draws
    /// it, once the editor holds one.
    pub fn play_live_frame(&self) -> Option<PlayFrame> {
        self.play.focused().live_frame()
    }

    /// The cursor the game asks its window for, while the game runs, which
    /// the Game View holds for it while it has the keyboard.
    pub fn play_cursor(&self) -> Option<PlayCursor> {
        self.play.focused().cursor()
    }

    /// Whether the game takes text, and where it composes, while the game
    /// runs, which the Game View asks of its window for it while it has the
    /// keyboard.
    pub fn play_text_input(&self) -> Option<PlayTextInput> {
        self.play.focused().text_input()
    }

    /// The camera a session that draws its own frames draws with, as it
    /// last described it.
    pub fn play_camera_status(&self) -> Option<&str> {
        self.play.focused().camera_status()
    }

    /// Show the running world in `snapshot`: the Hierarchy lists its nodes,
    /// and the Inspector shows the running node it targets.
    pub(in crate::session) fn fill_play_world(&self, snapshot: &mut EditorPanelSnapshot) {
        if self.play_session_state().is_active() {
            snapshot.can_undo = false;
            snapshot.can_redo = false;
        }
        snapshot.play_nodes = self.play.focused().live_nodes();
        if snapshot.inspector_target_type != "node" {
            return;
        }
        if let Some(node) = self.play.focused().inspected_live_node(&snapshot.inspector_target_id) {
            self.workspace.state.show_live_node(snapshot, node);
        }
    }

    /// Whether the session runs on a loop of its own, as the play child does,
    /// which moves the game on whether or not a view draws it.
    pub fn play_has_own_loop(&self) -> bool {
        self.play.has_own_loop()
    }

    /// The ring holding the newest frame the play session presented, which
    /// is what the Game View shows of Play. It is `None` while no session
    /// presents frames, and the Game View then shows none.
    pub fn play_frames(&self) -> Option<&FrameRing> {
        self.play.focused().frames()
    }

    /// Let the rings Play presents into keep their frames in GPU textures
    /// `exporter` makes on the device the Game View samples them with, so no
    /// frame goes through memory. The first session that cannot use them
    /// turns this off for as long as the editor runs.
    pub fn set_play_frame_exporter(&mut self, exporter: Arc<dyn FrameSlotExporter>) {
        self.play.set_frame_exporter(exporter);
    }

    /// The size the play session draws its frames at, which a frame rendered
    /// in Play is drawn at too. It is `None` while no session presents
    /// frames.
    pub fn play_frame_size(&self) -> Option<(u32, u32)> {
        self.play.focused().frame_size()
    }

    /// Step the session, at `viewport` when the Game View has a new one.
    pub fn step_play_at(
        &mut self,
        frames: u32,
        viewport: Option<PlayViewport>,
    ) -> Result<EditorCommandResult, SessionPlayError> {
        if let Some(viewport) = viewport {
            self.set_play_viewport(viewport)?;
        }
        self.step_play_mode(frames)
    }

    pub fn step_play_frame(
        &mut self,
        frames: u32,
        viewport: Option<PlayViewport>,
    ) -> Result<(EditorCommandResult, PlayFrame), SessionPlayError> {
        let result = self.step_play_at(frames, viewport)?;
        let frame = self.play_frame()?;
        Ok((result, frame))
    }

    pub fn play_input_state(&self) -> Result<PlayInputState, SessionPlayError> {
        self.play.focused().input_state()
    }

    pub fn send_play_command(
        &mut self,
        script: &str,
        field: &str,
        value: &str,
    ) -> Result<EditorCommandResult, SessionPlayError> {
        self.play.focused_mut().send_command(script, field, value)?;
        self.publish_snapshot();
        Ok(EditorCommandResult::succeeded(
            format!("Sent command to {script}.{field}."),
            "editor",
            vec![EditorRefreshHint::Console],
        ))
    }

    /// Cache platform labels while stopped; send changed labels to the live child.
    pub fn set_play_key_labels(&mut self, labels: Vec<(String, String)>) -> Result<(), SessionPlayError> {
        for (key, _) in &labels {
            crate::package::check_play_key(key)?;
        }
        self.play.set_key_labels(labels)
    }

    pub fn send_play_input(&mut self, keys: &[String]) -> Result<EditorCommandResult, SessionPlayError> {
        for key in keys {
            crate::package::check_play_key(key)?;
        }
        self.play.focused_mut().send_input(PlayInput::Keys(keys.to_vec()))?;
        let message = if keys.is_empty() {
            "Released all keys.".to_string()
        } else {
            format!("Holding keys: {}.", keys.join(", "))
        };
        Ok(EditorCommandResult::succeeded(message, "editor", Vec::new()))
    }

    /// Send the text associated with a press in the same input message.
    pub fn send_play_key_text(&mut self, key: &str, text: &str) -> Result<(), SessionPlayError> {
        crate::package::check_play_key(key)?;
        self.play.focused_mut().send_input(PlayInput::KeyText {
            key: key.to_owned(),
            text: text.to_owned(),
        })
    }

    pub fn send_play_text(&mut self, text: &str) -> Result<EditorCommandResult, SessionPlayError> {
        self.play.focused_mut().send_input(PlayInput::Text(text.to_owned()))?;
        Ok(EditorCommandResult::succeeded(
            format!("Queued text: {text}"),
            "editor",
            Vec::new(),
        ))
    }

    pub fn send_play_pointer(
        &mut self,
        x: f32,
        y: f32,
        buttons: &[String],
    ) -> Result<EditorCommandResult, SessionPlayError> {
        self.play.focused_mut().send_input(PlayInput::Pointer {
            x,
            y,
            buttons: buttons.to_vec(),
        })?;
        let message = if buttons.is_empty() {
            format!("Pointer at ({x:.1}, {y:.1}), no buttons.")
        } else {
            format!("Pointer at ({x:.1}, {y:.1}), holding: {}.", buttons.join(", "))
        };
        Ok(EditorCommandResult::succeeded(message, "editor", Vec::new()))
    }

    /// Tell the game the wheel moved by `delta` this frame. The wheel turns
    /// many times a second, so this reports nothing back to show.
    pub fn send_play_scroll(&mut self, delta: [f32; 2]) -> Result<(), SessionPlayError> {
        self.play.focused_mut().send_input(PlayInput::Scroll {
            x: delta[0],
            y: delta[1],
        })
    }

    /// Tell the game the mouse moved by `delta` this frame while it held the
    /// cursor. Like the wheel, this reports nothing back to show.
    pub fn send_play_mouse_motion(&mut self, delta: [f32; 2]) -> Result<(), SessionPlayError> {
        self.play.focused_mut().send_input(PlayInput::MouseMotion {
            x: delta[0],
            y: delta[1],
        })
    }

    /// Tell the game the input method composed in the Game View. A
    /// composition changes with every key, so this reports nothing back to
    /// show.
    pub fn send_play_composition(&mut self, step: PlayComposition) -> Result<(), SessionPlayError> {
        self.play.focused_mut().send_input(PlayInput::Composition(step))
    }

    /// Free the game's cursor, as Shift+Escape in the Game View does. The
    /// game reads its cursor as free until it asks for another, so a game
    /// that locks it again on a click works as it does in a build.
    pub fn free_play_cursor(&mut self) -> Result<(), SessionPlayError> {
        self.play.focused_mut().free_cursor()
    }

    /// Tell the game one gamepad control changed. Pads change many times a
    /// second, so this reports nothing back to show.
    pub fn send_play_gamepad(
        &mut self,
        pad: u32,
        control: &str,
        value: PlayGamepadValue,
    ) -> Result<(), SessionPlayError> {
        self.play.focused_mut().send_input(PlayInput::Gamepad {
            pad,
            control: control.to_owned(),
            value,
        })
    }

    pub fn render_play_frame(
        &mut self,
        output: &Path,
        width: u32,
        height: u32,
    ) -> Result<RenderedFrame, SessionPlayError> {
        self.play.focused().backend()?;
        let mut world = self
            .to_node_file()
            .map_err(|error| SessionPlayError::SerializeWorldForRender(Box::new(error)))?;
        let project_root = PathBuf::from(self.project_path());
        self.play
            .focused_mut()
            .render_frame(&mut world, &project_root, width, height, output)
    }

    pub fn bake_nav_mesh(
        &mut self,
        vertices: &[f32],
        indices: &[u32],
        params: &NavBakeParams,
    ) -> Result<NavBakeReport, SessionPlayError> {
        self.play.focused_mut().bake_nav_mesh(vertices, indices, params)
    }

    /// Send the focused game what `edit` names of a node, as the document has
    /// it. The answer says whether a game took it: `false` when none runs, and
    /// when the focused one does not hold it because of its role.
    pub fn apply_live_node_edit(&mut self, node_id: &str, edit: &LiveNodeEdit) -> Result<bool, SessionPlayError> {
        if !self.play.focused().has_active_backend() {
            return Ok(false);
        }
        let node = self
            .node_data_for_live_edit(node_id)
            .map_err(|error| SessionPlayError::LiveEditNodeLookup(Box::new(error)))?;
        self.play
            .focused_mut()
            .apply_node(&node, edit)
            .map_err(|error| SessionPlayError::LiveEditApplyFailed(Box::new(error)))
    }

    pub fn reload_active_play_scripts(&mut self) -> Result<ScriptReloadResult, SessionPlayError> {
        let project_root = PathBuf::from(self.project_path());
        let reload = self.play.reload_active_scripts(&project_root);
        self.forward_play_logs();
        reload
    }

    /// The imported outputs that failed to load since the last call, for the
    /// import service to import again from source: those the editor reported
    /// (`EditorState::report_failed_load`) and those the running game failed
    /// to decode.
    pub fn take_failed_loads(&mut self) -> Vec<acacia_asset::FailedLoad> {
        let mut taken = self.editor_state().take_failed_loads();
        taken.extend(self.play.take_failed_loads().into_iter().filter_map(|load| {
            Some(acacia_asset::FailedLoad {
                asset_id: load.asset_id,
                object_sha256: load.object_sha256.parse().ok()?,
                message: load.message,
            })
        }));
        taken
    }

    /// Serve the running game the imports published since it entered, so
    /// whatever they changed loads again in its next frame. Says whether a
    /// game was running to take them.
    pub fn refresh_play_imports(&mut self) -> Result<bool, SessionPlayError> {
        if !self.play_backend_active() {
            return Ok(false);
        }
        self.play.refresh_imports()?;
        Ok(true)
    }

    /// Tell the Console what the games said, each by its name.
    fn forward_play_logs(&mut self) {
        let mut contains_error = false;
        for InstanceLog {
            instance,
            frame: instance_frame,
            log,
        } in self.play.take_logs()
        {
            let level = match log.level {
                PlayLogLevel::Info => ConsoleLevel::Info,
                PlayLogLevel::Warn => ConsoleLevel::Warn,
                PlayLogLevel::Error => ConsoleLevel::Error,
            };
            contains_error |= level == ConsoleLevel::Error;
            let frame = if log.frame != 0 { log.frame } else { instance_frame };
            let mut entry = ConsoleEntry::new(level, log.message, log.source)
                .with_frame(frame)
                .with_stack_trace(log.stack_trace);
            entry.instance = Some(instance);
            self.push_console_entry(entry);
        }
        self.play.accept_logs(contains_error);
    }
}

pub(super) fn project_command(message: &str) -> EditorCommandResult {
    EditorCommandResult::succeeded(message, "editor", vec![EditorRefreshHint::Project])
}

fn project_console_command(message: &str) -> EditorCommandResult {
    EditorCommandResult::succeeded(
        message,
        "editor",
        vec![EditorRefreshHint::Project, EditorRefreshHint::Console],
    )
}
