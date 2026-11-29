//! What the acacia-animation3d package adds to the World View: its plugin,
//! and the imported clips, skeletons, skins and morph targets it hydrates and
//! refreshes.

mod hydration;
mod stages;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    hydration::register(registry);
    stages::register(registry);
}
