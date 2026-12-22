use acacia_audio::AudioInspectionError;
use acacia_editor_rs::EditorContextError;

mod client;
mod link;

/// Failure when connecting to or sending live audio edits to a running game.
#[derive(Debug, thiserror::Error)]
pub enum LiveError {
    #[error("Could not start the live audio thread: {0}")]
    ThreadSpawn(#[from] std::io::Error),
    #[error("No game is playing.")]
    NotPlaying,
    #[error("The game's audio has not been inspected yet.")]
    NotInspected,
    #[error("The game is not answering fast enough to take more edits.")]
    TooManyPendingEdits,
    #[error("The live audio thread has stopped.")]
    ThreadStopped,
    #[error("No project is open.")]
    NoProjectOpen,
    #[error("The Play inspection session is unavailable.")]
    SessionUnavailable,
    #[error("Invalid Play inspection session id '{raw}': {source}")]
    InvalidSessionId {
        raw: String,
        #[source]
        source: uuid::Error,
    },
    #[error("{0}")]
    Inspection(#[from] AudioInspectionError),
    #[error("{0}")]
    EditorContext(#[from] EditorContextError),
}

pub use client::{
    LiveClient, LiveCommandId, LiveCommandState, LiveObservation, LiveOptions, LiveStatus, MIN_INSPECT_EVERY,
};
pub use link::LiveLink;

#[cfg(test)]
#[path = "../tests/live.rs"]
mod tests;
