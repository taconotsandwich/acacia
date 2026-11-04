use super::unsupported;
use crate::AudioError;
use crate::event::AudioEventDefinition;

pub(in crate::event) fn check(definition: &AudioEventDefinition) -> Result<(), AudioError> {
    // An entry plays once, and its length places the next one.
    if definition.instrument.is_continuous_sequence() && definition.timeline.loop_region.is_some() {
        return Err(unsupported("loop region on a continuous sequence"));
    }
    Ok(())
}
