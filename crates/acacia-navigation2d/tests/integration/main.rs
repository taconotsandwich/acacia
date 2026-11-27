//! The crate's one integration test binary.

mod agent_avoidance;
mod bake_scene;
mod debug_draw;
#[cfg(feature = "physics-2d")]
mod physics_colliders;
mod plugin_registration;
mod runtime_bake;
