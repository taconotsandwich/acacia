//! The acacia-environment3d package's editor. The World View draws the
//! atmosphere, sky, fog and clouds a scene authors through the package's
//! plugin, which this crate adds to the view's app rather than the editor
//! knowing the environment.

#![forbid(unsafe_code)]

mod world_view;

pub fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    world_view::register(registry);
}

#[cfg(test)]
fn initialize_editor_registry() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        acacia_rendering_editor::register(&mut registry);
        acacia_rendering3d_editor::register(&mut registry);
        register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}
