//! The planet's atmosphere as a participating medium.
//!
//! Distances are kilometres and coefficients are per kilometre, the units the
//! published Earth measurements use. A point in the atmosphere is described
//! the way the precomputed-scattering literature does: by `r`, its distance
//! from the planet's centre, and `mu`, the cosine of the angle between the
//! view direction and the local zenith.

mod medium;
mod phase;
mod transmittance;

pub use medium::{AtmosphereMedium, MediumSample};
pub use phase::{mie_phase, rayleigh_phase};
