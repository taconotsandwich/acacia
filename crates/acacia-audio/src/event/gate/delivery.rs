use super::unsupported;
use crate::AudioError;
use crate::event::{AudioEventDefinition, Instrument};

pub(in crate::event) fn check(definition: &AudioEventDefinition) -> Result<(), AudioError> {
    match &definition.instrument {
        Instrument::Dialogue(_) => Err(dialogue()),
        Instrument::Command { .. }
        | Instrument::Snapshot { .. }
        | Instrument::Nested { .. }
        | Instrument::Layered { .. }
        | Instrument::Single { .. }
        | Instrument::Multi { .. }
        | Instrument::Scatterer { .. }
        | Instrument::Switch(_)
        | Instrument::Playlist(_)
        | Instrument::MusicSwitch(_)
        | Instrument::Programmer { .. } => Ok(()),
    }
}

pub(in crate::event) fn dialogue() -> AudioError {
    unsupported("dynamic dialogue")
}

pub(crate) fn conversion_profiles() -> Result<(), AudioError> {
    Err(unsupported("audio conversion profile"))
}

pub(crate) fn language_variants() -> Result<(), AudioError> {
    Err(unsupported("audio language variants"))
}
