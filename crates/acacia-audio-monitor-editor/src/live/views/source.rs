//! What a view needs from the link, so that its tests can also script the link.

use std::sync::Arc;

use acacia_audio::AudioLiveEdit;

use acacia_audio_session_editor::live::{
    LiveClient, LiveCommandId, LiveCommandState, LiveLink, LiveObservation, LiveStatus,
};

pub trait LiveSource {
    type CommandId: Copy;

    /// See [`LiveLink::status`].
    fn status(&self) -> Option<LiveStatus>;
    /// See [`LiveLink::observation`].
    fn observation(&self) -> Option<Arc<LiveObservation>>;
    /// See [`LiveLink::send`].
    fn send(&mut self, edit: AudioLiveEdit) -> Result<Self::CommandId, String>;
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

    fn send(&mut self, edit: AudioLiveEdit) -> Result<LiveCommandId, String> {
        LiveLink::send(self, edit).map_err(|error| error.to_string())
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

    fn send(&mut self, edit: AudioLiveEdit) -> Result<LiveCommandId, String> {
        LiveClient::send(self, edit).map_err(|error| error.to_string())
    }

    fn command(&self, id: LiveCommandId) -> Option<LiveCommandState> {
        LiveClient::command(self, id).cloned()
    }
}

/// A mix edit in its wire form, the one route to a type the runtime keeps to
/// itself.
pub fn mix_edit(edit: serde_json::Value) -> Result<AudioLiveEdit, String> {
    serde_json::from_value(serde_json::json!({"operation": "mix", "edit": edit})).map_err(|error| error.to_string())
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
