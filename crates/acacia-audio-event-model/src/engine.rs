//! What the other audio crates need of the opaque event assets. Games cannot
//! name this module.

use std::sync::Arc;

use acacia_loader::Handle;

use crate::schema::{AudioLanguageVariants, AudioLanguageVariantsDefinition};
use crate::{AudioEvent, AudioEventDefinition};

/// What the event authors. Two assets that share it are one loaded version.
pub fn event_definition(event: &AudioEvent) -> &Arc<AudioEventDefinition> {
    &event.definition
}

/// What the handle's event authors, once it is loaded.
pub fn loaded_event(handle: &Handle<AudioEvent>) -> Option<Arc<AudioEventDefinition>> {
    handle.get().map(|event| Arc::clone(&event.definition))
}

pub fn language_variants_definition(variants: &AudioLanguageVariants) -> &AudioLanguageVariantsDefinition {
    &variants.definition
}
