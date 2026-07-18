//! Canonical machine-readable API and component descriptors.
//!
//! This crate is the shared descriptor spine for Rust runtime components,
//! generated C# script descriptors, scene serialization, editor inspectors, and
//! binding generation. ECS storage IDs remain transient; descriptor IDs are
//! stable UUIDv5 values derived from canonical keys.

mod component;
mod field;
mod identity;
mod registry;

pub use component::*;
pub use field::*;
pub use identity::*;
pub use registry::*;

#[cfg(test)]
mod tests;
