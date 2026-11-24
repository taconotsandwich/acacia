//! The audio document types of `.acaciadata`: events, snapshots, state groups,
//! surface materials, conversion profiles, language variants, MIDI samplers,
//! and the project's reflection settings.

#[cfg(feature = "acacia-audio")]
use std::sync::Arc;

#[cfg(feature = "acacia-audio")]
use acacia_import_core::typed_data::TypedDataImporter;

#[cfg(feature = "acacia-audio")]
mod document;

#[cfg(feature = "acacia-audio")]
pub(super) fn importers() -> Vec<Arc<dyn TypedDataImporter>> {
    document::importers()
}
