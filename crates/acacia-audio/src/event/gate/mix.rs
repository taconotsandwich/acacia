use super::unsupported;
use crate::AudioError;
use crate::event::AudioEventDefinition;

pub(in crate::event) fn check(definition: &AudioEventDefinition) -> Result<(), AudioError> {
    if !definition.timeline.virtualization.is_default() {
        return Err(unsupported("virtual behavior"));
    }
    Ok(())
}

pub(crate) fn hdr() -> Result<(), AudioError> {
    Err(unsupported("HDR bus"))
}
