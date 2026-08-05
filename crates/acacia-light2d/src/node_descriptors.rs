//! Node serialization descriptors for the 2D light components.
//!
//! The descriptor keys stay in the `acacia.render2d.*` namespace: they are
//! authored node-file data, so the crate boundary a component lives behind
//! never renames them. `acacia-light3d` keeps its `acacia.render3d.*` keys for
//! the same reason.
//!
//! The three lights share one module, as `acacia-light3d` groups its own three
//! for the same reason: they are described by one field-group pair rather than
//! by three hand-written registrations. The shadow caster keeps its own module
//! and its own codec, because its shape is an array of points.

pub mod lights;
mod serde_helpers;
mod shadowcaster2d;

pub use lights::{
    register_ambientlight2d_descriptor, register_directionallight2d_descriptor,
    register_pointlight2d_descriptor,
};
pub use shadowcaster2d::register_shadowcaster2d_descriptor;
