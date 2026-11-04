use super::unsupported;
use crate::AudioError;
use crate::event::{AudioEventDefinition, Instrument};

pub(in crate::event) fn check(definition: &AudioEventDefinition) -> Result<(), AudioError> {
    match &definition.instrument {
        Instrument::MusicSwitch(_) => return Err(music_switch()),
        Instrument::Command { .. }
        | Instrument::Snapshot { .. }
        | Instrument::Nested { .. }
        | Instrument::Layered { .. }
        | Instrument::Single { .. }
        | Instrument::Multi { .. }
        | Instrument::Scatterer { .. }
        | Instrument::Switch(_)
        | Instrument::Playlist(_)
        | Instrument::Dialogue(_)
        | Instrument::Programmer { .. } => {}
    }
    Ok(())
}

pub(in crate::event) fn music_switch() -> AudioError {
    unsupported("music switch container")
}
