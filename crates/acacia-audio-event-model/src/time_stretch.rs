use super::Instrument;
use super::parameter_value::invalid;
use acacia_audio_core::AudioError;
use acacia_audio_core::engine::Validate;
use acacia_audio_voice::{voice::time_stretch::AudioTimeStretchOptions, voice::time_stretch::AudioTimeStretchQuality};

pub fn validate(instrument: &Instrument, options: AudioTimeStretchOptions) -> Result<(), AudioError> {
    options.validate()?;
    match instrument {
        Instrument::Nested { .. }
        | Instrument::Switch(_)
        | Instrument::Playlist(_)
        | Instrument::MusicSwitch(_)
        | Instrument::Dialogue(_)
            if options.quality != AudioTimeStretchQuality::Balanced =>
        {
            Err(invalid("nested event processing quality belongs to its leaf events"))
        }
        Instrument::Snapshot { .. } | Instrument::Command { .. } if options != AudioTimeStretchOptions::default() => {
            Err(invalid("this instrument has no audio to time stretch"))
        }
        Instrument::Command { .. }
        | Instrument::Snapshot { .. }
        | Instrument::Nested { .. }
        | Instrument::Layered { .. }
        | Instrument::Single { .. }
        | Instrument::Multi { .. }
        | Instrument::Scatterer { .. }
        | Instrument::Programmer { .. }
        | Instrument::Switch(_)
        | Instrument::Playlist(_)
        | Instrument::MusicSwitch(_)
        | Instrument::Dialogue(_) => Ok(()),
    }
}

#[cfg(test)]
#[path = "tests/time_stretch.rs"]
pub(crate) mod tests;
