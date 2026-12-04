#[cfg(feature = "graph")]
pub mod graph;
#[cfg(feature = "shell")]
pub mod media;
#[cfg(feature = "shell")]
pub mod preview;
#[cfg(feature = "timeline")]
pub mod timeline;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {
    #[cfg(feature = "shell")]
    media::register(_registry);
}

#[cfg(all(test, feature = "shell"))]
fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|registry| {
        acacia_audio_session_editor::register(registry);
        register(registry);
    });
}

#[cfg(all(test, feature = "shell"))]
#[allow(dead_code)]
#[path = "../../acacia-audio-session-editor/src/tests/editor.rs"]
mod editor;
