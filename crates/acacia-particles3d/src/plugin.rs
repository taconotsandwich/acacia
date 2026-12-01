use acacia_app::{App, Plugin};
use acacia_vfx::unstable::component_kit::{build_particle_plugin, build_particle_render_plugin};

use crate::simulate::particle_simulate_3d;
use crate::{CpuParticleSystem3D, GpuParticleSystem3D};

#[derive(Debug, Clone, Copy, Default)]
pub struct ParticlePlugin3D;

impl ParticlePlugin3D {
    pub fn new() -> Self {
        Self
    }
}

impl Plugin for ParticlePlugin3D {
    fn build(&self, app: &mut App) {
        build_particle_plugin::<CpuParticleSystem3D, GpuParticleSystem3D, _, _, _, _>(
            app,
            ("CpuParticleSystem3D", "GpuParticleSystem3D"),
            setup_world,
            crate::components::register_particle_system_3d_descriptors,
            (
                particle_simulate_3d::<CpuParticleSystem3D>,
                particle_simulate_3d::<GpuParticleSystem3D>,
            ),
        );
        app.world
            .resource_mut::<acacia_loader::AssetServer>()
            .register_loader(crate::loader::ParticleEffectLoader3D);
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ParticleRenderPlugin3D;

impl ParticleRenderPlugin3D {
    pub fn new() -> Self {
        Self
    }
}

impl Plugin for ParticleRenderPlugin3D {
    fn build(&self, app: &mut App) {
        build_particle_render_plugin(app, register_views);
    }
}

fn setup_world(world: &mut acacia_ecs::world::World) {
    crate::components::register_gpu_executor(world);
    register_views(world);
}

fn register_views(world: &mut acacia_ecs::world::World) {
    crate::view::register(world);
    world.insert_resource(crate::mesh::SOURCE);
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;
