use super::Instrument;
use super::parameter_value::invalid;
use crate::{TimeStretchOptions, TimeStretchQuality};
use acacia_audio_core::AudioError;

pub fn validate(instrument: &Instrument, options: TimeStretchOptions) -> Result<(), AudioError> {
    options.validate()?;
    match instrument {
        Instrument::Nested { .. }
        | Instrument::Switch(_)
        | Instrument::Playlist(_)
        | Instrument::MusicSwitch(_)
        | Instrument::Dialogue(_)
            if options.quality != TimeStretchQuality::Balanced =>
        {
            Err(invalid(
                "nested event processing quality belongs to its leaf events",
            ))
        }
        Instrument::Snapshot { .. } | Instrument::Command { .. }
            if options != TimeStretchOptions::default() =>
        {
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
