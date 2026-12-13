use acacia_core::{AssetId, Entity};
use acacia_loader::AssetServer;

use crate::budget::VfxBudget;
use crate::compiled::CompiledEffectCache;
use crate::emitter::runtime::{ParticleSystemComponent, ParticleSystemExt};
use crate::events::CollisionProvider;
use crate::mesh_source::SurfaceSamples;
use crate::space::{EmitterTransform, SimVec};
use crate::validate::capability::ValidationTarget;

use super::core::StepInputs;
use super::systems::{ParticleOutputs, culling_radius, publish_emitter_events, release_sub_emitters, resolve_effect};

pub struct SimulationInputs<'a, V: SimVec> {
    pub owner: Entity,
    pub transform: Option<(V, V::Rotation)>,
    pub active: bool,
    pub dt: f32,
    pub collision: Option<&'a dyn CollisionProvider>,
}

pub struct SimulationResources<'a> {
    pub server: Option<&'a AssetServer>,
    pub effects: &'a mut CompiledEffectCache,
    pub budget: Option<&'a mut VfxBudget>,
}

pub fn simulate_particle_system<'a, C: ParticleSystemComponent>(
    emitter: &mut C,
    frame: SimulationInputs<'_, C::Vec>,
    resources: &mut SimulationResources<'_>,
    outputs: &mut ParticleOutputs<'_, C::Events>,
    lod: impl FnOnce(C::Vec, f32) -> (Option<f32>, bool),
    mesh: impl FnOnce(Option<AssetId>) -> Option<&'a dyn SurfaceSamples>,
) {
    let Some(server) = resources.server else {
        emitter.invalidate_effect();
        return;
    };
    let id = emitter.effect_ref().id();
    let Some(effect) = resolve_effect(server, id) else {
        emitter.invalidate_effect();
        return;
    };
    let compiled = resources.effects.get(id, &effect);
    let transform = frame
        .transform
        .map(|(position, rotation)| EmitterTransform::new(position, rotation));
    let transform = match transform {
        Some(transform) if frame.active => transform,
        transform => {
            emitter.sync_unsimulated(&compiled, transform);
            return;
        }
    };
    let dimension = C::Vec::DIMENSION;
    let target = ValidationTarget::new(C::BACKEND, dimension);
    resources.effects.report_capabilities(id, &effect, target);
    let mesh_data = mesh(compiled.shape.mesh);
    let radius = culling_radius(emitter, &compiled, transform.position);
    let (distance, visible) = lod(transform.position, radius);
    let inputs = StepInputs {
        owner: frame.owner,
        transform,
        seed: emitter.authored_seed(),
        capacity: emitter.capacity_for(compiled.lifecycle.max_particles),
        distance,
        visible,
        budget: resources.budget.as_deref_mut(),
        mesh: mesh_data,
        collision: frame.collision,
    };
    emitter.simulate_compiled(&compiled, frame.dt, inputs);
    release_sub_emitters(
        server,
        resources.effects,
        emitter,
        &compiled,
        frame.dt,
        target,
        resources.budget.as_deref_mut(),
    );
    publish_emitter_events(emitter, frame.owner, dimension, &compiled, outputs);
}
