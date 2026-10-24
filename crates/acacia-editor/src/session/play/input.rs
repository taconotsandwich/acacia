use super::PlayDomain;
use crate::play::{PlayCursor, PlayError, PlayInput, PlayInputState};

impl PlayDomain {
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

    /// Free the game's cursor. The game's window holds the free one from
    /// now on, in the shape it had, so the editor knows it without waiting
    /// for the game to say.
    pub(super) fn free_cursor(&mut self) -> Result<(), String> {
        self.send_input(PlayInput::FreeCursor)?;
        self.cursor = PlayCursor {
            icon: self.cursor.icon,
            ..PlayCursor::FREE
        };
        Ok(())
    }
}
