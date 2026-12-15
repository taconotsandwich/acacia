//! 3D particle components, simulation and rendering registration.

#![forbid(unsafe_code)]

mod components;
mod culling;
mod events;
mod loader;
mod mesh;
mod plugin;
#[cfg(feature = "physics-3d")]
mod providers;
mod shape;
mod simulate;
mod view;

pub use components::{CpuParticleSystem3D, GpuParticleSystem3D, Particle3D, ParticleEmitParams3D};
pub use events::{ParticleCollisionEvent3D, ParticleDeathEvent3D, ParticleSystemFinishedEvent3D};
pub use plugin::{ParticlePlugin3D, ParticleRenderPlugin3D};

#[doc(hidden)]
pub mod unstable {
    pub use crate::components::register_particle_system_3d_descriptors;

    #[cfg(not(target_arch = "wasm32"))]
    pub fn read_gpu_particles(
        world: &acacia_ecs::world::World,
        entity: acacia_core::Entity,
    ) -> Option<Vec<crate::Particle3D>> {
        acacia_vfx::unstable::component_kit::read_gpu_pool::<crate::GpuParticleSystem3D>(world, entity)
    }
}

pub mod script;
