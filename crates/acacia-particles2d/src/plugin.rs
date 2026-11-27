use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_node::NodeComponentRegistry;
use acacia_vfx::unstable::component_kit::{PARTICLE_BUDGET_ACCOUNT_SET, vfx_budget_account};
use acacia_vfx::{PARTICLE_SIMULATE_SET, VfxPlugin, VfxRenderPlugin};

use crate::simulate::particle_simulate_2d;
use crate::{
    CpuParticleSystem2D, GpuParticleSystem2D, ParticleCollisionEvent2D, ParticleDeathEvent2D,
    ParticleSystemFinishedEvent2D,
};

#[derive(Debug, Clone, Copy, Default)]
pub struct ParticlePlugin2D;

impl ParticlePlugin2D {
    pub fn new() -> Self {
        Self
    }
}

impl Plugin for ParticlePlugin2D {
    fn build(&self, app: &mut App) {
        app.world
            .register_component::<CpuParticleSystem2D>("CpuParticleSystem2D");
        app.world
            .register_component::<GpuParticleSystem2D>("GpuParticleSystem2D");
        crate::components::register_gpu_executor(&mut app.world);
        register_views(&mut app.world);
        if let Some(registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
            crate::components::register_particle_system_2d_descriptors(registry);
        }
        app.add_event::<ParticleDeathEvent2D>();
        app.add_event::<ParticleCollisionEvent2D>();
        app.add_event::<ParticleSystemFinishedEvent2D>();
        app.schedule.add_system_to_set(
            Phase::Update,
            PARTICLE_BUDGET_ACCOUNT_SET,
            vfx_budget_account::<CpuParticleSystem2D>,
        );
        app.schedule.add_system_to_set(
            Phase::Update,
            PARTICLE_BUDGET_ACCOUNT_SET,
            vfx_budget_account::<GpuParticleSystem2D>,
        );
        app.schedule.add_system_to_set(
            Phase::Update,
            PARTICLE_SIMULATE_SET,
            particle_simulate_2d::<CpuParticleSystem2D>,
        );
        app.schedule.add_system_to_set(
            Phase::Update,
            PARTICLE_SIMULATE_SET,
            particle_simulate_2d::<GpuParticleSystem2D>,
        );
        app.add_plugin(VfxPlugin);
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
        register_views(&mut app.world);
        app.add_plugin(VfxRenderPlugin);
    }
}

fn register_views(world: &mut acacia_ecs::world::World) {
    crate::view::register(world);
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;
