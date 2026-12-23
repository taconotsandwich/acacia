use std::path::Path;
use std::sync::Arc;

use crate::play::{PlayError, PlayLog, PlayModeBackend, PlaySessionState, PlayViewport, ScriptReloadResult};

use super::frames::FrameSlotExporter;
use super::{PlayDomain, PlayStatus, SessionPlayError};

impl PlayDomain {
    pub(super) fn install_backend<B>(&mut self, backend: B) -> Result<(), SessionPlayError>
    where
        B: PlayModeBackend + Send + 'static,
    {
        if self.state().is_active() || self.is_runtime_active() {
            return Err(SessionPlayError::CannotReplaceActiveBackend);
        }
        if backend.is_active() {
            return Err(SessionPlayError::AlreadyActiveBackend);
        }
        self.instance.backend = Some(Box::new(backend));
        Ok(())
    }

    pub(super) fn state(&self) -> PlaySessionState {
        self.instance.state
    }

    pub(super) fn is_runtime_active(&self) -> bool {
        self.instance.has_active_backend()
    }

    pub(super) fn status(&self) -> PlayStatus {
        PlayStatus {
            state: self.state(),
            backend_active: self.is_runtime_active(),
            scripts_loaded: self.instance.has_loaded_scripts(),
            frame: self.instance.frame,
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
        if self.instance.backend.is_none() {
            return Err("No play backend is installed.".to_string());
        }
        if !self.state().can_enter() {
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
        self.instance.start_over();
        if let Err(error) = run_play_native_build_steps(project_root) {
            return self.instance.finish_step(Err(error), PlaySessionState::Playing);
        }
        self.instance.enter(world, project_root, &self.game_view)
    }

    pub(super) fn pause(&mut self) -> Result<(), SessionPlayError> {
        if !self.is_runtime_active() {
            return Err(SessionPlayError::NoActiveSession);
        }
        if !self.state().can_toggle_pause() {
            return Err(SessionPlayError::CannotPause);
        }
        self.instance.pause()
    }

    pub(super) fn resume(&mut self) -> Result<(), SessionPlayError> {
        if !self.is_runtime_active() {
            return Err(SessionPlayError::NoActiveSession);
        }
        if self.state() != PlaySessionState::Paused {
            return Err(SessionPlayError::CannotResume);
        }
        self.instance.resume()
    }

    pub(super) fn viewport(&self) -> PlayViewport {
        self.game_view.viewport
    }

    /// Tell the game the Game View's size.
    pub(super) fn set_viewport(&mut self, viewport: PlayViewport) -> Result<(), SessionPlayError> {
        self.instance.backend()?;
        self.game_view.viewport = viewport;
        self.instance
            .set_viewport(viewport, self.game_view.frame_exporter.as_deref())
    }

    /// Let the rings sessions present into keep their frames in textures
    /// `exporter` makes.
    pub(super) fn set_frame_exporter(&mut self, exporter: Arc<dyn FrameSlotExporter>) {
        self.game_view.frame_exporter = Some(exporter);
    }

    /// Advance the game by `frames` frames, or collect what it did on its own
    /// loop. The logs come back even when it failed.
    pub(super) fn step(&mut self, frames: u32) -> (Vec<PlayLog>, Result<(), SessionPlayError>) {
        if let Err(error) = self.can_step() {
            return (Vec::new(), Err(error));
        }
        self.instance.step(frames, &self.game_view)
    }

    fn can_step(&self) -> Result<(), SessionPlayError> {
        self.instance.backend()?;
        match self.state() {
            PlaySessionState::Playing | PlaySessionState::Paused | PlaySessionState::Stepping => Ok(()),
            state if state.is_active() => Err(SessionPlayError::CannotStep),
            _ => Err(SessionPlayError::NoActiveSession),
        }
    }

    pub(super) fn exit(&mut self) -> Result<&'static str, SessionPlayError> {
        self.instance.backend()?;
        if !self.state().can_stop() && !self.is_runtime_active() {
            return Ok("Play mode is already stopped.");
        }
        self.instance.exit().map(|()| "Exited play mode.")
    }

    pub(super) fn set_key_labels(&mut self, labels: Vec<(String, String)>) -> Result<(), SessionPlayError> {
        if self.game_view.key_labels.as_ref() != Some(&labels) {
            self.game_view.key_labels = Some(labels);
            self.instance.key_labels_sent = false;
        }
        if self.state().is_active() {
            self.instance
                .send_key_labels(&self.game_view)
                .map_err(|error| SessionPlayError::Backend(Box::new(error)))?;
        }
        Ok(())
    }

    pub(super) fn reload_active_scripts(
        &mut self,
        project_root: &Path,
    ) -> Result<ScriptReloadResult, SessionPlayError> {
        if self.instance.backend.is_none() {
            return Err(SessionPlayError::NoBackendForReload);
        }
        if !self.is_runtime_active() {
            return Err(SessionPlayError::NoActiveSessionForReload);
        }
        if !self.instance.has_loaded_scripts() {
            return Err(SessionPlayError::NoLoadedScripts);
        }
        self.instance.reload_scripts(project_root, &self.game_view)
    }

    pub(super) fn accept_logs(&mut self, contains_error: bool) {
        if contains_error && self.console_error_pause_enabled && self.state() == PlaySessionState::Playing {
            // Only a backend that lost its process fails to take a run
            // mode, and its next answer reports that loss on its own.
            let _ = self.instance.pause();
        }
    }
}

/// Run `[build.native.<id>]` steps matching the host before Play sends its
/// start message so outputs exist before staging and never count against the
/// play child's IPC request timeout.
fn run_play_native_build_steps(project_root: &Path) -> Result<(), PlayError> {
    if project_root.as_os_str().is_empty() {
        return Ok(());
    }
    let manifest = match acacia_project::manifest::ProjectManifest::load(project_root) {
        Ok(manifest) => manifest,
        Err(acacia_project::manifest::ManifestError::NotFound(_)) => return Ok(()),
        Err(error) => {
            return Err(PlayError::backend(format!(
                "failed to load project manifest for play native build steps: {error}"
            )));
        }
    };
    acacia_project::native_build::run_host_dev_native_build_steps(project_root, &manifest.build.native, None, &|| false)
        .map(|_| ())
        .map_err(|error| PlayError::backend(error.to_string()))
}
