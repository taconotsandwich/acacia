use std::fmt;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum AudioError {
    #[error("audio memory budget {category:?} exceeded: requested {requested} bytes, {available} available")]
    MemoryBudget {
        category: Option<crate::AudioMemoryCategory>,
        requested: u64,
        available: u64,
    },

    #[error("unsupported audio format: {0}")]
    UnsupportedFormat(String),

    #[error("decode error: {0}")]
    Decode(String),

    #[error("seek out of range: requested frame {requested}, total {total}")]
    SeekOutOfRange { requested: u64, total: u64 },

    #[error("I/O error: {0}")]
    IO(#[from] std::io::Error),

    #[error("no voice slot available")]
    NoVoiceSlot,

    #[error("invalid bus: {0}")]
    InvalidBus(String),

    #[error("audio clip has invalid format metadata")]
    InvalidClipMetadata,

    #[error("audio clip has {channels} channels; the render limit is {max_channels}")]
    TooManyChannels { channels: u16, max_channels: u16 },

    #[error("audio clip sample-rate ratio {ratio:.3} exceeds the render limit {max_ratio:.3}")]
    SampleRateRatioExceeded { ratio: f64, max_ratio: f32 },

    #[error("audio command queue full")]
    CommandQueueFull,

    #[error("invalid audio parameter {name}: {reason}")]
    InvalidParameter { name: &'static str, reason: &'static str },
    #[error("invalid audio event: {0}")]
    InvalidEvent(String),

    /// The text of the [`GraphError`] a source graph was refused for.
    #[error("{0}")]
    InvalidGraph(String),

    #[error("audio device error: {0}")]
    Device(String),

    #[error("audio device lost: {0}")]
    DeviceLost(String),

    #[error("microphone permission is {0}")]
    InputPermission(AudioInputPermission),
}

impl From<GraphError> for AudioError {
    fn from(error: GraphError) -> Self {
        Self::InvalidGraph(error.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("source graph {location}: {message}")]
pub struct GraphError {
    pub node: Option<u32>,
    pub pin: Option<String>,
    pub message: String,
    location: String,
}

pub trait GraphErrorInternal: Sized {
    fn new(node: Option<u32>, pin: Option<&str>, message: impl Into<String>) -> Self;
}

impl GraphErrorInternal for GraphError {
    /// The source graph validator's error for a node, a pin, or the whole
    /// definition when both are `None`.
    fn new(node: Option<u32>, pin: Option<&str>, message: impl Into<String>) -> Self {
        let location = match (node, pin) {
            (Some(node), Some(pin)) => format!("node {node} pin '{pin}'"),
            (Some(node), None) => format!("node {node}"),
            (None, Some(pin)) => format!("output '{pin}'"),
            (None, None) => "definition".into(),
        };
        Self {
            node,
            pin: pin.map(str::to_owned),
            message: message.into(),
            location,
        }
    }
}

/// Whether the app may open the microphone.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioInputPermission {
    /// Nobody has asked the user yet; `AudioInput::request_permission` does.
    #[default]
    Undetermined,
    /// The system is asking; the answer arrives as
    /// an `AudioInputPermissionChanged` event.
    Pending,
    Granted,
    /// The user refused. Android may ask once more; the other platforms send
    /// the user to their settings.
    Denied,
}

impl AudioInputPermission {
    /// Stable ABI discriminant matching C# `AudioInputPermission`.
    #[doc(hidden)]
    pub const fn code(self) -> u8 {
        match self {
            Self::Undetermined => 0,
            Self::Pending => 1,
            Self::Granted => 2,
            Self::Denied => 3,
        }
    }
}

impl fmt::Display for AudioInputPermission {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Undetermined => "undetermined",
            Self::Pending => "pending",
            Self::Granted => "granted",
            Self::Denied => "denied",
        })
    }
}

pub fn decode_error(message: &str) -> AudioError {
    AudioError::Decode(message.to_string())
}

#[cfg(test)]
#[path = "tests/error.rs"]
mod tests;
