use std::path::Path;
use std::sync::Arc;

use acacia_scripting_core::ScriptReloadMode;

use crate::play::{PlayError, PlayLog, PlayModeBackend, PlaySessionState, PlayViewport, ScriptReloadResult};

use super::frames::FrameSlotExporter;
use super::instance::PlayInstance;
use super::{GameStart, PlayDomain, PlayStatus, SessionPlayError};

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
        self.instances[0].backend = Some(Box::new(backend));
        Ok(())
    }

    /// The state of Play as a whole.
    pub(super) fn state(&self) -> PlaySessionState {
        self.session_state
    }

    pub(super) fn is_runtime_active(&self) -> bool {
        self.instances.iter().any(PlayInstance::has_active_backend)
    }

    /// Whether a game runs on a loop of its own, as the play child does.
    pub(super) fn has_own_loop(&self) -> bool {
        self.instances.iter().any(PlayInstance::has_own_loop)
    }

    pub(super) fn status(&self) -> PlayStatus {
        PlayStatus {
            state: self.session_state,
            backend_active: self.is_runtime_active(),
            scripts_loaded: self.instances.iter().any(PlayInstance::has_loaded_scripts),
            frame: self.focused().frame,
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
        if self.first().backend.is_none() {
            return Err("No play backend is installed.".to_string());
        }
        if !self.session_state.can_enter() {
            return Err("A play session is already active.".to_string());
        }
        Ok(self.console_clear_on_play)
    }

    /// Start `games` in their order, all of them or none.
    ///
    /// Enter reports the backend's own error, unflattened: the editor shell
    /// recovers from one of its variants (a native plugin that was never
    /// built), and a message cannot be matched on without pinning its wording.
    pub(super) fn enter(&mut self, games: &[GameStart], project_root: &Path) -> Result<Vec<PlayLog>, PlayError> {
        if games.is_empty() {
            return Err(PlayError::backend("Play has no game to start."));
        }
        self.add_instances(games.len())?;
        for (instance, game) in self.instances.iter_mut().zip(games) {
            instance.start_over(game);
        }
        let entered = run_play_native_build_steps(project_root).and_then(|()| self.enter_in_order(games, project_root));
        if entered.is_ok() {
            self.session_state = PlaySessionState::Playing;
            self.move_focus(self.first_to_show());
        } else {
            self.abandon_enter();
        }
        entered
    }

    pub(super) fn pause(&mut self) -> Result<(), SessionPlayError> {
        if !self.is_runtime_active() {
            return Err(SessionPlayError::NoActiveSession);
        }
        if !self.session_state.can_toggle_pause() {
            return Err(SessionPlayError::CannotPause);
        }
        self.session_state = PlaySessionState::Paused;
        let failures = self.each(PlayInstance::is_running, |_, game, _| game.pause());
        self.outcome(failures)
    }

    pub(super) fn resume(&mut self) -> Result<(), SessionPlayError> {
        if !self.is_runtime_active() {
            return Err(SessionPlayError::NoActiveSession);
        }
        if self.session_state != PlaySessionState::Paused {
            return Err(SessionPlayError::CannotResume);
        }
        self.session_state = PlaySessionState::Playing;
        let failures = self.each(PlayInstance::is_running, |_, game, _| game.resume());
        self.outcome(failures)
    }

    pub(super) fn viewport(&self) -> PlayViewport {
        self.game_view.viewport
    }

    /// Tell the games the Game View's size.
    pub(super) fn set_viewport(&mut self, viewport: PlayViewport) -> Result<(), SessionPlayError> {
        self.first().backend()?;
        self.game_view.viewport = viewport;
        let failures = self.send_viewport();
        self.outcome(failures)
    }

    /// Let the rings sessions present into keep their frames in textures
    /// `exporter` makes.
    pub(super) fn set_frame_exporter(&mut self, exporter: Arc<dyn FrameSlotExporter>) {
        self.game_view.frame_exporter = Some(exporter);
    }

    /// Advance the games by `frames` frames, or collect what they did on
    /// their own loops. The logs come back even when a game failed.
    pub(super) fn step(&mut self, frames: u32) -> (Vec<PlayLog>, Result<(), SessionPlayError>) {
        if let Err(error) = self.can_step() {
            return (Vec::new(), Err(error));
        }
        let mut logs = Vec::new();
        let mut failures = self.each(PlayInstance::is_running, |_, game, game_view| {
            let (said, outcome) = game.step(frames, game_view);
            logs.extend(said);
            outcome
        });
        failures.extend(self.follow_ended_games());
        let outcome = self.outcome(failures);
        self.drop_extras();
        (logs, outcome)
    }

    fn can_step(&self) -> Result<(), SessionPlayError> {
        self.first().backend()?;
        match self.session_state {
            PlaySessionState::Playing | PlaySessionState::Paused | PlaySessionState::Stepping => Ok(()),
            state if state.is_active() => Err(SessionPlayError::CannotStep),
            _ => Err(SessionPlayError::NoActiveSession),
        }
    }

    pub(super) fn exit(&mut self) -> Result<&'static str, SessionPlayError> {
        self.first().backend()?;
        if !self.session_state.can_stop() && !self.is_runtime_active() {
            return Ok("Play mode is already stopped.");
        }
        let failures = self.each(PlayInstance::can_stop, |_, game, _| game.exit());
        if failures.is_empty() {
            self.session_state = PlaySessionState::Stopped;
        } else {
            self.fail();
        }
        let outcome = self.outcome(failures);
        self.drop_extras();
        outcome.map(|()| "Exited play mode.")
    }

    pub(super) fn set_key_labels(&mut self, labels: Vec<(String, String)>) -> Result<(), SessionPlayError> {
        if self.game_view.key_labels.as_ref() != Some(&labels) {
            self.game_view.key_labels = Some(labels);
            for game in &mut self.instances {
                game.key_labels_sent = false;
            }
        }
        let failures = self.each(
            |game| game.state.is_active(),
            |_, game, game_view| {
                game.send_key_labels(game_view)
                    .map_err(|error| SessionPlayError::Backend(Box::new(error)))
            },
        );
        self.outcome(failures)
    }

    pub(super) fn reload_active_scripts(
        &mut self,
        project_root: &Path,
    ) -> Result<ScriptReloadResult, SessionPlayError> {
        if self.first().backend.is_none() {
            return Err(SessionPlayError::NoBackendForReload);
        }
        if !self.is_runtime_active() {
            return Err(SessionPlayError::NoActiveSessionForReload);
        }
        let mut reloads = Vec::new();
        let failures = self.each(
            |game| game.has_active_backend() && game.has_loaded_scripts(),
            |_, game, game_view| {
                let reload = game.reload_scripts(project_root, game_view)?;
                reloads.push((game.name().to_owned(), reload));
                Ok(())
            },
        );
        self.outcome(failures)?;
        whole_reload(reloads).ok_or(SessionPlayError::NoLoadedScripts)
    }

    pub(super) fn refresh_imports(&mut self) -> Result<(), SessionPlayError> {
        let failures = self.each(PlayInstance::has_active_backend, |_, game, _| game.refresh_imports());
        self.outcome(failures)
    }

    pub(super) fn accept_logs(&mut self, contains_error: bool) {
        if contains_error && self.console_error_pause_enabled && self.session_state == PlaySessionState::Playing {
            self.session_state = PlaySessionState::Paused;
            // Only a backend that lost its process fails to take a run
            // mode, and its next answer reports that loss on its own.
            let _ = self.each(PlayInstance::is_running, |_, game, _| game.pause());
        }
    }
}

/// What one script reload did to each game, by its name, as one result: a
/// full reload once any game took one. `None` when no game reloaded.
fn whole_reload(mut reloads: Vec<(String, ScriptReloadResult)>) -> Option<ScriptReloadResult> {
    if reloads.len() < 2 {
        return reloads.pop().map(|(_, reload)| reload);
    }
    let full = reloads.iter().any(|(_, reload)| reload.mode == ScriptReloadMode::Full);
    let messages: Vec<String> = reloads
        .iter()
        .map(|(name, reload)| format!("{name}: {}", reload.message))
        .collect();
    Some(ScriptReloadResult {
        mode: if full {
            ScriptReloadMode::Full
        } else {
            ScriptReloadMode::Patch
        },
        message: messages.join("; "),
    })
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
