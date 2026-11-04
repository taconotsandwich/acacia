use super::unsupported;
use crate::AudioError;
use crate::event::{AudioEventDefinition, Instrument};

pub(in crate::event) fn check(definition: &AudioEventDefinition) -> Result<(), AudioError> {
    // An entry plays once, and its length places the next one.
    if definition.instrument.is_continuous_sequence() && definition.timeline.loop_region.is_some() {
        return Err(unsupported("loop region on a continuous sequence"));
    }
    if let Instrument::Layered { layers } = &definition.instrument {
        let mut crossfades = layers.iter().filter_map(|layer| layer.crossfade.as_ref());
        if crossfades.any(|crossfade| !crossfade.shape.is_linear()) {
            return Err(unsupported("layer crossfade shape"));
        }
    }
    Ok(())
}
