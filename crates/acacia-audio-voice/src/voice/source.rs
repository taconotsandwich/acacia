use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AudioPlaybackState {
    Inactive,
    Playing,
    Paused,
    Stopping,
    Virtualized,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VoiceSource {
    Buffer,
    Streaming,
    OneShot,
}
