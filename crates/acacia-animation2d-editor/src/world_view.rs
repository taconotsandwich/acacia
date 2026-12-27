//! What the `acacia-animation2d` package adds to the World View: its plugins,
//! sprite and skeletal asset preloading, deformed-triangle 2D picking,
//! bone/mesh/constraint/weight guides, and stroke-coalesced authoring gestures.

mod assets;
pub mod picking;
mod stages;

pub use picking::SkeletonPicking2D;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    assets::register(registry);
    picking::register(registry);
    stages::register(registry);
}
