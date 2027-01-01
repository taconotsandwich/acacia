//! What every particle system component does, written once over
//! [`ParticleSystemComponent`]. `define_particle_system!` forwards each
//! public method of a component to the function of the same name here; the
//! method documentation lives on the component.

use crate::buffer::ParticleVec;
use crate::compiled::CompiledEffect;
use crate::effect::ParticleEffect;
use crate::error::{ParticleSystemError, check_seconds};
use crate::events::kit::ParticleEvents;

use crate::parameters::{ParameterDecl, ParameterValue, ParticleParameters, ParticleParametersMut, current_value};
use crate::random::fold_seed;
use crate::simulate::core::StepInputs;
use crate::space::{EmitterTransform, SimVec};

use super::ParticleSystemState;
use super::access::{ParticleOf, particle_is_valid};
use super::control::{EmitParamsOf, ParticleStopBehavior, draw_random_seed, emit_params_are_valid};
use super::core::EmitterCore;
use super::playback::RunState;
use super::runtime::{ParticleSystemComponent, ParticleSystemExt};

pub use crate::error::check_simulation_speed;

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

pub fn stop_with<C: ParticleSystemComponent>(system: &mut C, behavior: ParticleStopBehavior) {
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

pub fn simulate<C: ParticleSystemComponent>(
    system: &mut C,
    seconds: f32,
    restart: bool,
) -> Result<(), ParticleSystemError> {
    check_seconds(seconds)?;
    if restart {
        system.core_mut().restart();
    } else if system.core().playback.run == RunState::Stopped {
        system.reseed();
        system.core_mut().play();
    }
    system.core_mut().seek(seconds);
    Ok(())
}

pub fn emit<C: ParticleSystemComponent>(system: &mut C, count: u32) {
    reseed_if_stopped(system);
    system.core_mut().emit(count);
}

pub fn emit_with<C: ParticleSystemComponent>(
    system: &mut C,
    count: u32,
    params: EmitParamsOf<C::Vec>,
) -> Result<(), ParticleSystemError> {
    if !emit_params_are_valid::<C::Vec>(&params) {
        return Err(ParticleSystemError::EmitParamsOutOfRange);
    }
    reseed_if_stopped(system);
    system.core_mut().emit_with(count, params);
    Ok(())
}

pub fn pending_emit<C: ParticleSystemComponent>(system: &C) -> u32 {
    system.core().queued_emits()
}

pub fn state<C: ParticleSystemComponent>(system: &C) -> ParticleSystemState {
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

pub fn parameters<C: ParticleSystemComponent>(system: &C) -> ParticleParameters<'_> {
    ParticleParameters::new(system.parameter_overrides(), declared(system))
}

/// The parameters the system's effect declares; none until it has loaded.
fn declared<C: ParticleSystemComponent>(system: &C) -> &[ParameterDecl] {
    let core = system.core();
    if core.resolved_effect == Some(system.effect_ref().id()) {
        core.declared.as_ref()
    } else {
        &[]
    }
}

pub fn parameters_mut<C: ParticleSystemComponent>(system: &mut C) -> ParticleParametersMut<'_> {
    let effect_id = system.effect_ref().id();
    let (overrides, core) = system.parts_mut();
    let declared = if core.resolved_effect == Some(effect_id) {
        core.declared.as_ref()
    } else {
        &[]
    };
    ParticleParametersMut::new(overrides, declared, &mut core.override_warned)
}

/// The value the parameter `name` runs with; `None` when the effect declares
/// no such parameter.
pub fn parameter<C: ParticleSystemComponent>(system: &C, name: &str) -> Option<ParameterValue> {
    current_value(declared(system), system.parameter_overrides(), name)
}

/// Override the parameter `name`.
pub fn set_parameter<C: ParticleSystemComponent>(system: &mut C, name: &str, value: ParameterValue) {
    parameters_mut(system).store(name, value);
}

/// Refuse a standalone step whose time is negative or not finite, or whose
/// pose [`simulate_step`] cannot place an emitter at.
pub fn check_step<V: SimVec>(dt: f32, position: V, rotation: V::Rotation) -> Result<(), ParticleSystemError> {
    check_seconds(dt)?;
    if !position.to_vec3().is_finite() || !V::is_rotation(rotation) {
        return Err(ParticleSystemError::PoseOutOfRange);
    }
    Ok(())
}

pub fn simulate_step<C: ParticleSystemComponent>(
    system: &mut C,
    effect: &ParticleEffect,
    dt: f32,
    position: C::Vec,
    rotation: <C::Vec as ParticleVec>::Rotation,
) -> Result<(), ParticleSystemError> {
    check_step(dt, position, rotation)?;
    let compiled = CompiledEffect::compile(effect);
    let inputs = StepInputs::standalone(
        EmitterTransform::new(position, C::Vec::finite_rotation(rotation)),
        system.active_seed(),
        system.capacity_for(compiled.lifecycle.max_particles),
    );
    system.simulate_compiled(&compiled, dt, inputs);
    Ok(())
}

pub fn sub_emitter_particle_count<C: ParticleSystemComponent>(system: &C) -> u32 {
    system.core().sub_live_count()
}

pub fn particles<C: ParticleSystemComponent>(system: &C) -> impl ExactSizeIterator<Item = ParticleOf<C::Vec>> + '_ {
    system.core().live_particles()
}

pub fn set_particles_from<C, I>(system: &mut C, particles: I) -> Result<u32, ParticleSystemError>
where
    C: ParticleSystemComponent,
    I: IntoIterator<Item = ParticleOf<C::Vec>>,
    I::IntoIter: ExactSizeIterator + Clone,
{
    let particles = particles.into_iter();
    if !particles.clone().all(|particle| particle_is_valid::<C::Vec>(&particle)) {
        return Err(ParticleSystemError::ParticleOutOfRange);
    }
    let seed = fold_seed(system.active_seed());
    let core = system.core();
    let capacity = core
        .effect_max
        .filter(|_| core.resolved_effect == Some(system.effect_ref().id()))
        .map_or(0, |effect_max| system.capacity_for(effect_max));
    Ok(system.core_mut().set_particles(particles, seed, capacity))
}
