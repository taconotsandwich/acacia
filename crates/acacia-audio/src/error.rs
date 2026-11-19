use thiserror::Error;

#[derive(Debug, Error)]
pub enum AudioError {
    #[error(
        "audio memory budget {category:?} exceeded: requested {requested} bytes, {available} available"
    )]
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
    Io(#[from] std::io::Error),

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
    InvalidParameter {
        name: &'static str,
        reason: &'static str,
    },
    #[error("invalid audio event: {0}")]
    InvalidEvent(String),

    #[error(transparent)]
    InvalidGraph(#[from] crate::GraphError),

    #[error("audio device error: {0}")]
    Device(String),

    #[error("audio device lost: {0}")]
    DeviceLost(String),

    #[error("microphone permission is {0}")]
    InputPermission(crate::AudioInputPermission),
}
