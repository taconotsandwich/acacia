use std::sync::Arc;

use acacia_core::{AssetId, AssetRef, AssetState, Entity};
use acacia_ecs::world::World;
use acacia_ecs::{Commands, EventWriter, IncludeInactive, Query, ResMut};
use acacia_loader::AssetServer;

use crate::budget::VfxBudget;
use crate::compiled::{CompiledEffect, CompiledEffectCache};
use crate::effect::ParticleEffect;
use crate::emitter::ParticleBackend;
use crate::emitter::control::ParticleFinishedAction;
use crate::emitter::runtime::{ParticleSystemComponent, ParticleSystemExt};
use crate::events::ParticleDimension;
use crate::events::kit::ParticleEvents;
use crate::validate::capability::ValidationTarget;

use super::culling::{emitter_bounding_radius, gpu_effect_bound_radius};

// ---------------------------------------------------------------------------
// Asset resolution
// ---------------------------------------------------------------------------

/// Resolve a [`ParticleEffect`] by id through the [`AssetServer`].
///
/// Returns the loaded asset, or `None` when the id is nil / unknown / still
/// loading. Mirrors the resolve helpers in `acacia-animation3d`: prefer an
/// existing handle, otherwise kick off a load (so a freshly-referenced effect
/// starts loading and resolves on a later frame).
pub(super) fn resolve_effect(server: &AssetServer, id: AssetId) -> Option<Arc<ParticleEffect>> {
    if id == AssetId::NIL {
        return None;
    }
    if let Some(handle) = server.get_handle::<ParticleEffect>(id) {
        return handle.get();
    }
    if server.has_catalog_entry(id) {
        let handle = server.load::<ParticleEffect>(id);
        if handle.state() == AssetState::Loaded {
            return handle.get();
        }
    }
    None
}

/// Resolve the [`ParticleEffect`] `effect` names through the world's
/// [`AssetServer`], as the simulate systems do: `None` without a server, for
/// a nil or unknown id, or while the asset is still loading.
pub fn resolve_world_effect(world: &World, effect: AssetRef<ParticleEffect>) -> Option<Arc<ParticleEffect>> {
    let server = world.get_resource::<AssetServer>()?;
    resolve_effect(&server, effect.id())
}

/// Resolve an emitter's authored child effects and run its sub-emitter step.
/// Resolution is skipped entirely for the common effect that authors no
/// sub-emitters.
///
/// Must run before the death/collision event drains below: the release reads
/// those buffers.
pub(super) fn release_sub_emitters<C: ParticleSystemComponent>(
    server: &AssetServer,
    cache: &mut CompiledEffectCache,
    emitter: &mut C,
    effect: &CompiledEffect,
    dt: f32,
    target: ValidationTarget,
    budget: Option<&mut VfxBudget>,
) {
    if effect.sub_emitters.is_empty() && emitter.sub_emitter_states().is_empty() {
        return;
    }
    let children: Vec<Option<Arc<CompiledEffect>>> = effect
        .sub_emitters
        .iter()
        .map(|desc| {
            let id = desc.effect.id();
            resolve_effect(server, id).map(|child| {
                let compiled = cache.get(id, &child);
                cache.report_capabilities(id, &child, target);
                compiled
            })
        })
        .collect();
    emitter.simulate_sub_emitters(effect, &children, dt, budget);
}

// ---------------------------------------------------------------------------
// ECS systems
// ---------------------------------------------------------------------------

/// `Update`-phase system: reset the global particle budget for the new frame.
///
/// Runs before the per-type accounting systems (ordered in [`VfxPlugin`]). Resetting
/// to the full [`VfxBudget::global_particle_budget`] and then subtracting *all*
/// emitters' current live counts up front is what makes the global cap correct:
/// by the time any emitter spawns, `frame_remaining` already reflects every
/// existing particle, so a later emitter's large population can never be
/// "spent" by an earlier emitter's spawns. Existing particles are never killed;
/// only the leftover headroom is available for new spawns. No-op when no budget
/// resource is registered.
///
/// Retained populations count even while disabled, inactive or unplaced.
/// GPU admissions are charged independently of delayed readback statistics.
///
/// [`VfxPlugin`]: crate::plugin::VfxPlugin
pub fn vfx_budget_begin_frame(budget: Option<ResMut<'_, VfxBudget>>) {
    let Some(mut budget) = budget else {
        return;
    };
    budget.begin_frame();
}

pub fn vfx_budget_account<C: ParticleSystemComponent>(
    budget: Option<ResMut<'_, VfxBudget>>,
    emitters: Query<'_, &'static C, IncludeInactive>,
) {
    let Some(mut budget) = budget else {
        return;
    };
    for (_, emitter) in emitters.iter() {
        budget.account(emitter.core().budget_count());
    }
}

// ---------------------------------------------------------------------------
// LOD distance and frustum culling
//
// Both simulate systems query the active camera themselves and test each
// emitter's own bounding sphere against its frustum, rather than reading the
// render crates' `VisibilityBitset3D`/`VisibilityBitset2D`: those are written
// per *renderable* entity (`frustum_cull_system` only visits entities with a
// `MeshFilter`), so an emitter's bit is never set and testing it would report
// every emitter off-screen. The camera-selection rule here is deliberately the
// same one `frustum_cull_system` uses, so an emitter is culled against the very
// camera the mesh renderers are culled against. See `simulate/culling.rs`.
// ---------------------------------------------------------------------------

pub type ParticleOutputs<'w, E> = (
    EventWriter<'w, <E as ParticleEvents>::Death>,
    EventWriter<'w, <E as ParticleEvents>::Collision>,
    EventWriter<'w, <E as ParticleEvents>::Finished>,
    Commands<'w>,
    Option<ResMut<'w, acacia_events::EngineEventQueue>>,
);

/// Report a finished emitter and carry out its [`ParticleFinishedAction`].
fn report_finished<E: ParticleEvents>(
    commands: &mut Commands<'_>,
    writer: &mut EventWriter<'_, E::Finished>,
    engine_events: &mut Option<ResMut<'_, acacia_events::EngineEventQueue>>,
    entity: Entity,
    dimension: ParticleDimension,
    action: ParticleFinishedAction,
) {
    writer.send(E::finished(entity, dimension));
    if let Some(queue) = engine_events.as_deref_mut() {
        crate::events::publish_finished_to_engine_queue(queue, dimension, entity);
    }
    match action {
        ParticleFinishedAction::None => {}
        ParticleFinishedAction::Disable => commands.set_active(entity, false),
        ParticleFinishedAction::Destroy => commands.despawn_recursive(entity),
    }
}

/// Forward an emitter's events from its last step and report it if it
/// finished.
pub(super) fn publish_emitter_events<C: ParticleSystemComponent>(
    emitter: &mut C,
    entity: Entity,
    dimension: ParticleDimension,
    compiled: &CompiledEffect,
    outputs: &mut ParticleOutputs<'_, C::Events>,
) {
    let (death_writer, collision_writer, finished_writer, commands, engine_events) = outputs;
    if compiled.events.death {
        for event in emitter.drain_death_events() {
            if let Some(queue) = engine_events.as_deref_mut() {
                let (emitter_entity, lifetime) = C::Events::death_meta(&event);
                let (position, velocity) = C::Events::death_vectors(&event);
                crate::events::publish_death_to_engine_queue(
                    queue,
                    dimension,
                    emitter_entity,
                    position,
                    velocity,
                    lifetime,
                );
            }
            death_writer.send(event);
        }
    }
    if compiled.events.collision {
        for event in emitter.drain_collision_events() {
            if let Some(queue) = engine_events.as_deref_mut() {
                let (emitter_entity, collided) = C::Events::collision_meta(&event);
                let (position, normal) = C::Events::collision_vectors(&event);
                crate::events::publish_collision_to_engine_queue(
                    queue,
                    dimension,
                    emitter_entity,
                    position,
                    normal,
                    collided,
                );
            }
            collision_writer.send(event);
        }
    }
    if emitter.take_finished() {
        report_finished::<C::Events>(
            commands,
            finished_writer,
            engine_events,
            entity,
            dimension,
            emitter.finished_action(),
        );
    }
}

/// The emitter's bounding radius for culling: a GPU system's particles stay
/// on the device, so its bound comes from the effect alone.
pub(super) fn culling_radius<C: ParticleSystemComponent>(
    emitter: &C,
    compiled: &CompiledEffect,
    position: C::Vec,
) -> f32 {
    if C::BACKEND == ParticleBackend::Gpu {
        gpu_effect_bound_radius(compiled)
    } else {
        emitter_bounding_radius(emitter.core(), position)
    }
}
