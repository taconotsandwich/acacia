use std::path::Path;
use std::sync::Arc;

use crate::play::frame_ring::FrameRing;
use crate::play::{
    LiveNodeEdit, NavBakeParams, NavBakeReport, PlayError, PlayLog, PlayLogLevel, PlayModeBackend, PlayRunMode,
    PlaySessionState, PlayViewport, RenderedFrame, ScriptReloadResult,
};

use super::frames::{FrameSharing, FrameSlotExporter, PlayFrames};
use super::{PlayDomain, PlayStatus, SessionPlayError, overlay_live_transforms};

impl PlayDomain {
    pub(super) fn install_backend<B>(&mut self, backend: B) -> Result<(), SessionPlayError>
    where
        B: PlayModeBackend + Send + 'static,
    {
        if self.session_state.is_active() || self.is_runtime_active() {
            return Err(SessionPlayError::CannotReplaceActiveBackend);
        }
        if backend.is_active() {
            return Err(SessionPlayError::AlreadyActiveBackend);
        }
        self.backend = Some(Box::new(backend));
        Ok(())
    }

    pub(super) fn state(&self) -> PlaySessionState {
        self.session_state
    }

    pub(super) fn is_runtime_active(&self) -> bool {
        self.backend.as_ref().is_some_and(|backend| backend.is_active())
    }

    pub(super) fn backend(&self) -> Result<&(dyn PlayModeBackend + Send), SessionPlayError> {
        self.backend.as_deref().ok_or(SessionPlayError::NoBackend)
    }

    pub(super) fn backend_mut(&mut self) -> Result<&mut (dyn PlayModeBackend + Send + '_), SessionPlayError> {
        match self.backend.as_deref_mut() {
            Some(backend) => Ok(backend),
            None => Err(SessionPlayError::NoBackend),
        }
    }

    pub(super) fn status(&self) -> PlayStatus {
        PlayStatus {
            state: self.session_state,
            backend_active: self.is_runtime_active(),
            scripts_loaded: self.backend.as_ref().is_some_and(|backend| backend.scripts_loaded()),
            frame: self.frame,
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
        self.key_labels_sent = false;
        self.own_loop = None;
        self.frames = None;
        self.frame = 0;
        self.game_window = Default::default();
        self.viewport_sent = false;
        self.reset_world();
        if let Err(error) = run_play_native_build_steps(project_root) {
            return self.finish_step(Err(error), PlaySessionState::Playing);
        }
        let backend = self
            .backend
            .as_mut()
            .expect("backend checked before world serialization");
        // The session learns its ring before it enters, so its first frame
        // already reaches the Game View. The Game View shows Play only as the
        // session draws it, so without a ring it stays empty.
        let mut logs = Vec::new();
        self.frames = present_frames(&mut self.sharing, backend.as_mut(), self.viewport, &mut logs);
        let mut outcome = backend.enter(world, project_root);
        // A session that cannot use the textures shared with it enters once
        // more, presenting through memory.
        if let Err(PlayError::FramesNotShared(reason)) = &outcome
            && self.frames.as_ref().is_some_and(PlayFrames::on_gpu)
        {
            self.sharing.refuse(reason.clone());
            self.frames = present_frames(&mut self.sharing, backend.as_mut(), self.viewport, &mut logs);
            outcome = backend.enter(world, project_root);
        }
        let outcome = outcome.and_then(|result| {
            self.send_key_labels()?;
            Ok(result)
        });
        let result = match self.finish_step(outcome, PlaySessionState::Playing) {
            Ok(result) => result,
            Err(error) => {
                self.frames = None;
                return Err(error);
            }
        };
        self.frame = result.frame;
        logs.extend(self.sharing.take_report());
        logs.extend(result.logs);
        self.failed_loads.extend(result.failed_loads);
        // The session mapped its ring as it entered.
        self.unlink_ring();
        // A backend with a loop of its own enters paused, and the next step
        // starts it if Play is still running by then: an error in the enter
        // logs pauses Play first.
        let backend = self.backend.as_mut().expect("backend entered above");
        self.own_loop = backend
            .set_run_mode(PlayRunMode::Paused)
            .ok()
            .map(|()| PlayRunMode::Paused);
        Ok(logs)
    }

    pub(super) fn pause(&mut self) -> Result<(), SessionPlayError> {
        if !self.is_runtime_active() {
            return Err(SessionPlayError::NoActiveSession);
        }
        if !self.session_state.can_toggle_pause() {
            return Err(SessionPlayError::CannotPause);
        }
        self.session_state = PlaySessionState::Paused;
        self.sync_loop()
            .map_err(|error| SessionPlayError::PauseFailed(Box::new(error)))
    }

    pub(super) fn resume(&mut self) -> Result<(), SessionPlayError> {
        if !self.is_runtime_active() {
            return Err(SessionPlayError::NoActiveSession);
        }
        if self.session_state != PlaySessionState::Paused {
            return Err(SessionPlayError::CannotResume);
        }
        self.session_state = PlaySessionState::Playing;
        self.sync_loop()
            .map_err(|error| SessionPlayError::ResumeFailed(Box::new(error)))
    }

    pub(super) fn viewport(&self) -> PlayViewport {
        self.viewport
    }

    /// Send the Game View's size to the session. A session that draws its
    /// own frames gets a ring of the new size and scale too, and the Game
    /// View keeps showing the ring before until the session presents into it.
    pub(super) fn set_viewport(&mut self, viewport: PlayViewport) -> Result<(), SessionPlayError> {
        self.backend()?;
        if self.viewport_sent && viewport == self.viewport {
            return Ok(());
        }
        self.viewport = viewport;
        self.send_viewport(viewport)
            .map_err(|error| SessionPlayError::ViewportUpdateFailed(Box::new(error)))?;
        self.viewport_sent = true;
        Ok(())
    }

    fn send_viewport(&mut self, viewport: PlayViewport) -> Result<(), PlayError> {
        let backend = self.backend.as_mut().expect("backend checked above");
        backend.set_viewport(viewport)?;
        if self.frames.as_ref().is_some_and(|frames| !frames.fits(viewport)) {
            self.present_new_ring(viewport)?;
            // The session mapped the new ring before it answered.
            self.unlink_ring();
        }
        Ok(())
    }

    /// Hand a session that draws its own frames a new ring of `viewport`'s
    /// size and scale. Its file stays until the caller knows the session
    /// maps it.
    fn present_new_ring(&mut self, viewport: PlayViewport) -> Result<(), PlayError> {
        let (Some(backend), Some(frames)) = (self.backend.as_mut(), self.frames.as_mut()) else {
            return Ok(());
        };
        let ring = self.sharing.present(backend.as_mut(), viewport)?;
        frames.replace(ring, viewport.scale_factor);
        Ok(())
    }

    /// Let the rings sessions present into keep their frames in textures
    /// `exporter` makes.
    pub(super) fn set_frame_exporter(&mut self, exporter: Arc<dyn FrameSlotExporter>) {
        self.sharing.set_exporter(exporter);
    }

    fn unlink_ring(&mut self) {
        if let Some(frames) = &mut self.frames {
            frames.unlink();
        }
    }

    /// Whether the session runs on a loop of its own, as the play child does.
    pub(super) fn has_own_loop(&self) -> bool {
        self.own_loop.is_some()
    }

    /// The size a session that draws its own frames draws them at, while it
    /// is active.
    pub(super) fn frame_size(&self) -> Option<(u32, u32)> {
        self.frames
            .as_ref()
            .filter(|_| self.session_state.is_active())
            .map(PlayFrames::size)
    }

    /// The ring holding the frame the Game View shows, while a session that
    /// draws its own frames is active.
    pub(super) fn frames(&self) -> Option<&FrameRing> {
        self.frames
            .as_ref()
            .filter(|_| self.session_state.is_active())
            .map(PlayFrames::shown)
    }

    /// Advance the session by `frames` frames, or, while Play runs on the
    /// backend's own loop, collect what that loop did since the last call.
    /// The world travels with the step while a panel shows it. The logs come
    /// back even when the session failed, so the console shows what the game
    /// said before it stopped.
    pub(super) fn step(&mut self, frames: u32) -> (Vec<PlayLog>, Result<(), SessionPlayError>) {
        if self.backend.is_none() {
            return (Vec::new(), Err(SessionPlayError::NoBackend));
        }
        if !self.session_state.is_active() {
            return (Vec::new(), Err(SessionPlayError::NoActiveSession));
        }
        let resume_state = match self.session_state {
            PlaySessionState::Paused | PlaySessionState::Stepping => PlaySessionState::Paused,
            PlaySessionState::Playing => PlaySessionState::Playing,
            _ => {
                return (Vec::new(), Err(SessionPlayError::CannotStep));
            }
        };
        if let Err(error) = self.send_key_labels().and_then(|()| self.sync_loop()) {
            return (Vec::new(), Err(SessionPlayError::StepFailed(Box::new(error))));
        }
        self.session_state = PlaySessionState::Stepping;
        let query = self.world_query();
        let backend = self.backend.as_mut().expect("backend checked above");
        let (logs, outcome, world, camera_status) = if self.own_loop == Some(PlayRunMode::Running) {
            match backend.poll(query) {
                Ok(progress) => {
                    self.frame = progress.frame;
                    self.game_window.report(&progress);
                    self.failed_loads.extend(progress.failed_loads);
                    let outcome = progress
                        .runtime_error
                        .map_or(Ok(()), |error| Err(PlayError::backend(error)));
                    (progress.logs, outcome, progress.world, progress.camera_status)
                }
                Err(error) => (Vec::new(), Err(error), None, None),
            }
        } else {
            match backend.step(frames) {
                Ok(result) => {
                    self.frame = result.frame;
                    self.failed_loads.extend(result.failed_loads);
                    // A backend with a loop of its own reports what its game
                    // asks its window for in its polls, as it changes.
                    if self.own_loop.is_none() {
                        self.game_window.read(&**backend);
                    }
                    let world = query.map(|query| backend.snapshot_since(query).map_err(|error| error.to_string()));
                    let camera_status = backend.camera_status();
                    (result.logs, Ok(()), world, camera_status)
                }
                Err(error) => (Vec::new(), Err(error), None, None),
            }
        };
        if let Some(frames) = &mut self.frames {
            frames.settle();
        }
        let outcome = self
            .finish_step(outcome, resume_state)
            .map_err(|error| SessionPlayError::StepFailed(Box::new(error)));
        let world = if outcome.is_ok() {
            self.accept_stepped_world(query, world, camera_status).map(|_| ())
        } else {
            Ok(())
        };
        // A resize the session refused the textures for says so here.
        let logs = self.sharing.take_report().into_iter().chain(logs).collect();
        (logs, outcome.and(world))
    }

    /// Bring a backend's own loop in line with the session: it runs while
    /// Play does and holds still otherwise.
    fn sync_loop(&mut self) -> Result<(), PlayError> {
        let Some(current) = self.own_loop else {
            return Ok(());
        };
        let wanted = if self.session_state == PlaySessionState::Playing {
            PlayRunMode::Running
        } else {
            PlayRunMode::Paused
        };
        if current == wanted {
            return Ok(());
        }
        self.backend
            .as_mut()
            .expect("a backend with a loop of its own is installed")
            .set_run_mode(wanted)?;
        self.own_loop = Some(wanted);
        // What a running loop did after its last poll is still unread.
        if current == PlayRunMode::Running {
            self.world_may_change();
        }
        Ok(())
    }

    pub(super) fn exit(&mut self) -> Result<&'static str, SessionPlayError> {
        let Some(backend) = self.backend.as_ref() else {
            return Err(SessionPlayError::NoBackend);
        };
        if !self.session_state.can_stop() && !backend.is_active() {
            return Ok("Play mode is already stopped.");
        }
        self.session_state = PlaySessionState::Stopping;
        self.own_loop = None;
        let outcome = self.backend.as_mut().expect("backend checked above").exit();
        self.frames = None;
        self.frame = 0;
        self.viewport_sent = false;
        self.reset_world();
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
                Err(SessionPlayError::ExitFailed(Box::new(error)))
            }
        }
    }

    pub(super) fn snapshot(&self) -> Result<acacia_node::NodeFile, SessionPlayError> {
        let backend = self.backend()?;
        if !self.session_state.is_active() {
            return Err(SessionPlayError::NoActiveSession);
        }
        backend
            .snapshot()
            .map_err(|error| SessionPlayError::SnapshotFailed(Box::new(error)))
    }

    pub(super) fn send_command(&mut self, script: &str, field: &str, value: &str) -> Result<(), SessionPlayError> {
        let backend = self.backend_mut()?;
        backend
            .send_command(script, field, value)
            .map_err(|error| SessionPlayError::SendCommandFailed(Box::new(error)))?;
        self.world_may_change();
        Ok(())
    }

    pub(super) fn require_backend(&self) -> Result<(), SessionPlayError> {
        self.backend().map(|_| ())
    }

    pub(super) fn render_frame(
        &mut self,
        world: &mut acacia_node::NodeFile,
        project_root: &Path,
        width: u32,
        height: u32,
        output: &Path,
    ) -> Result<RenderedFrame, SessionPlayError> {
        // A session that draws its own frames answers with the frame it drew,
        // so only one the editor draws needs the live transforms.
        if self.is_runtime_active() && self.frames.is_none() {
            let backend = self.backend.as_ref().expect("backend checked above");
            if let Ok(live) = backend.snapshot() {
                overlay_live_transforms(world, &live);
            }
        }
        let rendered = self
            .backend
            .as_mut()
            .expect("backend checked before world serialization")
            .render_frame(world, project_root, width, height, output);
        let frame = rendered
            .inspect_err(|error| self.keep_failed_load(error))
            .map_err(|error| SessionPlayError::RenderFailed(Box::new(error)))?;
        self.failed_loads.extend(frame.failed_loads.iter().cloned());
        Ok(frame)
    }

    pub(super) fn bake_nav_mesh(
        &mut self,
        vertices: &[f32],
        indices: &[u32],
        params: &NavBakeParams,
    ) -> Result<NavBakeReport, SessionPlayError> {
        let backend = self.backend_mut()?;
        backend
            .bake_nav_mesh(vertices, indices, params)
            .map_err(|error| SessionPlayError::NavmeshBakeFailed(Box::new(error)))
    }

    pub(super) fn apply_node(&mut self, node: &acacia_node::NodeData, edit: &LiveNodeEdit) -> Result<(), PlayError> {
        self.backend
            .as_mut()
            .expect("active backend checked above")
            .apply_node(node, edit)?;
        self.world_may_change();
        Ok(())
    }

    pub(super) fn active_has_scripts(&self) -> bool {
        self.backend
            .as_ref()
            .is_some_and(|backend| backend.is_active() && backend.scripts_loaded())
    }

    pub(super) fn reload_active_scripts(
        &mut self,
        project_root: &Path,
    ) -> Result<ScriptReloadResult, SessionPlayError> {
        let backend = self.backend.as_mut().ok_or(SessionPlayError::NoBackendForReload)?;
        if !backend.is_active() {
            return Err(SessionPlayError::NoActiveSessionForReload);
        }
        if !backend.scripts_loaded() {
            return Err(SessionPlayError::NoLoadedScripts);
        }
        // A restarted child must receive its input metadata before it can
        // poll its first frame. The reload restores the backend's current mode.
        if self.own_loop == Some(PlayRunMode::Running) {
            backend
                .set_run_mode(PlayRunMode::Paused)
                .map_err(|error| SessionPlayError::Backend(Box::new(error)))?;
            self.own_loop = Some(PlayRunMode::Paused);
        }
        // A reload may restart the session in a new process, which maps the
        // ring by its path, so it gets a ring whose file stays until the
        // reload is done.
        self.present_new_ring(self.viewport)
            .map_err(|error| SessionPlayError::Backend(Box::new(error)))?;
        let result = self
            .backend
            .as_mut()
            .expect("backend checked above")
            .reload_scripts(project_root)
            .map_err(|error| SessionPlayError::Backend(Box::new(error)));
        self.unlink_ring();
        // A reload may restart the session, which then holds neither the
        // Game View's size nor a record of the world it sent, and the game
        // asks for its cursor and its text input again.
        self.viewport_sent = false;
        self.game_window = Default::default();
        self.reset_world();
        self.key_labels_sent = false;
        if result.is_ok() {
            self.send_key_labels()
                .and_then(|()| self.sync_loop())
                .map_err(|error| SessionPlayError::Backend(Box::new(error)))?;
        }
        result
    }

    pub(super) fn take_failed_loads(&mut self) -> Vec<crate::play::PlayFailedLoad> {
        std::mem::take(&mut self.failed_loads)
    }

    pub(super) fn refresh_imports(&mut self) -> Result<(), SessionPlayError> {
        self.backend_mut()?
            .refresh_imports()
            .map_err(|error| SessionPlayError::RefreshImportsFailed(Box::new(error)))
    }

    pub(super) fn stop_for_script_reload(&mut self) -> Result<(), SessionPlayError> {
        let backend = self.backend.as_mut().ok_or(SessionPlayError::NoBackendForReload)?;
        backend
            .exit()
            .map_err(|error| SessionPlayError::Backend(Box::new(error)))?;
        self.own_loop = None;
        self.frames = None;
        self.viewport_sent = false;
        self.reset_world();
        self.session_state = PlaySessionState::Stopped;
        Ok(())
    }

    fn finish_step<T>(
        &mut self,
        outcome: Result<T, PlayError>,
        success_state: PlaySessionState,
    ) -> Result<T, PlayError> {
        match outcome {
            Ok(result) => {
                self.session_state = success_state;
                Ok(result)
            }
            Err(error) => {
                self.session_state = if self.is_runtime_active() {
                    PlaySessionState::Stopping
                } else {
                    PlaySessionState::Failed
                };
                self.keep_failed_load(&error);
                Err(error)
            }
        }
    }

    /// Keep the load an error names as one that did not decode.
    fn keep_failed_load(&mut self, error: &PlayError) {
        if let PlayError::Undecodable { load, .. } = error {
            self.failed_loads.push(load.clone());
        }
    }

    pub(super) fn accept_logs(&mut self, contains_error: bool) {
        if contains_error && self.console_error_pause_enabled && self.session_state == PlaySessionState::Playing {
            self.session_state = PlaySessionState::Paused;
            // Only a backend that lost its process fails to take a run
            // mode, and its next answer reports that loss on its own.
            let _ = self.sync_loop();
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

/// Present into a new ring of `viewport`'s size, or log why the Game View
/// cannot show Play.
fn present_frames(
    sharing: &mut FrameSharing,
    backend: &mut (dyn PlayModeBackend + Send),
    viewport: PlayViewport,
    logs: &mut Vec<PlayLog>,
) -> Option<PlayFrames> {
    match sharing.present(backend, viewport) {
        Ok(ring) => Some(PlayFrames::new(ring, viewport.scale_factor)),
        Err(error) => {
            logs.push(PlayLog::new(
                PlayLogLevel::Warn,
                format!("The Game View cannot show Play: {error}"),
                "play",
            ));
            None
        }
    }
}
