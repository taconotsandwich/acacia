//! The acacia-rendering2d package's editor. It composes the world transform
//! of a 2D node with the runtime's transform math, and describes the 2D
//! cameras a Play session draws with, registering with the editor and its
//! runtime rather than either knowing 2D rendering.

#![forbid(unsafe_code)]

#[cfg(feature = "runtime")]
mod camera_status;
#[cfg(feature = "tweening")]
mod tween_preview;
#[cfg(feature = "host")]
mod world_transform;
#[cfg(feature = "world-view")]
mod world_view;

#[cfg(all(test, feature = "host"))]
#[path = "tests/inspector.rs"]
mod tests;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {
    #[cfg(feature = "runtime")]
    camera_status::register(_registry);
    #[cfg(feature = "tweening")]
    tween_preview::register(_registry);
    #[cfg(feature = "host")]
    world_transform::register(_registry);
    #[cfg(feature = "world-view")]
    world_view::register(_registry);
}

#[cfg(all(test, feature = "host"))]
fn initialize_editor_registry() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}
