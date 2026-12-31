//! What the acacia-rendering3d package adds to the World View: its 3D
//! plugins and render features, the editor camera's renderer state, the
//! grid overlay, mesh picking and hydration, the runtime cameras and the
//! 3D guides.

pub mod camera;
mod camera_effects;
pub mod grid;
mod guides;
mod history;
mod picking;
mod preview_markers;
mod runtime_camera;
mod stages;
mod stats;
mod view;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    history::register(registry);
    stages::register(registry);
    stats::register(registry);
    view::register(registry);
}

use acacia_core::Entity;

/// The editor overlay entity the 3D view draws: the ground grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditorOverlays3D {
    pub grid: Entity,
}

impl acacia_core::Resource for EditorOverlays3D {}
