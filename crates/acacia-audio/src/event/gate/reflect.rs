use super::unsupported;
use crate::AudioError;

pub(crate) fn multi_position() -> Result<(), AudioError> {
    Err(unsupported("multi-position emitter"))
}
