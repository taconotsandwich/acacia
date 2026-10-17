use std::path::Path;

use crate::play::{
    LiveNodeEdit, NavBakeParams, NavBakeReport, PlayError, PlayInputState, PlayLog,
    PlayModeBackend, PlaySessionState, PlayStepResult, PlayViewport, RenderedFrame,
    ScriptReloadResult,
};

use super::{overlay_live_transforms, PlayDomain, PlayFrame, PlayStatus};

impl PlayDomain {
    pub(super) fn install_backend<B>(&mut self, backend: B) -> Result<(), String>
    where
        B: PlayModeBackend + Send + 'static,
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

    pub(super) fn state(&self) -> PlaySessionState {
        self.session_state
    }

    pub(super) fn is_runtime_active(&self) -> bool {
        self.backend
            .as_ref()
            .is_some_and(|backend| backend.is_active())
    }

    fn backend(&self) -> Result<&(dyn PlayModeBackend + Send), String> {
        self.backend
            .as_deref()
            .ok_or_else(|| "No play backend is installed.".to_string())
    }

    fn backend_mut(&mut self) -> Result<&mut (dyn PlayModeBackend + Send + '_), String> {
        match self.backend.as_deref_mut() {
            Some(backend) => Ok(backend),
            None => Err("No play backend is installed.".to_string()),
        }
    }

    pub(super) fn status(&self) -> PlayStatus {
        PlayStatus {
            state: self.session_state,
            backend_active: self.is_runtime_active(),
            scripts_loaded: self
                .backend
                .as_ref()
                .is_some_and(|backend| backend.scripts_loaded()),
        }
    }

    pub(super) fn set_console_error_pause_enabled(&mut self, enabled: bool) {
        self.console_error_pause_enabled = enabled;
    }

    pub(super) fn set_console_collapse_enabled(&mut self, enabled: bool) {
        self.console_collapse_enabled = enabled;
    }

    pub(super) fn collapse_console_entries(&self) -> bool {
        self.console_collapse_enabled
    }

    pub(super) fn set_console_clear_on_play(&mut self, enabled: bool) {
        self.console_clear_on_play = enabled;
    }

    pub(super) fn clears_console_on_enter(&self) -> bool {
        self.console_clear_on_play
    }

    pub(super) fn validate_enter(&self) -> Result<bool, String> {
        if self.backend.is_none() {
            return Err("No play backend is installed.".to_string());
        }
        if !self.session_state.can_enter() {
            return Err("A play session is already active.".to_string());
        }
        Ok(self.console_clear_on_play)
    }

    /// Enter reports the backend's own error, unflattened: the editor shell
    /// recovers from one of its variants (a native plugin that was never
    /// built), and a message cannot be matched on without pinning its wording.
    pub(super) fn enter(
        &mut self,
        world: &acacia_node::NodeFile,
        project_root: &Path,
    ) -> Result<Vec<PlayLog>, PlayError> {
        self.session_state = PlaySessionState::Starting;
        let outcome = self
            .backend
            .as_mut()
            .expect("backend checked before world serialization")
            .enter(world, project_root);
        self.finish_step(outcome, PlaySessionState::Playing)
    }

    pub(super) fn pause(&mut self) -> Result<(), String> {
        if !self.is_runtime_active() {
            return Err("No active play session.".to_string());
        }
        if !self.session_state.can_toggle_pause() {
            return Err("Play mode can only be paused while it is playing.".to_string());
        }
        self.session_state = PlaySessionState::Paused;
        Ok(())
    }

    pub(super) fn resume(&mut self) -> Result<(), String> {
        if !self.is_runtime_active() {
            return Err("No active play session.".to_string());
        }
        if self.session_state != PlaySessionState::Paused {
            return Err("Play mode can only resume while it is paused.".to_string());
        }
        self.session_state = PlaySessionState::Playing;
        Ok(())
    }

    pub(super) fn viewport(&self) -> PlayViewport {
        self.viewport
    }

    pub(super) fn set_viewport(&mut self, viewport: PlayViewport) -> Result<(), String> {
        self.viewport = viewport;
        let backend = self.backend_mut()?;
        backend
            .set_viewport(viewport)
            .map_err(|error| format!("Game view update failed: {error}"))
    }

    pub(super) fn step(&mut self, frames: u32) -> Result<Vec<PlayLog>, String> {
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
            .map_err(|error| format!("Play failed: {error}"))
    }

    pub(super) fn exit(&mut self) -> Result<&'static str, String> {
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

    pub(super) fn snapshot(&self) -> Result<acacia_node::NodeFile, String> {
        let backend = self.backend()?;
        if !backend.is_active() {
            return Err("No active play session.".to_string());
        }
        backend
            .snapshot()
            .map_err(|error| format!("Play snapshot failed: {error}"))
    }

    pub(super) fn frame(&self) -> Result<PlayFrame, String> {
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

    pub(super) fn input_state(&self) -> Result<PlayInputState, String> {
        let backend = self.backend()?;
        backend
            .input_state()
            .map_err(|error| format!("Game view input state failed: {error}"))
    }

    pub(super) fn send_command(
        &mut self,
        script: &str,
        field: &str,
        value: &str,
    ) -> Result<(), String> {
        let backend = self.backend_mut()?;
        backend
            .send_command(script, field, value)
            .map_err(|error| format!("Send command failed: {error}"))
    }

    pub(super) fn send_input(&mut self, keys: &[String]) -> Result<(), String> {
        let backend = self.backend_mut()?;
        backend
            .send_input(keys)
            .map_err(|error| format!("Send input failed: {error}"))
    }

    pub(super) fn send_text(&mut self, text: &str) -> Result<(), String> {
        let backend = self.backend_mut()?;
        backend
            .send_text(text)
            .map_err(|error| format!("Game view text input failed: {error}"))
    }

    pub(super) fn send_pointer(
        &mut self,
        x: f32,
        y: f32,
        buttons: &[String],
    ) -> Result<(), String> {
        let backend = self.backend_mut()?;
        backend
            .send_pointer(x, y, buttons)
            .map_err(|error| format!("Send pointer failed: {error}"))
    }

    pub(super) fn require_backend(&self) -> Result<(), String> {
        self.backend().map(|_| ())
    }

    pub(super) fn render_frame(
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

    pub(super) fn bake_navmesh(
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

    pub(super) fn apply_node(
        &mut self,
        node: &acacia_node::NodeData,
        edit: &LiveNodeEdit,
    ) -> Result<(), String> {
        self.backend
            .as_mut()
            .expect("active backend checked above")
            .apply_node(node, edit)
            .map_err(|error| format!("Live edit skipped: {error}"))
    }

    pub(super) fn active_has_scripts(&self) -> bool {
        self.backend
            .as_ref()
            .is_some_and(|backend| backend.is_active() && backend.scripts_loaded())
    }

    pub(super) fn reload_active_scripts(
        &mut self,
        project_root: &Path,
    ) -> Result<ScriptReloadResult, String> {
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

    pub(super) fn stop_for_script_reload(&mut self) -> Result<(), String> {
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
        outcome: Result<PlayStepResult, PlayError>,
        success_state: PlaySessionState,
    ) -> Result<Vec<PlayLog>, PlayError> {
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
                Err(error)
            }
        }
    }

    pub(super) fn accept_logs(&mut self, contains_error: bool) {
        if contains_error
            && self.console_error_pause_enabled
            && self.session_state == PlaySessionState::Playing
        {
            self.session_state = PlaySessionState::Paused;
        }
    }
}
