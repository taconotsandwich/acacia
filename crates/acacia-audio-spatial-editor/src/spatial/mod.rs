//! Spatial audio. The Inspector shows the spatial components' fields from
//! their descriptors. [`tool`] is the scene view's half: it draws the
//! components of the selected node and writes a drag through the same route
//! the Inspector's rows use, so both give one value and one undo step. With
//! `world-view`, [`world_view`] draws the selected sources' ranges in the
//! World View whatever tool is active.

pub mod diagnostics;
mod emitter;
mod fields;
mod geometry;
mod gizmo;
mod handle;
mod material;
mod paths;
mod reflect;
mod room;
mod scene;
mod source;
mod tool;
mod window;
#[cfg(feature = "world-view")]
mod world_view;

pub use diagnostics::{
    SpatialDiagnostic, SpatialDiagnosticKind, SpatialDiagnosticSeverity, SpatialDiagnosticsError, SpatialRoomDimension,
    diagnose_open_world,
};
pub use window::SpatialWindow;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    material::register_audio_panel(registry);
    reflect::register_audio_panel(registry);
    reflect::register_document_check(registry);
    source::register_icons(registry);
    #[cfg(feature = "world-view")]
    world_view::register(registry);
}

#[cfg(test)]
#[path = "../tests/spatial.rs"]
mod tests;
