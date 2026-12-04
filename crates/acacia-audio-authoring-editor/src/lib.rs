#![forbid(unsafe_code)]

#[cfg(feature = "shell")]
mod curve;
#[cfg(feature = "shell")]
pub mod delivery;
#[cfg(feature = "shell")]
pub mod event;
#[cfg(feature = "shell")]
pub mod music;
#[cfg(feature = "shell")]
pub mod sync;

#[cfg(all(test, feature = "shell"))]
#[path = "tests/document_templates.rs"]
mod document_template_tests;
#[cfg(all(test, feature = "shell"))]
#[allow(dead_code)]
#[path = "../../acacia-audio-session-editor/src/tests/editor.rs"]
mod editor;
#[cfg(all(test, feature = "shell"))]
#[path = "tests/panels.rs"]
mod panel_tests;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {
    #[cfg(feature = "shell")]
    delivery::register(_registry);
    #[cfg(feature = "shell")]
    event::register(_registry);
    #[cfg(feature = "shell")]
    music::register(_registry);
    #[cfg(feature = "shell")]
    sync::register(_registry);
}

#[cfg(all(test, feature = "shell"))]
fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|registry| {
        acacia_audio_session_editor::register(registry);
        register(registry);
    });
}
