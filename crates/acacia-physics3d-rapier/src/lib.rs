#![forbid(unsafe_code)]

pub mod backend;
pub mod plugin;

#[cfg(test)]
#[path = "tests/system_tests/mod.rs"]
mod system_tests;

pub use backend::RapierBackend3D;
pub use plugin::PhysicsPlugin3D;
