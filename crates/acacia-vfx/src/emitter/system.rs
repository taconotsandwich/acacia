//! What every particle system component does, written once over
//! [`ParticleSystemComponent`]. `define_particle_system!` forwards each
//! public method of a component to the function of the same name here; the
//! method documentation lives on the component.

use crate::compiled::CompiledEffect;
use crate::effect::ParticleEffect;
use crate::events::kit::ParticleEvents;
use crate::parameters::{ParameterId, ParameterValue};
use crate::random::fold_seed;
use crate::simulate::StepInputs;
use crate::space::{EmitterTransform, SimVec};

use super::{
    EmitParams, EmitterCore, EmitterState, Particle, ParticleSystemComponent, ParticleSystemExt,
    RunState, StopBehavior, draw_random_seed,
};

/// The runtime state of a new system with the authored `seed`: playing when
/// `auto_play`, stopped otherwise.
pub fn new_core<V: SimVec, E: ParticleEvents>(seed: u64, auto_play: bool) -> EmitterCore<V, E> {
    let mut core = EmitterCore::new(auto_play);
    core.random_seed = draw_random_seed(seed);
    core
}

/// Draw a new seed when the system starts from stopped.
fn reseed_if_stopped<C: ParticleSystemComponent>(system: &mut C) {
    if system.core().playback.run == RunState::Stopped {
        system.reseed();
    }
}

pub fn play<C: ParticleSystemComponent>(system: &mut C) {
    reseed_if_stopped(system);
    system.core_mut().play();
}

pub fn pause<C: ParticleSystemComponent>(system: &mut C) {
    system.core_mut().pause();
}

pub fn stop_with<C: ParticleSystemComponent>(system: &mut C, behavior: StopBehavior) {
    system.core_mut().stop(behavior);
}

pub fn restart<C: ParticleSystemComponent>(system: &mut C, keep_seed: bool) {
    if !keep_seed {
        system.reseed();
    }
    system.core_mut().restart();
}

pub fn clear<C: ParticleSystemComponent>(system: &mut C) {
    system.core_mut().clear();
}

pub fn simulate<C: ParticleSystemComponent>(system: &mut C, seconds: f32, restart: bool) {
    if restart {
        system.core_mut().restart();
    } else if system.core().playback.run == RunState::Stopped {
        system.reseed();
        system.core_mut().play();
    }
    system.core_mut().seek(seconds);
}

pub fn emit<C: ParticleSystemComponent>(system: &mut C, count: u32) {
    reseed_if_stopped(system);
    system.core_mut().emit(count);
}

pub fn emit_with<C: ParticleSystemComponent>(
    system: &mut C,
    count: u32,
    params: EmitParams<C::Vec>,
) {
    reseed_if_stopped(system);
    system.core_mut().emit_with(count, params);
}

pub fn pending_emit<C: ParticleSystemComponent>(system: &C) -> u32 {
    system.core().queued_emits()
}

pub fn state<C: ParticleSystemComponent>(system: &C) -> EmitterState {
    system.core().playback.state()
}

pub fn is_emitting<C: ParticleSystemComponent>(system: &C) -> bool {
    let playback = &system.core().playback;
    playback.run != RunState::Stopped && (playback.emitting || playback.start_pending)
}

pub fn particle_count<C: ParticleSystemComponent>(system: &C) -> u32 {
    system.core().live_count()
}

pub fn playback_time<C: ParticleSystemComponent>(system: &C) -> f32 {
    system.core().playback.time
}

pub fn set_parameter<C: ParticleSystemComponent>(
    system: &mut C,
    name: &str,
    value: ParameterValue,
) {
    system.parameters_mut().set(name, value);
    system.core_mut().override_warned = false;
}

pub fn parameter<C: ParticleSystemComponent>(system: &C, name: &str) -> Option<ParameterValue> {
    let core = system.core();
    if core.resolved_effect != Some(system.effect_ref().id()) {
        return None;
    }
    let decl = core.declared.iter().find(|decl| decl.name == name)?;
    Some(
        system
            .parameters()
            .get(decl.id())
            .filter(|value| value.kind() == decl.kind() && value.is_finite())
            .unwrap_or(decl.default),
    )
}

pub fn has_parameter<C: ParticleSystemComponent>(system: &C, name: &str) -> bool {
    let core = system.core();
    core.resolved_effect == Some(system.effect_ref().id())
        && core.declared.iter().any(|decl| decl.name == name)
}

pub fn reset_parameter<C: ParticleSystemComponent>(system: &mut C, name: &str) -> bool {
    system.parameters_mut().remove(ParameterId::from_name(name))
}

pub fn simulate_step<C: ParticleSystemComponent>(
    system: &mut C,
    effect: &ParticleEffect,
    dt: f32,
    position: C::Vec,
    rotation: <C::Vec as SimVec>::Rotation,
) {
    let compiled = CompiledEffect::compile(effect);
    let inputs = StepInputs::standalone(
        EmitterTransform::new(position, rotation),
        system.active_seed(),
        system.capacity_for(compiled.lifecycle.max_particles),
    );
    system.simulate_compiled(&compiled, dt, inputs);
}

pub fn sub_emitter_particle_count<C: ParticleSystemComponent>(system: &C) -> u32 {
    system.core().sub_live_count()
}

pub fn death_events<C: ParticleSystemComponent>(
    system: &C,
) -> &[<C::Events as ParticleEvents>::Death] {
    &system.core().death_events
}

pub fn collision_events<C: ParticleSystemComponent>(
    system: &C,
) -> &[<C::Events as ParticleEvents>::Collision] {
    &system.core().collision_events
}

pub fn live_particles<C: ParticleSystemComponent>(
    system: &C,
) -> impl ExactSizeIterator<Item = Particle<C::Vec>> + '_ {
    system.core().live_particles()
}

pub fn write_particles_from<C, I>(system: &mut C, particles: I) -> u32
where
    C: ParticleSystemComponent,
    I: IntoIterator<Item = Particle<C::Vec>>,
    I::IntoIter: ExactSizeIterator,
{
    let seed = fold_seed(system.active_seed());
    let core = system.core();
    let capacity = core
        .effect_max
        .filter(|_| core.resolved_effect == Some(system.effect_ref().id()))
        .map_or(0, |effect_max| system.capacity_for(effect_max));
    system.core_mut().write_particles(particles, seed, capacity)
}
