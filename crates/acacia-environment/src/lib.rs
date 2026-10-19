//! The world around a scene: the planet's atmosphere and the sky it draws.
//!
//! The CPU model in [`atmosphere`] is the reference the GPU passes are tested
//! against and the twin gameplay code queries, so it carries no GPU or ECS
//! dependency. The components that author it sit behind the `runtime`
//! feature, and their scripting API behind `ffi`.

pub mod atmosphere;
#[cfg(feature = "runtime")]
pub mod atmosphere_component;
#[cfg(feature = "ffi")]
pub mod ffi;
#[cfg(feature = "ffi")]
pub mod ffi_medium;
#[cfg(feature = "runtime")]
pub mod node_descriptor;
#[cfg(feature = "runtime")]
pub mod plugin;

pub use atmosphere::{mie_phase, rayleigh_phase, AtmosphereMedium, MediumSample};
#[cfg(feature = "runtime")]
pub use atmosphere_component::{Atmosphere, InvalidAtmosphere};
#[cfg(feature = "runtime")]
pub use node_descriptor::register_atmosphere_descriptor;
#[cfg(feature = "runtime")]
pub use plugin::EnvironmentPlugin;
