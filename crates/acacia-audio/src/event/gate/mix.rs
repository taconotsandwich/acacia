use crate::AudioError;
use crate::event::AudioEventDefinition;

pub(in crate::event) fn check(_definition: &AudioEventDefinition) -> Result<(), AudioError> {
    Ok(())
}

pub(crate) fn hdr() -> Result<(), AudioError> {
    Ok(())
}
