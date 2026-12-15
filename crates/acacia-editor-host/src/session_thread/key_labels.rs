use super::{PoisonError, SessionHandle, SessionMessage};

impl SessionHandle {
    /// Queue platform metadata in the same ordered channel as Play commands.
    /// A busy session never blocks the application thread.
    pub fn set_play_key_labels(&self, labels: Vec<(String, String)>) -> bool {
        self.commands
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(SessionMessage::Submit(Box::new(move |state| {
                state.with_session(|session| {
                    if let Err(error) = session.set_play_key_labels(labels) {
                        session.push_console_entry(acacia_editor::state::ConsoleEntry::error(
                            error.to_string(),
                            "play",
                        ));
                    }
                });
            })))
            .is_ok()
    }
}
