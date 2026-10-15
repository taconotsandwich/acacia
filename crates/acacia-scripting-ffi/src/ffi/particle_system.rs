//! FFI exports for the particle systems (`acacia_particle_system_*`).
//!
//! One dimension-agnostic ABI serves both components: every entry point
//! takes the system's `dimension` ([`ParticleDimension`] code: `1` for
//! [`ParticleSystem2D`](acacia_vfx::ParticleSystem2D), `2` for
//! [`ParticleSystem3D`](acacia_vfx::ParticleSystem3D)), and vectors cross as
//! `Vec3`, of which a 2D system uses `x` and `y`.
//!
//! Authored fields round-trip as one [`FfiParticleSystem`]; the setter
//! updates them in place and never inserts the component. Playback,
//! emission, parameters and (on the CPU backend) the live particles each
//! have their own entry points, and the death, collision and finished events
//! drain through per-frame readers (`particle_events`).
//!
//! [`ParticleDimension`]: acacia_vfx::ParticleDimension
//! [`FfiParticleSystem`]: acacia_scripting_core::FfiParticleSystem

mod access;
mod component;
mod parameters;
mod particles;
mod playback;

pub use component::{
    acacia_particle_system_get, acacia_particle_system_get_status, acacia_particle_system_set,
};
pub use parameters::{
    acacia_particle_system_get_parameter, acacia_particle_system_has_parameter,
    acacia_particle_system_reset_parameter, acacia_particle_system_set_parameter,
};
pub use particles::{acacia_particle_system_get_particles, acacia_particle_system_set_particles};
pub use playback::{
    acacia_particle_system_clear, acacia_particle_system_emit, acacia_particle_system_emit_with,
    acacia_particle_system_pause, acacia_particle_system_play, acacia_particle_system_restart,
    acacia_particle_system_simulate, acacia_particle_system_stop,
};

#[cfg(test)]
#[path = "../tests/ffi/particle_system/mod.rs"]
mod tests;
