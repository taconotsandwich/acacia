//! Rapier-backed 2D physics for acacia.

#![forbid(unsafe_code)]

pub mod backend;
pub mod plugin;

pub use backend::RapierBackend2D;
pub use plugin::PhysicsPlugin2D;
