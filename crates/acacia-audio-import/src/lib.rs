#![forbid(unsafe_code)]

//! The audio importers: audio files as clips, and the audio document types of
//! `.acaciadata`: events, snapshots, state groups, surface materials,
//! conversion profiles, language variants, MIDI samplers, and the project's
//! reflection settings.

mod audio_importer;
mod document;

use acacia_import_core::ImporterRegistry;

pub fn register(registry: &mut impl ImporterRegistry) {
    registry.register_builtin(audio_importer::AudioImporter);
    for importer in document::importers() {
        registry.register_typed_data(importer);
    }
}

#[cfg(test)]
#[path = "tests/test_support.rs"]
mod test_support;
