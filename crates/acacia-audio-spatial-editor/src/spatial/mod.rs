//! Spatial audio. The Inspector shows the spatial components' fields from
//! their descriptors. [`tool`] is the scene view's half: it draws the
//! components of the selected node and writes a drag through the same route
//! the Inspector's rows use, so both give one value and one undo step.

mod emitter;
mod fields;
mod geometry;
mod gizmo;
mod handle;
mod material;
mod paths;
mod reflect;
mod room;
mod scene;
mod source;
mod tool;
mod window;

pub use window::SpatialWindow;

#[cfg(test)]
#[path = "../tests/spatial.rs"]
mod tests;
