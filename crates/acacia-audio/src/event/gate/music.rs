use super::unsupported;
use crate::AudioError;
use crate::event::{AudioEventDefinition, Instrument, TransitionDestination};

pub(in crate::event) fn check(definition: &AudioEventDefinition) -> Result<(), AudioError> {
    match &definition.instrument {
        Instrument::Playlist(playlist) if !playlist.stingers.is_empty() => {
            return Err(unsupported("stinger table"));
        }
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
    let timeline = &definition.timeline;
    if !timeline.stingers.is_empty() {
        return Err(unsupported("stinger table"));
    }
    for transition in &timeline.transitions {
        if matches!(transition.destination, TransitionDestination::Event { .. }) {
            if transition.bridge_seconds.is_some() {
                return Err(unsupported("event transition bridge"));
            }
            if transition.instrument.is_some() {
                return Err(unsupported("event transition instrument"));
            }
        }
    }
    Ok(())
}

pub(in crate::event) fn music_switch() -> AudioError {
    unsupported("music switch container")
}
