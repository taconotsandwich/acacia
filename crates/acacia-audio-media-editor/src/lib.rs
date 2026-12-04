#![forbid(unsafe_code)]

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
#[path = "tests/registry.rs"]
mod registry;
#[cfg(all(test, feature = "shell"))]
use registry::initialize_editor_registry;

#[cfg(all(test, feature = "shell"))]
#[allow(dead_code)]
#[path = "../../acacia-audio-session-editor/src/tests/editor.rs"]
mod editor;
