use std::sync::Arc;

use crate::play::{
    PlayError, PlayInput, PlayInputMirror, PlayInputQuery, PlayInputState, PlaySessionState,
};
use crate::session::EditorSession;

/// The checks of the key names the editor sends a play session: each linked
/// package that reads keys checks the names it knows.
#[linkme::distributed_slice]
pub static PLAY_KEY_CHECKS: [fn(&str) -> Result<(), String>];

/// Check `key` against every linked package that reads keys.
pub(super) fn check_play_key(key: &str) -> Result<(), String> {
    PLAY_KEY_CHECKS.iter().try_for_each(|check| check(key))
}

#[derive(Debug, Default)]
pub(super) struct PlayInputView {
    mirror: PlayInputMirror,
    state: Arc<PlayInputState>,
    visible: bool,
    trace_paused: bool,
    error: Option<String>,
}

impl PlayInputView {
    pub(super) fn reset(&mut self) {
        self.mirror = PlayInputMirror::default();
        self.state = Arc::default();
        self.error = None;
        self.trace_paused = false;
    }
}

impl EditorSession {
    pub fn set_play_input_view(&mut self, visible: bool) {
        self.play.input.visible = visible;
    }

    pub fn set_play_input_trace_paused(&mut self, paused: bool) {
        self.play.input.trace_paused = paused;
    }

    pub fn play_input_trace_paused(&self) -> bool {
        self.play.input.trace_paused
    }

    pub fn sync_play_input(&mut self) -> bool {
        self.play.sync_input()
    }

    pub fn play_input_snapshot(&self) -> Arc<PlayInputState> {
        Arc::clone(&self.play.input.state)
    }

    pub fn play_input_error(&self) -> Option<&str> {
        self.play.input.error.as_deref()
    }
}

impl super::PlayDomain {
    /// Fetch input only while its panel is visible. Inspection failures are
    /// displayed in that panel and do not stop the running game.
    pub(super) fn sync_input(&mut self) -> bool {
        if !self.input.visible
            || !matches!(
                self.session_state,
                PlaySessionState::Playing | PlaySessionState::Paused
            )
        {
            return false;
        }
        let Some(backend) = self.backend.as_mut() else {
            return false;
        };
        let input = &mut self.input;
        match backend.input_state_since(PlayInputQuery {
            since: input.mirror.revision(),
            trace: !input.trace_paused,
        }) {
            Ok(diff) => {
                let recovered = input.error.take().is_some();
                let changed = input.mirror.apply(diff);
                if changed {
                    input.state = Arc::new(input.mirror.state().clone());
                }
                recovered || changed
            }
            Err(error) => {
                let error = error.to_string();
                let changed = input.error.as_ref() != Some(&error);
                input.error = Some(error);
                changed
            }
        }
    }
}

impl super::PlayDomain {
    pub(super) fn set_key_labels(&mut self, labels: Vec<(String, String)>) -> Result<(), String> {
        if self.key_labels.as_ref() != Some(&labels) {
            self.key_labels = Some(labels);
            self.key_labels_sent = false;
        }
        if self.session_state.is_active() {
            self.send_key_labels().map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    pub(super) fn send_key_labels(&mut self) -> Result<(), PlayError> {
        if self.key_labels_sent {
            return Ok(());
        }
        if let Some(labels) = &self.key_labels {
            self.backend
                .as_mut()
                .expect("play backend is installed")
                .send_input(PlayInput::KeyLabels(labels.clone()))?;
            self.key_labels_sent = true;
        }
        Ok(())
    }

    pub(super) fn input_state(&self) -> Result<PlayInputState, String> {
        let backend = self.backend()?;
        backend
            .input_state()
            .map_err(|error| format!("Game view input state failed: {error}"))
    }

    pub(super) fn send_input(&mut self, input: PlayInput) -> Result<(), String> {
        let backend = self.backend_mut()?;
        backend
            .send_input(input)
            .map_err(|error| format!("Send input failed: {error}"))
    }
}
