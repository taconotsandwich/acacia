use std::fmt;

use acacia_audio::AudioInspectionError;
use acacia_editor_rs::EditorContextError;

mod client;
mod link;

/// Failure when connecting to or sending live audio edits to a running game.
#[derive(Debug)]
pub enum LiveError {
    ThreadSpawn(std::io::Error),
    NotPlaying,
    NotInspected,
    TooManyPendingEdits,
    ThreadStopped,
    NoProjectOpen,
    SessionUnavailable,
    InvalidSessionId { raw: String, source: uuid::Error },
    Inspection(AudioInspectionError),
    EditorContext(EditorContextError),
}

impl From<EditorContextError> for LiveError {
    fn from(error: EditorContextError) -> Self {
        Self::EditorContext(error)
    }
}

impl From<std::io::Error> for LiveError {
    fn from(error: std::io::Error) -> Self {
        Self::ThreadSpawn(error)
    }
}

impl From<AudioInspectionError> for LiveError {
    fn from(error: AudioInspectionError) -> Self {
        Self::Inspection(error)
    }
}

impl fmt::Display for LiveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ThreadSpawn(error) => write!(f, "Could not start the live audio thread: {error}"),
            Self::NotPlaying => write!(f, "No game is playing."),
            Self::NotInspected => write!(f, "The game's audio has not been inspected yet."),
            Self::TooManyPendingEdits => write!(f, "The game is not answering fast enough to take more edits."),
            Self::ThreadStopped => write!(f, "The live audio thread has stopped."),
            Self::NoProjectOpen => write!(f, "No project is open."),
            Self::SessionUnavailable => write!(f, "The Play inspection session is unavailable."),
            Self::InvalidSessionId { raw, source } => {
                write!(f, "Invalid Play inspection session id '{raw}': {source}")
            }
            Self::Inspection(error) => write!(f, "{error}"),
            Self::EditorContext(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for LiveError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ThreadSpawn(error) => Some(error),
            Self::InvalidSessionId { source, .. } => Some(source),
            Self::Inspection(error) => Some(error),
            Self::EditorContext(error) => Some(error),
            _ => None,
        }
    }
}

pub use client::{
    LiveClient, LiveCommandId, LiveCommandState, LiveObservation, LiveOptions, LiveStatus, MIN_INSPECT_EVERY,
};
pub use link::LiveLink;

#[cfg(test)]
#[path = "../tests/live.rs"]
mod tests;
