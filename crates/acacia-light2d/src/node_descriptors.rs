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
pub(crate) mod shadow_caster;

pub use lights::{
    register_ambient_light_descriptor, register_directional_light_2d_descriptor, register_point_light_2d_descriptor,
    register_spot_light_2d_descriptor,
};
pub use shadow_caster::register_shadow_caster_descriptor;
