//! 2D particle components, simulation and rendering registration.

#![forbid(unsafe_code)]

mod components;
mod culling;
mod events;
mod plugin;
#[cfg(feature = "physics-2d")]
mod providers;
mod simulate;
mod view;

pub use components::{CpuParticleSystem2D, GpuParticleSystem2D, Particle2D, ParticleEmitParams2D};
pub use events::{ParticleCollisionEvent2D, ParticleDeathEvent2D, ParticleSystemFinishedEvent2D};
pub use plugin::{ParticlePlugin2D, ParticleRenderPlugin2D};

#[doc(hidden)]
pub mod unstable {
    pub use crate::components::register_particle_system_2d_descriptors;

    #[cfg(not(target_arch = "wasm32"))]
    pub fn read_gpu_particles(
        world: &acacia_ecs::world::World,
        entity: acacia_core::Entity,
    ) -> Option<Vec<crate::Particle2D>> {
        acacia_vfx::unstable::component_kit::read_gpu_pool::<crate::GpuParticleSystem2D>(world, entity)
    }
}

pub mod script;
