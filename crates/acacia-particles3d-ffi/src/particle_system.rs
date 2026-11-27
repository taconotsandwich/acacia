//! FFI exports for the 3D particle systems (`acacia_particle_system3d_*`).
//!
//! One ABI serves both 3D components: every entry point takes the system's
//! `backend` (`1` [`CpuParticleSystem3D`], `2` [`GpuParticleSystem3D`]),
//! and vectors cross as a `Vec3`.
//!
//! Authored fields round-trip as one [`FfiParticleSystem`]; the setter
//! updates them in place and never inserts the component. Playback,
//! emission, parameters and (on a CPU system) the live particles each
//! have their own entry points, and the death, collision and finished events
//! drain through per-frame readers (`particle_events`).
//!
//! [`CpuParticleSystem3D`]: acacia_particles3d::CpuParticleSystem3D
//! [`GpuParticleSystem3D`]: acacia_particles3d::GpuParticleSystem3D
//! [`FfiParticleSystem`]: acacia_scripting_core::FfiParticleSystem

mod access;
mod component;
mod parameters;
mod particles;
mod playback;

pub use component::{
    acacia_particle_system3d_get, acacia_particle_system3d_get_status, acacia_particle_system3d_set,
};
pub use parameters::{
    acacia_particle_system3d_get_parameter, acacia_particle_system3d_has_parameter,
    acacia_particle_system3d_reset_parameter, acacia_particle_system3d_set_parameter,
};
pub use particles::{
    acacia_particle_system3d_get_particles, acacia_particle_system3d_set_particles,
};
pub use playback::{
    acacia_particle_system3d_clear, acacia_particle_system3d_emit,
    acacia_particle_system3d_emit_with, acacia_particle_system3d_pause,
    acacia_particle_system3d_play, acacia_particle_system3d_restart,
    acacia_particle_system3d_simulate, acacia_particle_system3d_stop,
};
