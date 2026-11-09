//! Rapier-backed 3D physics for acacia.
//!
//! This crate owns all rapier3d-specific code: the [`RapierBackend3D`]
//! implementation of [`acacia_physics3d::PhysicsBackend3D`], the rapier<->glam
//! conversions, and the [`PhysicsPlugin3D`] that wires the rapier backend into
//! an [`acacia_app::App`]. Consumers that only need physics *types* depend on
//! `acacia-physics3d`; consumers that register the simulation depend on this
//! crate for the plugin.

#![forbid(unsafe_code)]

pub mod backend;
pub mod conversions;
pub mod plugin;

#[cfg(test)]
#[path = "tests/system_tests/mod.rs"]
mod system_tests;

pub use backend::RapierBackend3D;
pub use plugin::{PhysicsPlugin3D, PhysicsPluginError3D};
