use acacia_core::AssetRef;
use acacia_loader::Handle;
use glam::{Quat, Vec3};

use crate::unstable::component_kit::{EmitterCore, ParticleSystemComponent};
use crate::{
    EmitParams, EmitterState, FinishedAction, ParameterOverrides, ParameterValue, Particle,
    ParticleBackend, ParticleCollisionEvent, ParticleDeathEvent, ParticleEffect, SeedMode,
    StopBehavior,
};

/// A [`Particle`] of a 3D particle system.
pub type Particle3D = Particle<Vec3>;

/// [`EmitParams`] for a 3D particle system.
pub type EmitParams3D = EmitParams<Vec3>;

#[cfg(feature = "particles3d")]
crate::define_particle_system! {
    /// Simulates its particles on the CPU, in the 3D particle phases. Game
    /// code can read and write its particles and receives its death and
    /// collision events.
    CpuParticleSystem3D, Vec3, Quat, "3D", Cpu,
    shadow = CpuParticleSystem3DAuthored = "CpuParticleSystem3DAuthored"
}

#[cfg(feature = "particles3d")]
crate::define_particle_system! {
    /// Simulates its particles on the GPU, in the 3D particle phases. Its
    /// particles stay on the device.
    GpuParticleSystem3D, Vec3, Quat, "3D", Gpu,
    shadow = GpuParticleSystem3DAuthored = "GpuParticleSystem3DAuthored"
}
