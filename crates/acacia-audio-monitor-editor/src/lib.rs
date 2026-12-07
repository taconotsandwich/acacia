#![forbid(unsafe_code)]

#[cfg(feature = "shell")]
pub mod live;
#[cfg(feature = "shell")]
pub mod remote;

#[cfg(all(feature = "shell", any(test, feature = "benchmarks")))]
#[doc(hidden)]
pub mod workloads;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {}

#[cfg(all(test, feature = "shell"))]
fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(register);
}

#[cfg(all(test, feature = "shell"))]
#[allow(dead_code)]
#[path = "../../acacia-audio-session-editor/src/tests/editor.rs"]
mod editor;
