use crate::memory::buffer::DspBuffer;
use crate::{AudioError, AudioMemory};

#[derive(Debug, Default)]
pub(crate) struct SidechainHistory {
    levels: DspBuffer<f32>,
    delay_frames: usize,
    range: std::ops::Range<u64>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RecordedSidechainHistory<L = Vec<f32>> {
    pub levels: L,
    pub delay_frames: usize,
    pub range: std::ops::Range<u64>,
}

impl RecordedSidechainHistory {
    pub(crate) fn validate(&self, frames: usize) -> Result<(), crate::AudioError> {
        if self.delay_frames == frames
            && self.levels.len() == frames.saturating_mul(2)
            && self.range.start <= self.range.end
            && self.range.end - self.range.start <= self.levels.len() as u64
            && self
                .levels
                .iter()
                .all(|value| value.is_finite() && *value >= 0.0)
        {
            Ok(())
        } else {
            Err(crate::AudioError::InvalidParameter {
                name: "recorded sidechain",
                reason: "invalid buffer or timeline range",
            })
        }
    }

    pub(crate) fn prepare(self, memory: &AudioMemory) -> Result<SidechainHistory, AudioError> {
        Ok(SidechainHistory {
            levels: DspBuffer::copy_from(&self.levels, memory)?,
            delay_frames: self.delay_frames,
            range: self.range,
        })
    }
}

impl SidechainHistory {
    pub(crate) fn snapshot(&self) -> RecordedSidechainHistory<&[f32]> {
        RecordedSidechainHistory {
            levels: &self.levels,
            delay_frames: self.delay_frames,
            range: self.range.clone(),
        }
    }

    pub(crate) fn prepare(
        &mut self,
        frames: usize,
        memory: &AudioMemory,
    ) -> Result<(), AudioError> {
        if self.delay_frames != frames {
            // Keep the delayed block while an upstream key records this block.
            let count = frames.checked_mul(2).ok_or(AudioError::InvalidParameter {
                name: "sidechain history",
                reason: "capacity exceeds the addressable range",
            })?;
            let levels = DspBuffer::filled(count, 0.0, memory)?;
            self.levels = levels;
            self.delay_frames = frames;
            self.reset();
        }
        Ok(())
    }

    pub(crate) fn reset(&mut self) {
        self.range = 0..0;
    }

    pub(crate) fn record(&mut self, samples: &[f32], channels: usize, start: u64) {
        if self.levels.is_empty() || channels == 0 {
            return;
        }
        if start != self.range.end {
            self.range = start..start;
        }
        for (index, frame) in samples.chunks_exact(channels).enumerate() {
            let sample = start.saturating_add(index as u64);
            let slot = (sample % self.levels.len() as u64) as usize;
            self.levels[slot] = super::ducking::frame_rms(frame);
            self.range.end = sample.saturating_add(1);
        }
        self.range.start = self
            .range
            .start
            .max(self.range.end.saturating_sub(self.levels.len() as u64));
    }

    /// One fixed render-block delay allows keys from downstream buses and
    /// feedback routes without depending on the current callback's length.
    pub(crate) fn delayed(&self, sample: u64) -> f32 {
        let Some(sample) = sample
            .checked_sub(self.delay_frames as u64)
            .filter(|sample| self.range.contains(sample))
        else {
            return 0.0;
        };
        self.levels[(sample % self.levels.len() as u64) as usize]
    }
}
