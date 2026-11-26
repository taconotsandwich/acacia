use acacia_api_desc as desc;
use acacia_core::AssetRef;
use acacia_loader::Handle;
use glam::Vec2;

use crate::unstable::component_kit::{
    EmitterCore, ParticleSystemComponent, ParticleSystemDescriptor,
    register_particle_system_descriptor,
};
use crate::{
    EmitParams, EmitterState, FinishedAction, ParameterOverrides, ParameterValue, Particle,
    ParticleBackend, ParticleCollisionEvent, ParticleDeathEvent, ParticleEffect, SeedMode,
    StopBehavior,
};

/// A [`Particle`] of a 2D particle system.
pub type Particle2D = Particle<Vec2>;

/// [`EmitParams`] for a 2D particle system.
pub type EmitParams2D = EmitParams<Vec2>;

/// Register the [`CpuParticleSystem2D`] and [`GpuParticleSystem2D`] node
/// descriptors.
pub fn register_particle_system_2d_descriptors(registry: &mut acacia_node::NodeComponentRegistry) {
    register_particle_system_descriptor::<CpuParticleSystem2D>(registry, &CPU_2D);
    register_particle_system_descriptor::<GpuParticleSystem2D>(registry, &GPU_2D);
}

const CPU_2D: ParticleSystemDescriptor = ParticleSystemDescriptor {
    name: "CpuParticleSystem2D",
    icon: desc::EditorIcons::SPARKLES,
    key: "acacia.particles2d.CpuParticleSystem2D",
    group: "acacia.particles2d.ParticleSystem2D",
    dimension: desc::ComponentDimension::Requires2D,
};

const GPU_2D: ParticleSystemDescriptor = ParticleSystemDescriptor {
    name: "GpuParticleSystem2D",
    icon: desc::EditorIcons::SPARKLES,
    key: "acacia.particles2d.GpuParticleSystem2D",
    group: "acacia.particles2d.ParticleSystem2D",
    dimension: desc::ComponentDimension::Requires2D,
};

#[cfg(feature = "particles2d")]
crate::define_particle_system! {
    /// Simulates its particles on the CPU, in the 2D particle phases. Game
    /// code can read and write its particles and receives its death and
    /// collision events.
    CpuParticleSystem2D, Vec2, f32, "2D", Cpu,
    shadow = CpuParticleSystem2DAuthored = "CpuParticleSystem2DAuthored"
}

#[cfg(feature = "particles2d")]
crate::define_particle_system! {
    /// Simulates its particles on the GPU, in the 2D particle phases. Its
    /// particles stay on the device.
    GpuParticleSystem2D, Vec2, f32, "2D", Gpu,
    shadow = GpuParticleSystem2DAuthored = "GpuParticleSystem2DAuthored"
}
