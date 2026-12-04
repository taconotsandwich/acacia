//! The audio workspace hub and composition checks for the package's editors.

#![forbid(unsafe_code)]

#[cfg(all(test, feature = "shell"))]
#[path = "tests/document.rs"]
mod document_tests;
#[cfg(feature = "shell")]
mod window;

#[cfg(all(test, feature = "shell"))]
#[path = "tests/document/check.rs"]
mod document_check_tests;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {}

#[cfg(all(test, feature = "shell"))]
fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|registry| {
        acacia_audio_authoring_editor::register(registry);
        acacia_audio_media_editor::register(registry);
        acacia_audio_mixer_editor::register(registry);
        acacia_audio_session_editor::register(registry);
        acacia_audio_spatial_editor::register(registry);
    });
}
