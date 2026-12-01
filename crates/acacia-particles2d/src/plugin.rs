use acacia_app::{App, Plugin};
use acacia_vfx::unstable::component_kit::{build_particle_plugin, build_particle_render_plugin};

use crate::simulate::particle_simulate_2d;
use crate::{CpuParticleSystem2D, GpuParticleSystem2D};

#[derive(Debug, Clone, Copy, Default)]
pub struct ParticlePlugin2D;

impl ParticlePlugin2D {
    pub fn new() -> Self {
        Self
    }
}

impl Plugin for ParticlePlugin2D {
    fn build(&self, app: &mut App) {
        build_particle_plugin::<CpuParticleSystem2D, GpuParticleSystem2D, _, _, _, _>(
            app,
            ("CpuParticleSystem2D", "GpuParticleSystem2D"),
            setup_world,
            crate::components::register_particle_system_2d_descriptors,
            (
                particle_simulate_2d::<CpuParticleSystem2D>,
                particle_simulate_2d::<GpuParticleSystem2D>,
            ),
        );
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ParticleRenderPlugin2D;

impl ParticleRenderPlugin2D {
    pub fn new() -> Self {
        Self
    }
}

impl Plugin for ParticleRenderPlugin2D {
    fn build(&self, app: &mut App) {
        build_particle_render_plugin(app, crate::view::register);
    }
}

fn setup_world(world: &mut acacia_ecs::world::World) {
    crate::components::register_gpu_executor(world);
    crate::view::register(world);
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;
