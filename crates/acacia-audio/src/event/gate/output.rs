use super::unsupported;
use crate::AudioError;

pub(crate) fn secondary_outputs() -> Result<(), AudioError> {
    Err(unsupported("secondary output"))
}

pub(crate) fn ambisonic_orders() -> Result<(), AudioError> {
    Err(unsupported("higher-order ambisonics"))
}

pub(crate) fn audio_objects() -> Result<(), AudioError> {
    Err(unsupported("audio objects"))
}
