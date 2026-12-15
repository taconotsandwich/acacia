//! The acacia-lighting2d package's editor. It adds 2D lights to the World
//! View, registering with the editor's host rather than the host knowing
//! 2D lights: the light components the view loads, their icons, and the
//! guides of their ranges.

#![forbid(unsafe_code)]

mod world_view;

pub fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    world_view::register(registry);
}

#[cfg(test)]
fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|registry| {
        acacia_rendering_editor::register(registry);
        register(registry);
    });
}
