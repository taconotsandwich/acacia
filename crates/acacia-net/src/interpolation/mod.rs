//! Snapshot interpolation for remote entities.
//!
//! Replicated script fields rarely arrive every frame. Without smoothing,
//! entities that another peer owns visibly hop between server ticks, so the
//! client shows them [`InterpolationConfig::interpolation_delay`] ticks behind
//! its estimate of the server's time and blends the two snapshots around that
//! moment.
//!
//! - [`InterpolationConfig`]: how far behind the server remote entities are
//!   shown.
//! - [`Interpolate`]: the blend of one value, linear for `f32` and spherical
//!   for `Quat`.
//!
//! The samples and the pass that writes the blended fields belong to the
//! script replication path, in `replication::script_interpolation`.

pub mod config;
pub mod interpolate;

pub use config::InterpolationConfig;
pub use interpolate::Interpolate;
