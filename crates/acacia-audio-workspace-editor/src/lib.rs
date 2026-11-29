//! The audio workspace hub and composition checks for the package's editors.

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
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        acacia_audio_authoring_editor::register(&mut registry);
        acacia_audio_media_editor::register(&mut registry);
        acacia_audio_mixer_editor::register(&mut registry);
        acacia_audio_session_editor::register(&mut registry);
        acacia_audio_spatial_editor::register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}
