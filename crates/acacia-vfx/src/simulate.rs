//! The CPU particle simulation step and its ECS systems.
//!
//! [`simulate_emitter`] advances one emitter: its lifecycle timeline plans
//! the step's spawns, new particles are born, every particle ages, the
//! effect's ops run in authored order, motion integrates (with swept world
//! collision when the effect asks for it), trails record, and particles
//! whose `age >= lifetime` retire.
//!
//! Two thin generic ECS systems — `particle_simulate_3d` and
//! `particle_simulate_2d`, one instance per particle system type — resolve
//! each emitter's [`ParticleEffect`] through the [`AssetServer`], fetch its
//! compiled form from the `CompiledEffectCache`, read its world transform,
//! and step it. Each instance queries its own component, so they never
//! alias.

mod collision;
pub(super) mod core;
mod culling;
pub(super) mod execute;
pub(super) mod frame;
pub(super) mod systems;
#[cfg(test)]
#[path = "tests/simulate/mod.rs"]
mod tests;
