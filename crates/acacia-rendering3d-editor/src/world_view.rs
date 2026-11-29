//! What the acacia-rendering3d package adds to the World View: the World
//! View itself, its 3D plugins and render features, the editor camera's
//! renderer state, the grid and gizmo overlays, mesh picking and hydration,
//! the runtime cameras and the 3D guides.

pub mod camera;
mod camera_effects;
mod gizmo;
pub mod grid;
mod guides;
mod picking;
mod preview_markers;
mod runtime_camera;
mod stages;
mod stats;
mod view;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    stages::register(registry);
    stats::register(registry);
    view::register(registry);
}

use acacia_core::Entity;

/// The editor overlays the 3D view draws: the gizmo's axis bars and tips
/// and the ground grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditorOverlays3D {
    pub gizmo_axes: [Entity; 3],
    pub gizmo_tips: [Entity; 3],
    pub grid: Entity,
}

impl acacia_core::Resource for EditorOverlays3D {}
