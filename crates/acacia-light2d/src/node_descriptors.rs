//! Node serialization descriptors for the 2D light components.
//!
//! The descriptor keys stay in the `acacia.render2d.*` namespace: they are
//! authored node-file data, so the crate boundary a component lives behind
//! never renames them. `acacia-light3d` keeps its `acacia.render3d.*` keys for
//! the same reason.
//!
//! One module per component, matching the `acacia-render2d` descriptor shape
//! these registrars grew up next to; `acacia-light3d` groups its three lights
//! into a single module because the 3D descriptors share one helper.

mod ambientlight2d;
mod directionallight2d;
mod pointlight2d;
mod serde_helpers;
mod shadowcaster2d;

pub use ambientlight2d::register_ambientlight2d_descriptor;
pub use directionallight2d::register_directionallight2d_descriptor;
pub use pointlight2d::register_pointlight2d_descriptor;
pub use shadowcaster2d::register_shadowcaster2d_descriptor;
