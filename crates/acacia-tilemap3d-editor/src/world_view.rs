//! What the acacia-tilemap3d package adds to the World View: its plugins,
//! the tilesets and cell data a capture waits for, and tilemap picking.

mod assets;
mod picking;
mod stages;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    assets::register(registry);
    picking::register(registry);
    stages::register(registry);
}
