use super::unsupported;
use crate::AudioError;

pub(crate) fn diffraction() -> Result<(), AudioError> {
    Err(unsupported("audio diffraction"))
}

pub(crate) fn surface_materials() -> Result<(), AudioError> {
    Err(unsupported("audio surface material"))
}
