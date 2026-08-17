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
//! for the one-key field group that preserves its array-of-points shape.

pub mod lights;
pub(crate) mod shadowcaster2d;

pub use lights::{
    register_ambient_light2d_descriptor, register_directional_light2d_descriptor,
    register_point_light2d_descriptor,
};
pub use shadowcaster2d::register_shadow_caster2d_descriptor;
