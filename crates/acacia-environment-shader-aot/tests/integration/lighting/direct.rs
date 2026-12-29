//! Direct light on PBR surfaces, checked against the light integrated over
//! its emitter on the CPU, and the light clusters that pick which lights
//! each pixel shades.

mod area;
mod cloud_shadows;
mod clusters;
mod compare;
mod cone;
mod lamps;
mod layers;
mod lookup;
pub(super) mod probe;
mod reference;
pub(super) mod scene;
mod sources;
