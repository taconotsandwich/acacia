mod status;

use acacia_audio_core::engine::Validate;
use serde::{Deserialize, Serialize};
pub use status::AudioStreamBufferStatus;

use acacia_audio_core::AudioError;

/// Buffer policy for encoded clip streams. Live changes preserve source time
/// and unread PCM; a smaller ring waits for its unread frames to drain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct AudioStreamBufferOptions {
    /// Per-stream ring capacity in milliseconds, in 1..=10000.
    pub ring_ms: u32,
    /// Maximum source frames decoded per job per worker round, in 128..=16384.
    pub decode_frames: u32,
    /// Maximum bytes per filesystem read, in 256..=1048576. Parsers can request
    /// less, and cached bytes remain valid after a live change. Memory sources
    /// do not perform filesystem reads.
    pub read_chunk_bytes: u32,
    /// Target ring occupancy for realtime decoding, in 1..=100 percent.
    /// Manual rendering refills to capacity to guarantee synchronous progress.
    pub refill_percent: u32,
    /// Ring occupancy required to start, in 0..=refill_percent. Zero starts immediately.
    pub prebuffer_percent: u32,
}

impl AudioStreamBufferOptions {
    /// Replaces [`Self::ring_ms`].
    pub fn with_ring_ms(mut self, ring_ms: u32) -> Self {
        self.ring_ms = ring_ms;
        self
    }

    /// Replaces [`Self::decode_frames`].
    pub fn with_decode_frames(mut self, decode_frames: u32) -> Self {
        self.decode_frames = decode_frames;
        self
    }

    /// Replaces [`Self::read_chunk_bytes`].
    pub fn with_read_chunk_bytes(mut self, read_chunk_bytes: u32) -> Self {
        self.read_chunk_bytes = read_chunk_bytes;
        self
    }

    /// Replaces [`Self::refill_percent`].
    pub fn with_refill_percent(mut self, refill_percent: u32) -> Self {
        self.refill_percent = refill_percent;
        self
    }

    /// Replaces [`Self::prebuffer_percent`].
    pub fn with_prebuffer_percent(mut self, prebuffer_percent: u32) -> Self {
        self.prebuffer_percent = prebuffer_percent;
        self
    }
}

pub fn default_read_chunk_bytes() -> u32 {
    131_072
}

pub fn default_decode_frames() -> u32 {
    1024
}

pub fn default_refill_percent() -> u32 {
    50
}

pub fn default_prebuffer_percent() -> u32 {
    25
}

pub fn threshold_frames(capacity: usize, percent: u32) -> usize {
    let percent = percent as usize;
    (capacity / 100) * percent + ((capacity % 100) * percent).div_ceil(100)
}

impl Default for AudioStreamBufferOptions {
    fn default() -> Self {
        Self {
            ring_ms: 1500,
            decode_frames: default_decode_frames(),
            read_chunk_bytes: default_read_chunk_bytes(),
            refill_percent: default_refill_percent(),
            prebuffer_percent: default_prebuffer_percent(),
        }
    }
}

impl Validate for AudioStreamBufferOptions {
    fn validate(&self) -> Result<(), AudioError> {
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
        if !(256..=1_048_576).contains(&self.read_chunk_bytes) {
            return Err(AudioError::InvalidParameter {
                name: "stream_read_chunk_bytes",
                reason: "must be in 256..=1048576",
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

pub trait StreamBufferOptionsInternal: Sized {
    fn capacity_frames(self, source_rate: u32) -> Result<usize, AudioError>;
}

impl StreamBufferOptionsInternal for AudioStreamBufferOptions {
    fn capacity_frames(self, source_rate: u32) -> Result<usize, AudioError> {
        usize::try_from((u64::from(source_rate) * u64::from(self.ring_ms)).div_ceil(1000))
            .map_err(|_| AudioError::InvalidClipMetadata)
    }
}

#[cfg(test)]
#[path = "../tests/stream/buffers.rs"]
mod tests;
