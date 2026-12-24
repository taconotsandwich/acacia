use crate::test_support::events::TestEvents;
use acacia_app::Time;
use acacia_core::Entity;
use acacia_ecs::{IncludeInactive, Query, Res, ResMut, WorldTransform3D};
use acacia_loader::AssetServer;
use glam::Vec3;

use crate::VfxBudget;
use crate::engine::component_kit::{
    CompiledEffectCache, ParticleOutputs, ParticleSystemComponent, SimulationInputs, SimulationResources,
    simulate_particle_system,
};

pub(crate) fn simulate_fixture<C: ParticleSystemComponent<Vec = Vec3, Events = TestEvents>>(
    mut emitters: Query<'_, (Entity, &'static mut C, Option<&'static WorldTransform3D>), IncludeInactive>,
    (time, server): (Option<Res<'_, Time>>, Option<Res<'_, AssetServer>>),
    mut budget: Option<ResMut<'_, VfxBudget>>,
    mut effects: ResMut<'_, CompiledEffectCache>,
    mut outputs: ParticleOutputs<'_, TestEvents>,
) {
    let mut resources = SimulationResources {
        server: server.as_deref(),
        effects: &mut effects,
        budget: budget.as_deref_mut(),
    };
    for (activity, (entity, mut emitter, transform)) in emitters.iter_mut() {
        let dt = time
            .as_ref()
            .and_then(|t| t.clock(emitter.clock()))
            .map_or(0.0, |c| c.delta_secs);
        simulate_particle_system(
            &mut *emitter,
            SimulationInputs {
                owner: entity,
                transform: transform.map(|t| (t.position(), t.rotation())),
                active: activity.is_active(),
                dt,
                collision: None,
            },
            &mut resources,
            &mut outputs,
            |_, _| (None, true),
            |_| None,
        );
    }
}
