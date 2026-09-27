use serde::{Deserialize, Serialize};

use crate::AudioError;

/// Buffer policy for subsequently opened or reopened encoded clip streams.
/// Existing decoder jobs keep their original policy until a seek or loop edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StreamBufferOptions {
    /// Per-stream ring capacity in milliseconds, in 1..=10000.
    pub ring_ms: u32,
    /// Maximum source frames decoded per job per worker round, in 128..=16384.
    pub decode_frames: u32,
}

pub(crate) fn default_decode_frames() -> u32 {
    1024
}

impl Default for StreamBufferOptions {
    fn default() -> Self {
        Self {
            ring_ms: 1500,
            decode_frames: default_decode_frames(),
        }
    }
}

impl StreamBufferOptions {
    pub fn validate(self) -> Result<(), AudioError> {
        if !(1..=10_000).contains(&self.ring_ms) {
            return Err(AudioError::InvalidParameter {
                name: "stream_ring_ms",
                reason: "must be in 1..=10000",
            });
        }
        if !(128..=16_384).contains(&self.decode_frames) {
            return Err(AudioError::InvalidParameter {
                name: "stream_decode_frames",
                reason: "must be in 128..=16384",
            });
        }
        Ok(())
    }
}
