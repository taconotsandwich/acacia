use super::unsupported;
use crate::AudioError;

pub(crate) fn surface_materials() -> Result<(), AudioError> {
    Err(unsupported("audio surface material"))
}
