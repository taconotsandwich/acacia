#![forbid(unsafe_code)]

#[cfg(feature = "graph")]
mod graph;
#[cfg(feature = "timeline")]
mod timeline;
#[cfg(feature = "world-view")]
mod world_view;

#[cfg(feature = "graph")]
pub use graph::AnimationGraph2D;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {
    #![forbid(unsafe_code)]

    #[cfg(feature = "world-view")]
    world_view::register(_registry);
}
