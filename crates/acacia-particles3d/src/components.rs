use acacia_api_desc as desc;
use acacia_core::AssetRef;
use acacia_loader::Handle;
use glam::{Quat, Vec3};

use acacia_vfx::unstable::component_kit::{
    EmitterCore, ParticleSystemComponent, ParticleSystemDescriptor, register_particle_system_descriptor,
};
use acacia_vfx::{
    Particle, ParticleBackend, ParticleEffect, ParticleEmitParams, ParticleFinishedAction, ParticleParameterOverrides,
    ParticleParameters, ParticleParametersMut, ParticleSeedMode, ParticleStopBehavior, ParticleSystemState,
};

use crate::events::ParticleEvents3D;
use crate::view;
use crate::{ParticleCollisionEvent3D, ParticleDeathEvent3D};

/// A [`Particle`] of a 3D particle system.
pub type Particle3D = Particle<Vec3>;

/// [`ParticleEmitParams`] for a 3D particle system.
pub type ParticleEmitParams3D = ParticleEmitParams<Vec3>;

pub(crate) fn node_pose_3d(world: &acacia_ecs::world::World, entity: acacia_ecs::Entity) -> (Vec3, Quat) {
    world
        .get_component::<acacia_ecs::WorldTransform3D>(entity)
        .map_or((Vec3::ZERO, Quat::IDENTITY), |transform| {
            (transform.position, transform.rotation)
        })
}

pub(crate) fn register_gpu_executor(world: &mut acacia_ecs::world::World) {
    acacia_vfx::unstable::component_kit::register_gpu_particle_system::<CpuParticleSystem3D, GpuParticleSystem3D>(
        world,
        node_pose_3d,
        view::camera_mask,
    );
}

/// Register the [`CpuParticleSystem3D`] and [`GpuParticleSystem3D`] node
/// descriptors.
pub fn register_particle_system_3d_descriptors(registry: &mut acacia_node::NodeComponentRegistry) {
    register_particle_system_descriptor::<CpuParticleSystem3D>(registry, &CPU_3D);
    register_particle_system_descriptor::<GpuParticleSystem3D>(registry, &GPU_3D);
}

const CPU_3D: ParticleSystemDescriptor = ParticleSystemDescriptor {
    name: "CpuParticleSystem3D",
    icon: desc::EditorIcons::SPARKLES,
    key: "acacia.particles3d.CpuParticleSystem3D",
    group: "acacia.particles3d.ParticleSystem3D",
    dimension: desc::ComponentDimension::Requires3D,
};

const GPU_3D: ParticleSystemDescriptor = ParticleSystemDescriptor {
    name: "GpuParticleSystem3D",
    icon: desc::EditorIcons::SPARKLES,
    key: "acacia.particles3d.GpuParticleSystem3D",
    group: "acacia.particles3d.ParticleSystem3D",
    dimension: desc::ComponentDimension::Requires3D,
};

acacia_vfx::define_particle_system! {
    /// Simulates its particles on the CPU, in the 3D particle phases. Game
    /// code can read and write its particles and receives its death and
    /// collision events.
    CpuParticleSystem3D, Vec3, Quat, "3D", Cpu,
    shadow = CpuParticleSystem3DAuthored = "CpuParticleSystem3DAuthored",
    events = ParticleEvents3D, ParticleDeathEvent3D, ParticleCollisionEvent3D
}

acacia_vfx::define_particle_system! {
    /// Simulates its particles on the GPU, in the 3D particle phases. Its
    /// particles stay on the device.
    GpuParticleSystem3D, Vec3, Quat, "3D", Gpu,
    shadow = GpuParticleSystem3DAuthored = "GpuParticleSystem3DAuthored",
    events = ParticleEvents3D, ParticleDeathEvent3D, ParticleCollisionEvent3D
}

#[cfg(test)]
#[path = "tests/node_descriptors/mod.rs"]
mod tests;
