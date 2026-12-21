use acacia_api_desc as desc;
use acacia_core::AssetRef;
use acacia_loader::Handle;
use glam::Vec2;

use acacia_vfx::unstable::component_kit::{
    EmitterCore, ParticleSystemComponent, ParticleSystemDescriptor, register_particle_system_descriptor,
};
use acacia_vfx::{
    Particle, ParticleBackend, ParticleEffect, ParticleEmitParams, ParticleFinishedAction, ParticleParameterOverrides,
    ParticleParameters, ParticleParametersMut, ParticleSeedMode, ParticleStopBehavior, ParticleSystemState,
};

use crate::events::{ParticleCollisionEvent2D, ParticleDeathEvent2D, ParticleEvents2D};

/// A [`Particle`] of a 2D particle system.
pub type Particle2D = Particle<Vec2>;

/// [`ParticleEmitParams`] for a 2D particle system.
pub type ParticleEmitParams2D = ParticleEmitParams<Vec2>;

pub(crate) fn node_pose_2d(world: &acacia_ecs::world::World, entity: acacia_ecs::Entity) -> (glam::Vec3, glam::Quat) {
    world.get_component::<acacia_ecs::WorldTransform2D>(entity).map_or(
        (glam::Vec3::ZERO, glam::Quat::IDENTITY),
        |transform| {
            (
                transform.position.extend(0.0),
                glam::Quat::from_rotation_z(transform.rotation),
            )
        },
    )
}

pub(crate) fn camera_mask_2d(world: &acacia_ecs::world::World) -> u32 {
    let cameras = acacia_render2d::camera_2d_render_jobs(world);
    if cameras.is_empty() {
        u32::MAX
    } else {
        cameras
            .iter()
            .fold(0, |mask, camera| mask | camera.camera.culling_mask())
    }
}

pub(crate) fn register_gpu_executor(world: &mut acacia_ecs::world::World) {
    acacia_vfx::unstable::component_kit::register_gpu_particle_system::<CpuParticleSystem2D, GpuParticleSystem2D>(
        world,
        node_pose_2d,
        camera_mask_2d,
    );
}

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

acacia_vfx::define_particle_system! {
    /// Simulates its particles on the CPU, in the 2D particle phases. Game
    /// code can read and write its particles and receives its death and
    /// collision events.
    CpuParticleSystem2D, Vec2, f32, "2D", Cpu,
    shadow = CpuParticleSystem2DAuthored = "CpuParticleSystem2DAuthored",
    events = ParticleEvents2D, ParticleDeathEvent2D, ParticleCollisionEvent2D
}

acacia_vfx::define_particle_system! {
    /// Simulates its particles on the GPU, in the 2D particle phases. Its
    /// particles stay on the device.
    GpuParticleSystem2D, Vec2, f32, "2D", Gpu,
    shadow = GpuParticleSystem2DAuthored = "GpuParticleSystem2DAuthored",
    events = ParticleEvents2D, ParticleDeathEvent2D, ParticleCollisionEvent2D
}

#[cfg(test)]
#[path = "tests/node_descriptors/mod.rs"]
mod tests;
