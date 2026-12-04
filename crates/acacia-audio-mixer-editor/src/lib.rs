#![forbid(unsafe_code)]

#[cfg(feature = "shell")]
pub mod mixer;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {
    #[cfg(feature = "shell")]
    mixer::register(_registry);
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
