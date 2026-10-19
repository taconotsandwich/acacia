//! The world around a scene: the planet's atmosphere and the sky it draws.
//!
//! The CPU model here is the reference the GPU passes are tested against and
//! the twin gameplay code queries, so it carries no GPU or ECS dependency.

pub mod atmosphere;

pub use atmosphere::{mie_phase, rayleigh_phase, AtmosphereMedium, MediumSample};
