//! Data the schema accepts before a runtime plays it. `validate` lets editors
//! save and reimport every document, and `AudioEvents::create` refuses here.
//! Each runtime lane empties its own file, and the module goes with the last.

use super::AudioEventDefinition;
use crate::AudioError;

pub(super) mod container;
pub(crate) mod delivery;
pub(crate) mod mix;
pub(super) mod music;
pub(crate) mod output;
pub(crate) mod reflect;
pub(crate) mod spatial;
pub(crate) mod sync;

pub(super) fn check(definition: &AudioEventDefinition) -> Result<(), AudioError> {
    sync::check(definition)?;
    container::check(definition)?;
    mix::check(definition)?;
    music::check(definition)?;
    delivery::check(definition)
}

fn unsupported(feature: &str) -> AudioError {
    AudioError::InvalidEvent(format!("{feature} is not supported by this runtime yet"))
}
