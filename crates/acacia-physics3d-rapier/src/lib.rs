#![forbid(unsafe_code)]

pub mod backend;
pub mod plugin;

pub use backend::RapierBackend3D;
pub use plugin::PhysicsPlugin3D;
