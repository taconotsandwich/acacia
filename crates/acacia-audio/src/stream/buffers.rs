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
    /// Target ring occupancy for realtime decoding, in 1..=100 percent.
    /// Manual rendering refills to capacity to guarantee synchronous progress.
    pub refill_percent: u32,
    /// Ring occupancy required to start, in 0..=refill_percent. Zero starts immediately.
    pub prebuffer_percent: u32,
}

pub(crate) fn default_decode_frames() -> u32 {
    1024
}

pub(crate) fn default_refill_percent() -> u32 {
    50
}

pub(crate) fn default_prebuffer_percent() -> u32 {
    25
}

pub(crate) fn threshold_frames(capacity: usize, percent: u32) -> usize {
    let percent = percent as usize;
    (capacity / 100) * percent + ((capacity % 100) * percent).div_ceil(100)
}

impl Default for StreamBufferOptions {
    fn default() -> Self {
        Self {
            ring_ms: 1500,
            decode_frames: default_decode_frames(),
            refill_percent: default_refill_percent(),
            prebuffer_percent: default_prebuffer_percent(),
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
        if !(1..=100).contains(&self.refill_percent) {
            return Err(AudioError::InvalidParameter {
                name: "stream_refill_percent",
                reason: "must be in 1..=100",
            });
        }
        if self.prebuffer_percent > self.refill_percent {
            return Err(AudioError::InvalidParameter {
                name: "stream_prebuffer_percent",
                reason: "must be in 0..=stream_refill_percent",
            });
        }
        Ok(())
    }
}
