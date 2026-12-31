//! World View integration for 3D terrain: runtime plugins, editor camera
//! streaming source, targeted tile refresh, and 3D picking.

mod assets;
mod picking;
mod stages;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    stages::register(registry);
    assets::register(registry);
    picking::register(registry);
}
