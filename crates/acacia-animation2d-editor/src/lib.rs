#![forbid(unsafe_code)]

#[cfg(feature = "host")]
pub mod authoring;
#[cfg(feature = "shell")]
pub mod curve_domain;
#[cfg(feature = "graph")]
mod graph;
#[cfg(feature = "host")]
mod host;
#[cfg(any(feature = "host", feature = "world-view"))]
pub mod overlay_state;
#[cfg(feature = "routes")]
pub mod routes;
#[cfg(feature = "timeline")]
mod timeline;
#[cfg(feature = "shell")]
pub mod window;
#[cfg(feature = "world-view")]
pub mod world_view;

#[cfg(feature = "graph")]
pub use graph::AnimationGraph2D;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {
    #![forbid(unsafe_code)]

    #[cfg(feature = "routes")]
    routes::register(_registry);
    #[cfg(feature = "host")]
    {
        host::register(_registry);
        authoring::gestures::register(_registry);
    }
    #[cfg(feature = "world-view")]
    world_view::register(_registry);
}

#[cfg(all(test, feature = "host"))]
pub(crate) fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(register);
}
