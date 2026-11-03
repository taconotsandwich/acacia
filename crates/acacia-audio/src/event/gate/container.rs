use super::unsupported;
use crate::AudioError;
use crate::event::{AudioEventDefinition, AutomationTarget, Instrument};

pub(in crate::event) fn check(definition: &AudioEventDefinition) -> Result<(), AudioError> {
    match &definition.instrument {
        Instrument::Switch(_) => return Err(switch()),
        Instrument::Multi { events, .. } if !events.is_empty() => {
            return Err(unsupported("multi entry naming an event"));
        }
        Instrument::Multi {
            sequence: Some(_), ..
        } => return Err(unsupported("sequence settings")),
        Instrument::Layered { layers } => {
            if layers.iter().any(|layer| layer.event.is_some()) {
                return Err(unsupported("layer naming an event"));
            }
            if layers.iter().any(|layer| layer.crossfade.is_some()) {
                return Err(unsupported("layer crossfade"));
            }
        }
        Instrument::Command { .. }
        | Instrument::Snapshot { .. }
        | Instrument::Nested { .. }
        | Instrument::Single { .. }
        | Instrument::Multi { .. }
        | Instrument::Scatterer { .. }
        | Instrument::Playlist(_)
        | Instrument::MusicSwitch(_)
        | Instrument::Dialogue(_)
        | Instrument::Programmer { .. } => {}
    }
    if definition.automation.iter().any(|automation| {
        matches!(
            automation.target,
            AutomationTarget::LayerVolume { .. } | AutomationTarget::LayerPlaybackRate { .. }
        )
    }) {
        return Err(unsupported("layer automation target"));
    }
    Ok(())
}

pub(in crate::event) fn switch() -> AudioError {
    unsupported("switch container")
}
