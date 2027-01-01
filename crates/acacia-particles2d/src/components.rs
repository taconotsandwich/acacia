use acacia_api_desc as desc;
use acacia_core::{AssetRef, Vector2, Vector3};
use acacia_loader::Handle;

use acacia_vfx::engine::component_kit::{
    EmitterCore, ParticleSystemComponent, ParticleSystemDescriptor, register_particle_system_descriptor,
};
use acacia_vfx::{
    Particle, ParticleBackend, ParticleEffect, ParticleEmitParams, ParticleFinishedAction, ParticleParameterOverrides,
    ParticleParameters, ParticleParametersMut, ParticleSeedMode, ParticleStopBehavior, ParticleSystemState,
};

use crate::events::ParticleEvents2D;

/// A [`Particle`] of a 2D particle system.
pub type Particle2D = Particle<Vector2, f32, f32>;

/// [`ParticleEmitParams`] for a 2D particle system.
pub type ParticleEmitParams2D = ParticleEmitParams<Vector2, f32, f32>;

pub(crate) fn node_pose_2d(
    world: &acacia_ecs::world::World,
    entity: acacia_ecs::Entity,
) -> (acacia_core::Vector3, acacia_core::Quaternion) {
    world.get_component::<acacia_ecs::WorldTransform2D>(entity).map_or(
        (acacia_core::Vector3::ZERO, acacia_core::Quaternion::IDENTITY),
        |transform| {
            (
                Vector3::from_xy(transform.position(), 0.0),
                acacia_core::Quaternion::create_from_axis_angle(Vector3::UNIT_Z, transform.rotation()),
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
            .fold(0, |mask, camera| mask | camera.camera.culling_mask().value())
    }
}

pub(crate) fn register_gpu_executor(world: &mut acacia_ecs::world::World) {
    acacia_vfx::engine::component_kit::register_gpu_particle_system::<CpuParticleSystem2D, GpuParticleSystem2D>(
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
    /// code can read and write its particles; its death and collision
    /// events go to the event queue.
    CpuParticleSystem2D, Vector2, f32, f32, "2D", Cpu,
    events = ParticleEvents2D
}

acacia_vfx::define_particle_system! {
    /// Simulates its particles on the GPU, in the 2D particle phases. Its
    /// particles stay on the device.
    GpuParticleSystem2D, Vector2, f32, f32, "2D", Gpu,
    events = ParticleEvents2D
}

acacia_vfx::define_particle_system_handle! {
    /// A borrowed [`CpuParticleSystem2D`] or [`GpuParticleSystem2D`], for
    /// code that drives a node's system whichever backend it simulates on.
    /// Build one from either component with `From`, and match on it to reach
    /// what only one backend has.
    ParticleSystem2D, CpuParticleSystem2D, GpuParticleSystem2D, Vector2, f32, f32, "2D"
}

#[cfg(feature = "native-scripts")]
impl<'a> ParticleSystem2D<'a> {
    /// The particle system on `entity`, CPU or GPU, or `None` when the node
    /// has neither. The twin of C# `ParticleSystem2D.Of`.
    ///
    /// A declared script reads both components to find the one the node
    /// has, so it declares `write` for [`CpuParticleSystem2D`] and
    /// [`GpuParticleSystem2D`].
    pub fn of(ctx: &'a mut acacia_script_host::ctx::ScriptCtx<'_>, entity: acacia_ecs::Entity) -> Option<Self> {
        if ctx.get_on::<CpuParticleSystem2D>(entity).is_some() {
            return ctx.get_on_mut::<CpuParticleSystem2D>(entity).map(Self::Cpu);
        }
        ctx.get_on_mut::<GpuParticleSystem2D>(entity).map(Self::Gpu)
    }
}

#[cfg(test)]
#[path = "tests/node_descriptors/mod.rs"]
mod tests;
