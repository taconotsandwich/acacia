use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_node::NodeComponentRegistry;
use acacia_vfx::unstable::component_kit::{PARTICLE_BUDGET_ACCOUNT_SET, vfx_budget_account};
use acacia_vfx::{PARTICLE_SIMULATE_SET, VfxPlugin, VfxRenderPlugin};

use crate::simulate::particle_simulate_3d;
use crate::{
    CpuParticleSystem3D, GpuParticleSystem3D, ParticleCollisionEvent3D, ParticleDeathEvent3D,
    ParticleSystemFinishedEvent3D,
};

#[derive(Debug, Clone, Copy, Default)]
pub struct ParticlePlugin3D;

impl ParticlePlugin3D {
    pub fn new() -> Self {
        Self
    }
}

impl Plugin for ParticlePlugin3D {
    fn build(&self, app: &mut App) {
        app.world
            .register_component::<CpuParticleSystem3D>("CpuParticleSystem3D");
        app.world
            .register_component::<GpuParticleSystem3D>("GpuParticleSystem3D");
        crate::components::register_gpu_executor(&mut app.world);
        register_views(&mut app.world);
        if let Some(registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
            crate::components::register_particle_system_3d_descriptors(registry);
        }
        app.add_event::<ParticleDeathEvent3D>();
        app.add_event::<ParticleCollisionEvent3D>();
        app.add_event::<ParticleSystemFinishedEvent3D>();
        app.schedule.add_system_to_set(
            Phase::Update,
            PARTICLE_BUDGET_ACCOUNT_SET,
            vfx_budget_account::<CpuParticleSystem3D>,
        );
        app.schedule.add_system_to_set(
            Phase::Update,
            PARTICLE_BUDGET_ACCOUNT_SET,
            vfx_budget_account::<GpuParticleSystem3D>,
        );
        app.schedule.add_system_to_set(
            Phase::Update,
            PARTICLE_SIMULATE_SET,
            particle_simulate_3d::<CpuParticleSystem3D>,
        );
        app.schedule.add_system_to_set(
            Phase::Update,
            PARTICLE_SIMULATE_SET,
            particle_simulate_3d::<GpuParticleSystem3D>,
        );
        app.add_plugin(VfxPlugin);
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
        register_views(&mut app.world);
        app.add_plugin(VfxRenderPlugin);
    }
}

fn register_views(world: &mut acacia_ecs::world::World) {
    crate::view::register(world);
    world.insert_resource(crate::mesh::SOURCE);
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;
