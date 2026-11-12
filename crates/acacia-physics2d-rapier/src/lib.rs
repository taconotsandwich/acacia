//! Rapier-backed 2D physics for acacia.
//!
//! This crate owns all rapier2d-specific code: the [`RapierBackend2D`]
//! implementation of [`acacia_physics2d::PhysicsBackend2D`], the glam ↔ rapier2d
//! conversions, and the [`PhysicsPlugin2D`] that wires the rapier backend into
//! an [`acacia_app::App`]. Consumers that only need physics *types* depend on
//! `acacia-physics2d`; consumers that register the simulation depend on this
//! crate for the plugin.

#![forbid(unsafe_code)]

pub mod backend;
pub mod conversions;
pub mod plugin;

#[cfg(test)]
#[path = "tests/system_tests/mod.rs"]
mod system_tests;

pub use backend::RapierBackend2D;
pub use plugin::{PhysicsPlugin2D, PhysicsPluginError2D};
