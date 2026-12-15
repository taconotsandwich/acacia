//! What the acacia-terrain2d package adds to the World View: its plugins,
//! the shape profiles a capture waits for, terrain picking and the 2D
//! surface terrains draw on.

mod assets;
mod geometry;
mod picking;
mod stages;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    assets::register(registry);
    picking::register(registry);
    stages::register(registry);
}
