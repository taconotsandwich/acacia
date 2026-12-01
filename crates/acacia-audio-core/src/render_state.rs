use serde::{Deserialize, Serialize};

/// Lifecycle state reported by an audio voice monitor or PCM stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum AudioRenderState {
    Pending = 0,
    Scheduled = 1,
    Playing = 2,
    Paused = 3,
    Stopping = 4,
    Finished = 5,
    Stopped = 6,
    Rejected = 7,
    Evicted = 8,
    Virtualized = 9,
}

impl AudioRenderState {
    pub fn from_code(code: u8) -> Self {
        match code {
            0 => Self::Pending,
            1 => Self::Scheduled,
            2 => Self::Playing,
            3 => Self::Paused,
            4 => Self::Stopping,
            5 => Self::Finished,
            6 => Self::Stopped,
            7 => Self::Rejected,
            9 => Self::Virtualized,
            _ => Self::Evicted,
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Finished | Self::Stopped | Self::Rejected | Self::Evicted)
    }
}
