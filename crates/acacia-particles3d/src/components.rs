use acacia_api_desc as desc;
use acacia_core::{AssetRef, Quaternion, Vector3};
use acacia_loader::Handle;

use acacia_vfx::engine::component_kit::{
    EmitterCore, ParticleSystemComponent, ParticleSystemDescriptor, register_particle_system_descriptor,
};
use acacia_vfx::{
    Particle, ParticleBackend, ParticleEffect, ParticleEmitParams, ParticleFinishedAction, ParticleParameterOverrides,
    ParticleParameters, ParticleParametersMut, ParticleSeedMode, ParticleStopBehavior, ParticleSystemState,
};

use crate::events::ParticleEvents3D;
use crate::view;

/// A [`Particle`] of a 3D particle system.
pub type Particle3D = Particle<Vector3, Quaternion, Vector3>;

/// [`ParticleEmitParams`] for a 3D particle system.
pub type ParticleEmitParams3D = ParticleEmitParams<Vector3, Quaternion, Vector3>;

pub(crate) fn node_pose_3d(world: &acacia_ecs::world::World, entity: acacia_ecs::Entity) -> (Vector3, Quaternion) {
    world
        .get_component::<acacia_ecs::WorldTransform3D>(entity)
        .map_or((Vector3::ZERO, Quaternion::IDENTITY), |transform| {
            (transform.position(), transform.rotation())
        })
}

pub(crate) fn register_gpu_executor(world: &mut acacia_ecs::world::World) {
    acacia_vfx::engine::component_kit::register_gpu_particle_system::<CpuParticleSystem3D, GpuParticleSystem3D>(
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
    /// code can read and write its particles; its death and collision
    /// events go to the event queue.
    CpuParticleSystem3D, Vector3, Quaternion, Vector3, "3D", Cpu,
    events = ParticleEvents3D
}

acacia_vfx::define_particle_system! {
    /// Simulates its particles on the GPU, in the 3D particle phases. Its
    /// particles stay on the device.
    GpuParticleSystem3D, Vector3, Quaternion, Vector3, "3D", Gpu,
    events = ParticleEvents3D
}

acacia_vfx::define_particle_system_handle! {
    /// A borrowed [`CpuParticleSystem3D`] or [`GpuParticleSystem3D`], for
    /// code that drives a node's system whichever backend it simulates on.
    /// Build one from either component with `From`, and match on it to reach
    /// what only one backend has.
    ParticleSystem3D, CpuParticleSystem3D, GpuParticleSystem3D, Vector3, Quaternion, Vector3, "3D"
}

#[cfg(feature = "native-scripts")]
impl<'a> ParticleSystem3D<'a> {
    /// The particle system on `entity`, CPU or GPU, or `None` when the node
    /// has neither. The twin of C# `ParticleSystem3D.Of`.
    ///
    /// A declared script reads both components to find the one the node
    /// has, so it declares `write` for [`CpuParticleSystem3D`] and
    /// [`GpuParticleSystem3D`].
    pub fn of(ctx: &'a mut acacia_script_host::ctx::ScriptCtx<'_>, entity: acacia_ecs::Entity) -> Option<Self> {
        if ctx.get_on::<CpuParticleSystem3D>(entity).is_some() {
            return ctx.get_on_mut::<CpuParticleSystem3D>(entity).map(Self::Cpu);
        }
        ctx.get_on_mut::<GpuParticleSystem3D>(entity).map(Self::Gpu)
    }
}

#[cfg(test)]
#[path = "tests/node_descriptors/mod.rs"]
mod tests;
