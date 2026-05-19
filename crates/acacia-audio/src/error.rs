use thiserror::Error;

#[derive(Debug, Error)]
pub enum AudioError {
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
}
