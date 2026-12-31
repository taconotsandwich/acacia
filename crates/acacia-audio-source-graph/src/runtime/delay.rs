use super::{AudioGraphSignal, Sample};
use acacia_audio_core::memory::buffer::DspBuffer;
use acacia_audio_core::{AudioError, AudioMemory};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub(super) struct RecordedHistory<M = Vec<u32>> {
    signal: u8,
    channels: usize,
    samples: M,
    cursor: usize,
}
#[derive(Debug)]
pub(super) struct History {
    signal: AudioGraphSignal,
    channels: usize,
    samples: DspBuffer<u32>,
    cursor: usize,
}

impl History {
    fn signal_tag(&self) -> u8 {
        match self.signal {
            AudioGraphSignal::Audio { .. } => 0,
            AudioGraphSignal::Float => 1,
            AudioGraphSignal::Integer => 2,
            AudioGraphSignal::Boolean => 3,
            AudioGraphSignal::Trigger => 4,
        }
    }

    pub(super) fn recorded(&self) -> RecordedHistory<&[u32]> {
        RecordedHistory {
            signal: self.signal_tag(),
            channels: self.channels,
            samples: &self.samples,
            cursor: self.cursor,
        }
    }

    pub(super) fn restore_recorded(
        &mut self,
        saved: RecordedHistory,
    ) -> Result<(), acacia_audio_effects::AudioProcessorSnapshotError> {
        if saved.signal != self.signal_tag()
            || saved.channels != self.channels
            || saved.samples.len() != self.samples.len()
            || saved.cursor >= self.samples.len()
            || !saved.cursor.is_multiple_of(self.channels)
        {
            return Err(acacia_audio_effects::AudioProcessorSnapshotError::InvalidState);
        }
        self.samples.copy_from_slice(&saved.samples);
        self.cursor = saved.cursor;
        Ok(())
    }

    pub(super) fn new(signal: AudioGraphSignal, frames: u32, memory: &AudioMemory) -> Result<Self, AudioError> {
        let channels = match signal {
            AudioGraphSignal::Audio { channels } => usize::from(channels),
            _ => 1,
        };
        let count = (frames as usize)
            .checked_mul(channels)
            .filter(|count| *count != 0 && channels <= acacia_audio_core::MAX_AUDIO_CHANNELS)
            .ok_or(AudioError::InvalidParameter {
                name: "source graph delay",
                reason: "frames and channels must form a nonempty addressable history",
            })?;
        Ok(Self {
            signal,
            channels,
            samples: DspBuffer::filled(count, 0, memory)?,
            cursor: 0,
        })
    }

    /// Writes the oldest stored value into `target`. An audio target gets the
    /// history's channels and keeps the rest of its frame.
    pub(super) fn read_into(&self, target: &mut Sample) {
        let words = &self.samples[self.cursor..self.cursor + self.channels];
        match self.signal {
            AudioGraphSignal::Audio { .. } => {
                if !matches!(target, Sample::Audio(_)) {
                    *target = Sample::Audio([0.0; acacia_audio_core::MAX_AUDIO_CHANNELS]);
                }
                if let Sample::Audio(frame) = target {
                    for (sample, word) in frame.iter_mut().zip(words) {
                        *sample = f32::from_bits(*word);
                    }
                }
            }
            AudioGraphSignal::Float => *target = Sample::Float(f32::from_bits(words[0])),
            AudioGraphSignal::Integer => *target = Sample::Integer(words[0] as i32),
            AudioGraphSignal::Boolean => *target = Sample::Boolean(words[0] != 0),
            AudioGraphSignal::Trigger => *target = Sample::Trigger(words[0] != 0),
        }
    }
    pub(super) fn push(&mut self, value: &Sample) {
        let words = &mut self.samples[self.cursor..self.cursor + self.channels];
        match value {
            Sample::Audio(frame) => {
                for (word, sample) in words.iter_mut().zip(frame) {
                    *word = sample.to_bits();
                }
            }
            Sample::Float(value) => words[0] = value.to_bits(),
            Sample::Integer(value) => words[0] = *value as u32,
            Sample::Boolean(value) | Sample::Trigger(value) => words[0] = u32::from(*value),
        }
        self.cursor = (self.cursor + self.channels) % self.samples.len();
    }
}

#[cfg(test)]
#[path = "../tests/source_graph_delay.rs"]
mod tests;
