use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum AudioPlaybackState {
    Invalid,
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
