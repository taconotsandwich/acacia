#![forbid(unsafe_code)]

#[cfg(feature = "shell")]
pub mod spatial;
#[cfg(feature = "shell")]
pub use spatial::{
    SpatialDiagnostic, SpatialDiagnosticKind, SpatialDiagnosticSeverity, SpatialDiagnosticsError, SpatialRoomDimension,
    SpatialWindow, diagnose_open_world,
};

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {
    #[cfg(feature = "shell")]
    spatial::register(_registry);
}

#[cfg(all(test, feature = "shell"))]
fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(register);
}

#[cfg(all(test, feature = "shell"))]
#[allow(dead_code)]
#[path = "../../acacia-audio-session-editor/src/tests/editor.rs"]
mod editor;
