//! FFI exports for the particle systems (`acacia_particle_system_*`).
//!
//! One ABI serves the four components: every entry point takes the system's
//! `system_kind` (`1` [`CpuParticleSystem2D`](acacia_vfx::CpuParticleSystem2D),
//! `2` [`CpuParticleSystem3D`](acacia_vfx::CpuParticleSystem3D), `3`
//! [`GpuParticleSystem2D`](acacia_vfx::GpuParticleSystem2D), `4`
//! [`GpuParticleSystem3D`](acacia_vfx::GpuParticleSystem3D)), and vectors
//! cross as `Vec3`, of which a 2D system uses `x` and `y`. Events name their
//! emitter's [`ParticleDimension`].
//!
//! Authored fields round-trip as one [`FfiParticleSystem`]; the setter
//! updates them in place and never inserts the component. Playback,
//! emission, parameters and (on a CPU system) the live particles each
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
