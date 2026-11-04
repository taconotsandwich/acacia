use super::unsupported;
use crate::AudioError;
use crate::event::{AudioEventDefinition, AutomationTarget, Instrument};

pub(in crate::event) fn check(definition: &AudioEventDefinition) -> Result<(), AudioError> {
    // An entry plays once, and its length places the next one.
    if definition.instrument.is_continuous_sequence() && definition.timeline.loop_region.is_some() {
        return Err(unsupported("loop region on a continuous sequence"));
    }
    match &definition.instrument {
        Instrument::Layered { layers } => {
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
        | Instrument::Switch(_)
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
