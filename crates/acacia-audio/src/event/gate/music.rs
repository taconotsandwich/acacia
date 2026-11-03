use super::unsupported;
use crate::AudioError;
use crate::event::{AudioEventDefinition, Instrument, TransitionDestination};

pub(in crate::event) fn check(definition: &AudioEventDefinition) -> Result<(), AudioError> {
    match &definition.instrument {
        Instrument::Playlist(_) => return Err(playlist()),
        Instrument::MusicSwitch(_) => return Err(music_switch()),
        Instrument::Command { .. }
        | Instrument::Snapshot { .. }
        | Instrument::Nested { .. }
        | Instrument::Layered { .. }
        | Instrument::Single { .. }
        | Instrument::Multi { .. }
        | Instrument::Scatterer { .. }
        | Instrument::Switch(_)
        | Instrument::Dialogue(_)
        | Instrument::Programmer { .. } => {}
    }
    let timeline = &definition.timeline;
    if timeline.tempo.is_some() {
        return Err(unsupported("timeline tempo"));
    }
    if timeline.cues.is_some() {
        return Err(unsupported("segment cues"));
    }
    if !timeline.stingers.is_empty() {
        return Err(unsupported("stinger table"));
    }
    if timeline
        .transitions
        .iter()
        .any(|transition| matches!(transition.destination, TransitionDestination::Event { .. }))
    {
        return Err(unsupported("event transition destination"));
    }
    Ok(())
}

pub(in crate::event) fn playlist() -> AudioError {
    unsupported("music playlist")
}

pub(in crate::event) fn music_switch() -> AudioError {
    unsupported("music switch container")
}
