//! The audio document types of `.acaciadata`: events, snapshots, state groups,
//! surface materials, conversion profiles, language variants, MIDI samplers,
//! and the project's reflection settings.

use std::sync::Arc;

use acacia_import_core::typed_data::{TypedDataImporter, UnavailableTypedData};

#[cfg(feature = "acacia-audio")]
mod document;

const AUDIO_DOCUMENT_TYPE_NAMES: [&str; 8] = [
    "acacia.audio.audioevent",
    "acacia.audio.audiosnapshot",
    "acacia.audio.audiostategroup",
    "acacia.audio.audiosurfacematerial",
    "acacia.audio.audioconversionprofile",
    "acacia.audio.audiolanguagevariants",
    "acacia.audio.audioreflectsettings",
    "acacia.audio.midisampler",
];

/// One importer per audio document type: the real ones when the project
/// enables the audio package, otherwise ones that fail rather than bake a
/// document no runtime can read.
pub(super) fn importers(enabled: bool) -> Vec<Arc<dyn TypedDataImporter>> {
    #[cfg(feature = "acacia-audio")]
    if enabled {
        return document::importers();
    }
    #[cfg(not(feature = "acacia-audio"))]
    let _ = enabled;
    AUDIO_DOCUMENT_TYPE_NAMES
        .into_iter()
        .map(|type_name| {
            Arc::new(UnavailableTypedData {
                type_name,
                package: "acacia-audio",
            }) as Arc<dyn TypedDataImporter>
        })
        .collect()
}
