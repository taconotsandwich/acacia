use acacia_audio_core::memory::buffer::DspBuffer;
use acacia_audio_core::{AudioError, AudioMemory};
use acacia_audio_effects::DspSidechainInternal;
test_access! {

#[derive(Debug, Default)]
pub(crate) struct SidechainHistory {
    levels: DspBuffer<f32>,
    pcm: DspBuffer<f32>,
    channels: usize,
    delay_frames: usize,
    range: std::ops::Range<u64>,
}
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RecordedSidechainHistory<L = Vec<f32>> {
    pub levels: L,
    pub pcm: L,
    pub channels: usize,
    pub delay_frames: usize,
    pub range: std::ops::Range<u64>,
}

impl RecordedSidechainHistory {
    test_access! {
        pub(crate) fn validate(
            &self,
            frames: usize,
            channels: usize,
        ) -> Result<(), acacia_audio_core::AudioError> {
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
                && self
                    .levels
                    .iter()
                    .all(|value| value.is_finite() && *value >= 0.0)
            {
                Ok(())
            } else {
                Err(acacia_audio_core::AudioError::InvalidParameter {
                    name: "recorded sidechain",
                    reason: "invalid buffer or timeline range",
                })
            }
        }
    }

    test_access! {

        pub(crate) fn prepare(self, memory: &AudioMemory) -> Result<SidechainHistory, AudioError> {
            Ok(SidechainHistory {
                levels: DspBuffer::copy_from(&self.levels, memory)?,
                pcm: DspBuffer::copy_from(&self.pcm, memory)?,
                channels: self.channels,
                delay_frames: self.delay_frames,
                range: self.range,
            })
        }
    }
}

impl SidechainHistory {
    test_access! {
        pub(crate) fn snapshot(&self) -> RecordedSidechainHistory<&[f32]> {
            RecordedSidechainHistory {
                levels: &self.levels,
                pcm: &self.pcm,
                channels: self.channels,
                delay_frames: self.delay_frames,
                range: self.range.clone(),
            }
        }
    }
    test_access! {


        pub(crate) fn prepare(
            &mut self,
            frames: usize,
            channels: usize,
            memory: &AudioMemory,
        ) -> Result<(), AudioError> {
            if frames == 0 || channels == 0 || channels > acacia_audio_core::MAX_AUDIO_CHANNELS {
                return Err(AudioError::InvalidParameter {
                    name: "sidechain history",
                    reason: "requires a nonempty block and a supported channel count",
                });
            }
            if self.delay_frames != frames || self.channels != channels {
                // Keep the delayed block while an upstream key records this block.
                let count = frames.checked_mul(2).ok_or(AudioError::InvalidParameter {
                    name: "sidechain history",
                    reason: "capacity exceeds the addressable range",
                })?;
                let levels = DspBuffer::filled(count, 0.0, memory)?;
                let samples = count
                    .checked_mul(channels)
                    .ok_or(AudioError::InvalidParameter {
                        name: "sidechain history",
                        reason: "PCM capacity exceeds the addressable range",
                    })?;
                let pcm = DspBuffer::filled(samples, 0.0, memory)?;
                self.levels = levels;
                self.pcm = pcm;
                self.channels = channels;
                self.delay_frames = frames;
                self.reset();
            }
            Ok(())
        }
    }

    test_access! {

        pub(crate) fn reset(&mut self) {
            self.range = 0..0;
        }
    }

    test_access! {

        pub(crate) fn record(&mut self, samples: &[f32], channels: usize, start: u64) {
            if self.levels.is_empty() || channels == 0 || channels != self.channels {
                self.reset();
                return;
            }
            if start != self.range.end {
                self.range = start..start;
            }
            for (index, frame) in samples.chunks_exact(channels).enumerate() {
                let sample = start.saturating_add(index as u64);
                let slot = (sample % self.levels.len() as u64) as usize;
                self.levels[slot] = super::ducking::frame_rms(frame);
                self.pcm[slot * channels..(slot + 1) * channels].copy_from_slice(frame);
                self.range.end = sample.saturating_add(1);
            }
            self.range.start = self
                .range
                .start
                .max(self.range.end.saturating_sub(self.levels.len() as u64));
        }
    }

    pub(crate) fn input(&self, start: u64) -> acacia_audio_effects::dsp::DspSidechain<'_> {
        acacia_audio_effects::dsp::DspSidechain::history(
            &self.pcm,
            self.channels,
            self.range.clone(),
            start,
            self.delay_frames,
        )
    }
    test_access! {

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
}

#[cfg(test)]
#[path = "../tests/mixer/sidechain_history.rs"]
mod tests;
