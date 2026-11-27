//! FFI exports for the 2D particle systems (`acacia_particle_system2d_*`).
//!
//! One ABI serves both 2D components: every entry point takes the system's
//! `backend` (`1` [`CpuParticleSystem2D`], `2` [`GpuParticleSystem2D`]),
//! and vectors cross as a `Vec3`, of which the system uses `x` and `y`.
//!
//! Authored fields round-trip as one [`FfiParticleSystem`]; the setter
//! updates them in place and never inserts the component. Playback,
//! emission, parameters and (on a CPU system) the live particles each
//! have their own entry points, and the death, collision and finished events
//! drain through per-frame readers (`particle_events`).
//!
//! [`CpuParticleSystem2D`]: acacia_particles2d::CpuParticleSystem2D
//! [`GpuParticleSystem2D`]: acacia_particles2d::GpuParticleSystem2D
//! [`FfiParticleSystem`]: acacia_scripting_core::FfiParticleSystem

mod access;
mod component;
mod parameters;
mod particles;
mod playback;

pub use component::{
    acacia_particle_system2d_get, acacia_particle_system2d_get_status, acacia_particle_system2d_set,
};
pub use parameters::{
    acacia_particle_system2d_get_parameter, acacia_particle_system2d_has_parameter,
    acacia_particle_system2d_reset_parameter, acacia_particle_system2d_set_parameter,
};
pub use particles::{
    acacia_particle_system2d_get_particles, acacia_particle_system2d_set_particles,
};
pub use playback::{
    acacia_particle_system2d_clear, acacia_particle_system2d_emit,
    acacia_particle_system2d_emit_with, acacia_particle_system2d_pause,
    acacia_particle_system2d_play, acacia_particle_system2d_restart,
    acacia_particle_system2d_simulate, acacia_particle_system2d_stop,
};
