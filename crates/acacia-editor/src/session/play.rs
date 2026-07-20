use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use crate::{
    play::{
        NavBakeParams, NavBakeReport, PlayInputState, PlayLog, PlayLogLevel, PlayModeBackend,
        PlaySessionState, PlayStepResult, PlayUiCanvasSnapshot, RenderedFrame, ScriptReloadResult,
    },
    state::{ConsoleEntry, ConsoleLevel},
};

use super::{EditorCommandResult, EditorRefreshHint, EditorSession};

#[derive(Clone)]
pub struct PlayFrame {
    pub live: acacia_node::NodeFile,
    pub ui_canvases: Vec<PlayUiCanvasSnapshot>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlayStatus {
    pub state: PlaySessionState,
    pub backend_active: bool,
    pub scripts_loaded: bool,
}

#[derive(Debug, Default)]
pub(super) struct PlayDomain {
    session_state: PlaySessionState,
    backend: Option<Box<dyn PlayModeBackend>>,
    console_error_pause_enabled: bool,
    console_collapse_enabled: bool,
    console_clear_on_play: bool,
}

impl PlayDomain {
    fn install_backend<B>(&mut self, backend: B) -> Result<(), String>
    where
        B: PlayModeBackend + 'static,
    {
        if self.session_state.is_active() || self.is_runtime_active() {
            return Err("Cannot replace the play backend while play mode is active.".to_string());
        }
        if backend.is_active() {
            return Err("Cannot install an already-active play backend.".to_string());
        }
        self.backend = Some(Box::new(backend));
        Ok(())
    }

    fn state(&self) -> PlaySessionState {
        self.session_state
    }

    fn is_runtime_active(&self) -> bool {
        self.backend
            .as_ref()
            .is_some_and(|backend| backend.is_active())
    }

    fn backend(&self) -> Result<&dyn PlayModeBackend, String> {
        self.backend
            .as_deref()
            .ok_or_else(|| "No play backend is installed.".to_string())
    }

    fn backend_mut(&mut self) -> Result<&mut (dyn PlayModeBackend + '_), String> {
        match self.backend.as_deref_mut() {
            Some(backend) => Ok(backend),
            None => Err("No play backend is installed.".to_string()),
        }
    }

    fn status(&self) -> PlayStatus {
        PlayStatus {
            state: self.session_state,
            backend_active: self.is_runtime_active(),
            scripts_loaded: self
                .backend
                .as_ref()
                .is_some_and(|backend| backend.scripts_loaded()),
        }
    }

    fn set_console_error_pause_enabled(&mut self, enabled: bool) {
        self.console_error_pause_enabled = enabled;
    }

    fn set_console_collapse_enabled(&mut self, enabled: bool) {
        self.console_collapse_enabled = enabled;
    }

    fn collapse_console_entries(&self) -> bool {
        self.console_collapse_enabled
    }

    fn set_console_clear_on_play(&mut self, enabled: bool) {
        self.console_clear_on_play = enabled;
    }

    fn clears_console_on_enter(&self) -> bool {
        self.console_clear_on_play
    }

    fn validate_enter(&self) -> Result<bool, String> {
        if self.backend.is_none() {
            return Err("No play backend is installed.".to_string());
        }
        if !self.session_state.can_enter() {
            return Err("A play session is already active.".to_string());
        }
        Ok(self.console_clear_on_play)
    }

    fn enter(
        &mut self,
        world: &acacia_node::NodeFile,
        project_root: &Path,
    ) -> Result<Vec<PlayLog>, String> {
        self.session_state = PlaySessionState::Starting;
        let outcome = self
            .backend
            .as_mut()
            .expect("backend checked before world serialization")
            .enter(world, project_root);
        self.finish_step(outcome, PlaySessionState::Playing)
    }

    fn pause(&mut self) -> Result<(), String> {
        if !self.is_runtime_active() {
            return Err("No active play session.".to_string());
        }
        if !self.session_state.can_toggle_pause() {
            return Err("Play mode can only be paused while it is playing.".to_string());
        }
        self.session_state = PlaySessionState::Paused;
        Ok(())
    }

    fn resume(&mut self) -> Result<(), String> {
        if !self.is_runtime_active() {
            return Err("No active play session.".to_string());
        }
        if self.session_state != PlaySessionState::Paused {
            return Err("Play mode can only resume while it is paused.".to_string());
        }
        self.session_state = PlaySessionState::Playing;
        Ok(())
    }

    fn set_viewport_size(&mut self, width: u32, height: u32) -> Result<(), String> {
        let backend = self.backend_mut()?;
        backend
            .set_viewport_size(width, height)
            .map_err(|error| format!("Game view resize failed: {error}"))
    }

    fn step(&mut self, frames: u32) -> Result<Vec<PlayLog>, String> {
        let Some(backend) = self.backend.as_ref() else {
            return Err("No play backend is installed.".to_string());
        };
        if !backend.is_active() {
            return Err("No active play session.".to_string());
        }
        let resume_state = match self.session_state {
            PlaySessionState::Paused | PlaySessionState::Stepping => PlaySessionState::Paused,
            PlaySessionState::Playing => PlaySessionState::Playing,
            _ => return Err("Play mode can only step while it is playing or paused.".to_string()),
        };
        self.session_state = PlaySessionState::Stepping;
        let outcome = self
            .backend
            .as_mut()
            .expect("backend checked above")
            .step(frames);
        self.finish_step(outcome, resume_state)
    }

    fn exit(&mut self) -> Result<&'static str, String> {
        let Some(backend) = self.backend.as_ref() else {
            return Err("No play backend is installed.".to_string());
        };
        if !self.session_state.can_stop() && !backend.is_active() {
            return Ok("Play mode is already stopped.");
        }
        self.session_state = PlaySessionState::Stopping;
        let outcome = self.backend.as_mut().expect("backend checked above").exit();
        match outcome {
            Ok(()) => {
                self.session_state = PlaySessionState::Stopped;
                Ok("Exited play mode.")
            }
            Err(error) => {
                self.session_state = if self.is_runtime_active() {
                    PlaySessionState::Stopping
                } else {
                    PlaySessionState::Failed
                };
                Err(format!("Exit play failed: {error}"))
            }
        }
    }

    fn snapshot(&self) -> Result<acacia_node::NodeFile, String> {
        let backend = self.backend()?;
        if !backend.is_active() {
            return Err("No active play session.".to_string());
        }
        backend
            .snapshot()
            .map_err(|error| format!("Play snapshot failed: {error}"))
    }

    fn frame(&self) -> Result<PlayFrame, String> {
        let backend = self.backend()?;
        if !backend.is_active() {
            return Err("No active play session.".to_string());
        }
        let live = backend
            .snapshot()
            .map_err(|error| format!("Play snapshot failed: {error}"))?;
        let ui_canvases = backend
            .ui_canvas_snapshots()
            .map_err(|error| format!("Game view UI snapshot failed: {error}"))?;
        Ok(PlayFrame { live, ui_canvases })
    }

    fn input_state(&self) -> Result<PlayInputState, String> {
        let backend = self.backend()?;
        backend
            .input_state()
            .map_err(|error| format!("Game view input state failed: {error}"))
    }

    fn send_command(&mut self, script: &str, field: &str, value: &str) -> Result<(), String> {
        let backend = self.backend_mut()?;
        backend
            .send_command(script, field, value)
            .map_err(|error| format!("Send command failed: {error}"))
    }

    fn send_input(&mut self, keys: &[String]) -> Result<(), String> {
        let backend = self.backend_mut()?;
        backend
            .send_input(keys)
            .map_err(|error| format!("Send input failed: {error}"))
    }

    fn send_text(&mut self, text: &str) -> Result<(), String> {
        let backend = self.backend_mut()?;
        backend
            .send_text(text)
            .map_err(|error| format!("Game view text input failed: {error}"))
    }

    fn send_pointer(&mut self, x: f32, y: f32, buttons: &[String]) -> Result<(), String> {
        let backend = self.backend_mut()?;
        backend
            .send_pointer(x, y, buttons)
            .map_err(|error| format!("Send pointer failed: {error}"))
    }

    fn require_backend(&self) -> Result<(), String> {
        self.backend().map(|_| ())
    }

    fn render_frame(
        &mut self,
        world: &mut acacia_node::NodeFile,
        project_root: &Path,
        width: u32,
        height: u32,
        output: &Path,
    ) -> Result<RenderedFrame, String> {
        if self.is_runtime_active() {
            let backend = self.backend.as_ref().expect("backend checked above");
            if let Ok(live) = backend.snapshot() {
                overlay_live_transforms(world, &live);
            }
        }
        self.backend
            .as_mut()
            .expect("backend checked before world serialization")
            .render_frame(world, project_root, width, height, output)
            .map_err(|error| format!("Render failed: {error}"))
    }

    fn bake_navmesh(
        &mut self,
        vertices: &[f32],
        indices: &[u32],
        params: &NavBakeParams,
    ) -> Result<NavBakeReport, String> {
        let backend = self.backend_mut()?;
        backend
            .bake_navmesh(vertices, indices, params)
            .map_err(|error| format!("Navmesh bake failed: {error}"))
    }

    fn apply_node(&mut self, node: &acacia_node::NodeData) -> Result<(), String> {
        self.backend
            .as_mut()
            .expect("active backend checked above")
            .apply_node(node)
            .map_err(|error| format!("Live edit skipped: {error}"))
    }

    fn active_has_scripts(&self) -> bool {
        self.backend
            .as_ref()
            .is_some_and(|backend| backend.is_active() && backend.scripts_loaded())
    }

    fn reload_active_scripts(&mut self, project_root: &Path) -> Result<ScriptReloadResult, String> {
        let backend = self
            .backend
            .as_mut()
            .ok_or_else(|| "no play backend is installed".to_string())?;
        if !backend.is_active() {
            return Err("no play session is active".to_string());
        }
        if !backend.scripts_loaded() {
            return Err("the active play session has no loaded managed scripts".to_string());
        }
        backend
            .reload_scripts(project_root)
            .map_err(|error| error.to_string())
    }

    fn stop_for_script_reload(&mut self) -> Result<(), String> {
        let backend = self
            .backend
            .as_mut()
            .ok_or_else(|| "no play backend is installed".to_string())?;
        backend.exit().map_err(|error| error.to_string())?;
        self.session_state = PlaySessionState::Stopped;
        Ok(())
    }

    fn finish_step(
        &mut self,
        outcome: Result<PlayStepResult, crate::play::PlayError>,
        success_state: PlaySessionState,
    ) -> Result<Vec<PlayLog>, String> {
        match outcome {
            Ok(result) => {
                self.session_state = success_state;
                Ok(result.logs)
            }
            Err(error) => {
                self.session_state = if self.is_runtime_active() {
                    PlaySessionState::Stopping
                } else {
                    PlaySessionState::Failed
                };
                Err(format!("Play failed: {error}"))
            }
        }
    }

    fn accept_logs(&mut self, contains_error: bool) {
        if contains_error
            && self.console_error_pause_enabled
            && self.session_state == PlaySessionState::Playing
        {
            self.session_state = PlaySessionState::Paused;
        }
    }
}

impl EditorSession {
    pub fn install_play_backend<B>(&mut self, backend: B) -> Result<(), String>
    where
        B: PlayModeBackend + 'static,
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

    pub fn enter_play_mode(&mut self) -> Result<EditorCommandResult, String> {
        let clear_console = self.play.validate_enter()?;
        if !self.has_world() {
            return Err("No world document is loaded to play.".to_string());
        }
        if clear_console {
            let _ = self.clear_console();
        }
        let world = self
            .to_node_file()
            .map_err(|error| format!("Failed to serialize world document for play: {error}"))?;
        let project_root = PathBuf::from(self.project_path());
        let logs = self.play.enter(&world, &project_root)?;
        self.forward_play_logs(logs);
        Ok(project_console_command("Entered play mode."))
    }

    pub fn pause_play_mode(&mut self) -> Result<EditorCommandResult, String> {
        self.play.pause()?;
        Ok(project_command("Paused play mode."))
    }

    pub fn resume_play_mode(&mut self) -> Result<EditorCommandResult, String> {
        self.play.resume()?;
        Ok(project_command("Resumed play mode."))
    }

    pub fn set_play_viewport_size(&mut self, width: u32, height: u32) -> Result<(), String> {
        self.play.set_viewport_size(width, height)
    }

    pub fn step_play_mode(&mut self, frames: u32) -> Result<EditorCommandResult, String> {
        let logs = self.play.step(frames)?;
        self.forward_play_logs(logs);
        Ok(project_console_command(&format!(
            "Stepped {frames} frame(s)."
        )))
    }

    pub fn exit_play_mode(&mut self) -> Result<EditorCommandResult, String> {
        self.play.exit().map(project_command)
    }

    pub fn play_snapshot(&self) -> Result<acacia_node::NodeFile, String> {
        self.play.snapshot()
    }

    pub fn play_frame(&self) -> Result<PlayFrame, String> {
        self.play.frame()
    }

    pub fn step_play_frame(
        &mut self,
        frames: u32,
        viewport_size: Option<(u32, u32)>,
    ) -> Result<(EditorCommandResult, PlayFrame), String> {
        if let Some((width, height)) = viewport_size {
            self.set_play_viewport_size(width, height)?;
        }
        let result = self.step_play_mode(frames)?;
        let frame = self.play_frame()?;
        Ok((result, frame))
    }

    pub fn play_input_state(&self) -> Result<PlayInputState, String> {
        self.play.input_state()
    }

    pub fn send_play_command(
        &mut self,
        script: &str,
        field: &str,
        value: &str,
    ) -> Result<EditorCommandResult, String> {
        self.play.send_command(script, field, value)?;
        Ok(EditorCommandResult::succeeded(
            format!("Sent command to {script}.{field}."),
            "editor",
            vec![EditorRefreshHint::Console],
        ))
    }

    pub fn send_play_input(&mut self, keys: &[String]) -> Result<EditorCommandResult, String> {
        self.play.send_input(keys)?;
        let message = if keys.is_empty() {
            "Released all keys.".to_string()
        } else {
            format!("Holding keys: {}.", keys.join(", "))
        };
        Ok(EditorCommandResult::succeeded(
            message,
            "editor",
            Vec::new(),
        ))
    }

    pub fn send_play_text(&mut self, text: &str) -> Result<EditorCommandResult, String> {
        self.play.send_text(text)?;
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
    ) -> Result<EditorCommandResult, String> {
        self.play.send_pointer(x, y, buttons)?;
        let message = if buttons.is_empty() {
            format!("Pointer at ({x:.1}, {y:.1}), no buttons.")
        } else {
            format!(
                "Pointer at ({x:.1}, {y:.1}), holding: {}.",
                buttons.join(", ")
            )
        };
        Ok(EditorCommandResult::succeeded(
            message,
            "editor",
            Vec::new(),
        ))
    }

    pub fn render_play_frame(
        &mut self,
        output: &Path,
        width: u32,
        height: u32,
    ) -> Result<RenderedFrame, String> {
        self.play.require_backend()?;
        let mut world = self
            .to_node_file()
            .map_err(|error| format!("Failed to serialize world document for render: {error}"))?;
        let project_root = PathBuf::from(self.project_path());
        self.play
            .render_frame(&mut world, &project_root, width, height, output)
    }

    pub fn bake_navmesh(
        &mut self,
        vertices: &[f32],
        indices: &[u32],
        params: &NavBakeParams,
    ) -> Result<NavBakeReport, String> {
        self.play.bake_navmesh(vertices, indices, params)
    }

    pub fn apply_live_node_edit(&mut self, node_id: &str) -> Result<bool, String> {
        if !self.play_backend_active() {
            return Ok(false);
        }
        let node = self
            .node_data_for_live_edit(node_id)
            .map_err(|error| format!("Live edit skipped: {error}"))?;
        self.play.apply_node(&node)?;
        Ok(true)
    }

    pub fn active_play_has_scripts(&self) -> bool {
        self.play.active_has_scripts()
    }

    pub fn reload_active_play_scripts(&mut self) -> Result<ScriptReloadResult, String> {
        let project_root = PathBuf::from(self.project_path());
        self.play.reload_active_scripts(&project_root)
    }

    pub fn stop_play_for_script_reload(&mut self) -> Result<(), String> {
        self.play.stop_for_script_reload()
    }

    fn forward_play_logs(&mut self, logs: Vec<PlayLog>) {
        let mut contains_error = false;
        for log in logs {
            let level = match log.level {
                PlayLogLevel::Info => ConsoleLevel::Info,
                PlayLogLevel::Warn => ConsoleLevel::Warn,
                PlayLogLevel::Error => ConsoleLevel::Error,
            };
            contains_error |= level == ConsoleLevel::Error;
            self.push_console_entry(ConsoleEntry {
                level,
                message: log.message,
                source: log.source,
            });
        }
        self.play.accept_logs(contains_error);
    }
}

fn project_command(message: &str) -> EditorCommandResult {
    EditorCommandResult::succeeded(message, "editor", vec![EditorRefreshHint::Project])
}

fn project_console_command(message: &str) -> EditorCommandResult {
    EditorCommandResult::succeeded(
        message,
        "editor",
        vec![EditorRefreshHint::Project, EditorRefreshHint::Console],
    )
}

pub fn overlay_live_transforms(authored: &mut acacia_node::NodeFile, live: &acacia_node::NodeFile) {
    let by_id: BTreeMap<_, _> = live.nodes.iter().map(|node| (node.id, node)).collect();
    for node in &mut authored.nodes {
        let Some(live_node) = by_id.get(&node.id) else {
            continue;
        };
        if let (Some(authored_transform), Some(live_transform)) =
            (node.transform_3d.as_mut(), live_node.transform_3d.as_ref())
        {
            *authored_transform = live_transform.clone();
        }
        if let (Some(authored_transform), Some(live_transform)) =
            (node.transform_2d.as_mut(), live_node.transform_2d.as_ref())
        {
            *authored_transform = live_transform.clone();
        }
    }
}
