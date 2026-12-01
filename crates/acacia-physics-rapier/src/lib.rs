//! Shared Rapier simulation core, query helpers, and proof/plugin utilities
//! across 2D and 3D Rapier physics backends.

#![forbid(unsafe_code)]

pub mod common;
pub mod plugin;
pub mod proof_macros;

mod backend_core;
mod backend_queries;

#[cfg(feature = "2d")]
pub mod dim2;
#[cfg(feature = "3d")]
pub mod dim3;

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
