//! Direct light on PBR surfaces, checked against the light integrated over
//! its emitter on the CPU, and the light clusters that pick which lights
//! each pixel shades.

mod area;
mod clusters;
mod lamps;
mod probe;
mod reference;
mod scene;
