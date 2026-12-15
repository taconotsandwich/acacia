//! What a view needs from the link, so that its tests can also script the link.

use std::fmt;
use std::sync::Arc;

use acacia_audio::AudioLiveEdit;

use acacia_audio_session_editor::live::{
    LiveClient, LiveCommandId, LiveCommandState, LiveError, LiveLink, LiveObservation, LiveStatus,
};

/// Failure when building or sending a live audio edit through a [`LiveSource`].
#[derive(Debug)]
pub enum LiveSourceError {
    Live(LiveError),
    InvalidEdit(serde_json::Error),
    ReadOnly,
}

impl From<LiveError> for LiveSourceError {
    fn from(error: LiveError) -> Self {
        Self::Live(error)
    }
}

impl From<serde_json::Error> for LiveSourceError {
    fn from(error: serde_json::Error) -> Self {
        Self::InvalidEdit(error)
    }
}

impl fmt::Display for LiveSourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Live(error) => write!(f, "{error}"),
            Self::InvalidEdit(error) => write!(f, "{error}"),
            Self::ReadOnly => write!(f, "The live audio source is read-only."),
        }
    }
}

impl std::error::Error for LiveSourceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Live(error) => Some(error),
            Self::InvalidEdit(error) => Some(error),
            Self::ReadOnly => None,
        }
    }
}

pub trait LiveSource {
    type CommandId: Copy;

    /// See [`LiveLink::status`].
    fn status(&self) -> Option<LiveStatus>;
    /// See [`LiveLink::observation`].
    fn observation(&self) -> Option<Arc<LiveObservation>>;
    /// See [`LiveLink::send`].
    fn send(&mut self, edit: AudioLiveEdit) -> Result<Self::CommandId, LiveSourceError>;
    /// See [`LiveLink::command`].
    fn command(&self, id: Self::CommandId) -> Option<LiveCommandState>;
}

impl LiveSource for LiveLink {
    type CommandId = LiveCommandId;

    fn status(&self) -> Option<LiveStatus> {
        LiveLink::status(self)
    }

    fn observation(&self) -> Option<Arc<LiveObservation>> {
        LiveLink::observation(self)
    }

    fn send(&mut self, edit: AudioLiveEdit) -> Result<LiveCommandId, LiveSourceError> {
        Ok(LiveLink::send(self, edit)?)
    }

    fn command(&self, id: LiveCommandId) -> Option<LiveCommandState> {
        LiveLink::command(self, id)
    }
}

impl LiveSource for LiveClient {
    type CommandId = LiveCommandId;

    fn status(&self) -> Option<LiveStatus> {
        Some(LiveClient::status(self).clone())
    }

    fn observation(&self) -> Option<Arc<LiveObservation>> {
        LiveClient::observation(self).cloned()
    }

    fn send(&mut self, edit: AudioLiveEdit) -> Result<LiveCommandId, LiveSourceError> {
        Ok(LiveClient::send(self, edit)?)
    }

    fn command(&self, id: LiveCommandId) -> Option<LiveCommandState> {
        LiveClient::command(self, id).cloned()
    }
}

/// A mix edit in its wire form, the one route to a type the runtime keeps to
/// itself.
pub fn mix_edit(edit: serde_json::Value) -> Result<AudioLiveEdit, LiveSourceError> {
    Ok(serde_json::from_value(
        serde_json::json!({"operation": "mix", "edit": edit}),
    )?)
}

/// Says how the connection stands.
pub fn status_line(status: Option<&LiveStatus>, seen: bool) -> String {
    let connecting = || "Connecting to the game's audio.".to_owned();
    match status {
        None => "Not playing.".to_owned(),
        Some(LiveStatus::Waiting { reason: Some(reason) }) => reason.clone(),
        Some(LiveStatus::Waiting { reason: None } | LiveStatus::Connecting) => connecting(),
        Some(LiveStatus::Connected { .. }) if !seen => connecting(),
        Some(LiveStatus::Connected { .. }) => "Live.".to_owned(),
        Some(LiveStatus::Stalled { .. }) => "The game's audio is not answering: these are its last values.".to_owned(),
        Some(LiveStatus::Refused { message }) => message.clone(),
    }
}
