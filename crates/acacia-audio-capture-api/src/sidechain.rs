use acacia_audio_core::AudioError;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedSidechainHistory<L = Vec<f32>> {
    pub levels: L,
    pub pcm: L,
    pub channels: usize,
    pub delay_frames: usize,
    pub range: std::ops::Range<u64>,
}

impl RecordedSidechainHistory {
    pub fn validate(&self, frames: usize, channels: usize) -> Result<(), AudioError> {
        if frames > 0
            && self.delay_frames == frames
            && channels > 0
            && channels <= acacia_audio_core::MAX_AUDIO_CHANNELS
            && self.channels == channels
            && self.pcm.len() == frames.saturating_mul(2).saturating_mul(channels)
            && self.pcm.iter().all(|sample| sample.is_finite())
            && self.levels.len() == frames.saturating_mul(2)
            && self.range.start <= self.range.end
            && self.range.end - self.range.start <= self.levels.len() as u64
            && self.levels.iter().all(|value| value.is_finite() && *value >= 0.0)
        {
            Ok(())
        } else {
            Err(AudioError::InvalidParameter {
                name: "recorded sidechain",
                reason: "invalid buffer or timeline range",
            })
        }
    }
}

#[cfg(test)]
#[path = "tests/sidechain.rs"]
mod tests;
