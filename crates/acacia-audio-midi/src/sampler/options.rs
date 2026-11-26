use crate::{MidiFileTimeline, MidiQueueOptions};
use acacia_audio_core::AudioError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MidiSamplerOptions {
    /// Preallocated sample voices, including layered regions, in 1..=256.
    pub max_voices: u16,
    /// MIDI channel bit mask; channel 10 is percussion by default.
    pub drum_channels: u16,
    /// Universal system-exclusive device ID in 0..=126; broadcast is also accepted.
    pub device_id: u8,
    pub looping: bool,
    /// Bounds scheduled live input, independently of MIDI-file events.
    pub queue: MidiQueueOptions,
    /// Preallocated system-exclusive decoder storage, in 3..=1048576 bytes.
    pub max_message_bytes: u32,
}

impl Default for MidiSamplerOptions {
    fn default() -> Self {
        Self {
            max_voices: 32,
            drum_channels: 1 << 9,
            device_id: 0,
            looping: false,
            queue: MidiQueueOptions {
                capacity: 128,
                max_bytes: 65536,
            },
            max_message_bytes: 1024,
        }
    }
}

impl MidiSamplerOptions {
    pub fn validate(self) -> Result<(), AudioError> {
        self.queue.validate()?;
        if !(1..=256).contains(&self.max_voices)
            || self.device_id > 126
            || !(3..=crate::MAX_MIDI_MESSAGE_BYTES as u32).contains(&self.max_message_bytes)
            || u64::from(self.queue.capacity) * u64::from(self.max_message_bytes) > 67_108_864
        {
            return Err(super::invalid(
                "requires 1..=256 voices, device ID 0..=126, decoder capacity 3..=1048576 bytes and at most 64 MiB of retained messages",
            ));
        }
        Ok(())
    }
}

pub trait MidiSamplerOptionsInternal: Sized {
    fn validate_timeline(
        self,
        timeline: Option<&MidiFileTimeline>,
        rate: u32,
    ) -> Result<(), AudioError>;
}

impl MidiSamplerOptionsInternal for MidiSamplerOptions {
    fn validate_timeline(
        self,
        timeline: Option<&MidiFileTimeline>,
        rate: u32,
    ) -> Result<(), AudioError> {
        self.validate()?;
        if rate == 0 || timeline.is_some_and(|value| value.sample_rate() != rate) {
            return Err(super::invalid(
                "MIDI file timeline and sampler rates must match and be positive",
            ));
        }
        if self.looping && timeline.is_none_or(|value| value.duration_frames() == 0) {
            return Err(super::invalid(
                "looping requires a MIDI file with positive duration",
            ));
        }
        Ok(())
    }
}
