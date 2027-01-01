use acacia_core::engine::ToGlam;
use std::sync::Arc;

use acacia_app::{SortLayer, SortOrder};
use acacia_core::AssetRef;

#[cfg(test)]
use crate::buffer::ParticleBuffer;
use crate::buffer::{MAX_PARTICLE_CAPACITY, TrailTick};
use crate::compiled::CompiledEffect;
use crate::effect::ParticleEffect;
use crate::events::kit::ParticleEvents;
#[cfg(not(target_arch = "wasm32"))]
use crate::gpu::AliveSample;
use crate::gpu::{GpuChildStep, GpuFramePlan, GpuRunner};
use crate::parameters::ParticleParameterOverrides;
use crate::random::fold_seed;
use crate::simulate::core::{StepInputs, drive_emitter, sanitize_dt, simulate_emitter};
use crate::space::{EmitterTransform, SimVec};
use crate::sub_emitter::{SubEmitterState, TriggerSources, advance, release, sub_emitter_seed, sync_states};

use super::ParticleBackend;
use super::control::{ParticleFinishedAction, ParticleSeedMode, draw_random_seed};
use super::core::EmitterCore;
use super::playback::RunState;

// ---------------------------------------------------------------------------
// The particle system component contract and its engine-side runtime
// ---------------------------------------------------------------------------

const fn default_true() -> bool {
    true
}

/// The default [`simulation_speed`](ParticleSystemComponent::simulation_speed).
const fn default_speed() -> f32 {
    1.0
}

const fn default_clock() -> acacia_core::ClockId {
    acacia_core::ClockId::GAME
}

/// The authored fields of a particle system, as its node file stores them.
/// Every component deserializes through it (`#[serde(from)]`), so a loaded
/// system starts through the same constructor as every other and its
/// `auto_play` decides the starting state.
#[derive(serde::Deserialize)]
pub struct AuthoredParticleSystem {
    #[serde(default)]
    pub effect: AssetRef<ParticleEffect>,
    #[serde(default)]
    pub seed: u64,
    #[serde(default)]
    pub seed_mode: ParticleSeedMode,
    #[serde(default)]
    pub max_particles: u32,
    #[serde(default = "default_true")]
    pub auto_play: bool,
    #[serde(default = "default_speed")]
    pub simulation_speed: f32,
    #[serde(default)]
    pub sort_layer: SortLayer,
    #[serde(default)]
    pub sort_order: SortOrder,
    #[serde(default)]
    pub finished_action: ParticleFinishedAction,
    #[serde(default)]
    pub parameters: ParticleParameterOverrides,
    #[serde(default = "default_clock")]
    pub clock: acacia_core::ClockId,
}

/// The editable authored fields of a particle system component (without
/// parameter overrides).
#[derive(Debug, Clone, Copy)]
pub struct ParticleSystemAuthored {
    pub effect: AssetRef<ParticleEffect>,
    pub seed: u64,
    pub max_particles: u32,
    pub sort_layer: SortLayer,
    pub sort_order: SortOrder,
    pub simulation_speed: f32,
    pub seed_mode: ParticleSeedMode,
    pub auto_play: bool,
    pub finished_action: ParticleFinishedAction,
}

/// What the engine needs from a particle system component: its authored
/// fields and the runtime state it stores. `define_particle_system!`
/// implements it; the engine's systems and the component's own methods run
/// on it, so a component crate holds no simulation logic.
pub trait ParticleSystemComponent: acacia_ecs::Component + acacia_ecs::EnableableComponent + 'static {
    /// The particle vector type: `Vector3` in 3D, `Vector2` in 2D.
    type Vec: SimVec;
    type Events: ParticleEvents;
    /// The backend the component simulates on.
    const BACKEND: ParticleBackend;
    fn effect_ref(&self) -> AssetRef<ParticleEffect>;
    fn authored_seed(&self) -> u64;
    fn seed_mode(&self) -> ParticleSeedMode;
    fn max_particles(&self) -> u32;
    fn simulation_speed(&self) -> f32;
    fn clock(&self) -> acacia_core::ClockId;
    fn set_clock(&mut self, clock: acacia_core::ClockId);
    fn sort_layer(&self) -> SortLayer;
    fn sort_order(&self) -> SortOrder;
    fn finished_action(&self) -> ParticleFinishedAction;
    fn auto_play(&self) -> bool {
        true
    }
    fn authored_fields(&self) -> ParticleSystemAuthored {
        ParticleSystemAuthored {
            effect: self.effect_ref(),
            seed: self.authored_seed(),
            max_particles: self.max_particles(),
            sort_layer: self.sort_layer(),
            sort_order: self.sort_order(),
            simulation_speed: self.simulation_speed(),
            seed_mode: self.seed_mode(),
            auto_play: self.auto_play(),
            finished_action: self.finished_action(),
        }
    }
    fn apply_authored_fields(&mut self, _fields: ParticleSystemAuthored) {}
    fn parameter_overrides(&self) -> &ParticleParameterOverrides;
    fn parameter_overrides_mut(&mut self) -> &mut ParticleParameterOverrides;
    fn core(&self) -> &EmitterCore<Self::Vec, Self::Events>;
    /// The parameter overrides and the runtime state, borrowed together.
    fn parts_mut(
        &mut self,
    ) -> (
        &mut ParticleParameterOverrides,
        &mut EmitterCore<Self::Vec, Self::Events>,
    );

    fn core_mut(&mut self) -> &mut EmitterCore<Self::Vec, Self::Events> {
        self.parts_mut().1
    }
}

/// The engine side of a particle system component: what the simulate
/// systems, the GPU executor and the renderer do with one. Written once over
/// [`ParticleSystemComponent`], with the backend chosen by its `BACKEND`.
pub(crate) trait ParticleSystemExt: ParticleSystemComponent {
    /// The particle cap this emitter runs with for an effect whose own cap
    /// is `effect_max`: its own `max_particles` when non-zero, otherwise the
    /// effect's. The CPU buffer, the CPU render upload and the GPU slot
    /// request all size from this one value.
    fn capacity_for(&self, effect_max: u32) -> u32 {
        match self.max_particles() {
            0 => effect_max,
            max => max,
        }
    }

    /// The seed this play runs with: the authored seed for
    /// [`ParticleSeedMode::Fixed`], the play's drawn seed for [`ParticleSeedMode::Random`].
    fn active_seed(&self) -> u64 {
        match self.seed_mode() {
            ParticleSeedMode::Fixed => self.authored_seed(),
            ParticleSeedMode::Random => self.core().random_seed,
        }
    }

    /// Draw the seed a [`ParticleSeedMode::Random`] emitter's next play uses.
    fn reseed(&mut self) {
        let seed = self.authored_seed();
        self.core_mut().random_seed = draw_random_seed(seed);
    }

    /// `dt` scaled by the emitter's `simulation_speed`.
    fn scaled_dt(&self, dt: f32) -> f32 {
        let speed = self.simulation_speed();
        if speed.is_finite() && speed > 0.0 {
            dt * speed
        } else {
            0.0
        }
    }

    /// The live particle buffer, in storage space (the emitter's frame for
    /// a local-space effect).
    #[cfg(test)]
    fn particle_buffer(&self) -> &ParticleBuffer<Self::Vec> {
        &self.core().particles
    }

    /// Mutable access to the live particle buffer.
    #[cfg(test)]
    fn particle_buffer_mut(&mut self) -> &mut ParticleBuffer<Self::Vec> {
        &mut self.core_mut().particles
    }

    /// Take the finished flag the last step set, if any.
    fn take_finished(&mut self) -> bool {
        std::mem::take(&mut self.core_mut().finished)
    }

    fn invalidate_effect(&mut self) {
        self.core_mut().invalidate_effect();
    }

    /// Advance this emitter by `dt` seconds of frame time against a
    /// compiled effect. Runs with this play's seed, whatever seed `inputs`
    /// carries.
    fn simulate_compiled(&mut self, effect: &CompiledEffect, dt: f32, mut inputs: StepInputs<'_, Self::Vec>) {
        let dt = self.scaled_dt(dt);
        inputs.seed = self.active_seed();
        match Self::BACKEND {
            ParticleBackend::Cpu => {
                let (parameters, core) = self.parts_mut();
                simulate_emitter(core, effect, inputs, parameters, dt);
            }
            ParticleBackend::Gpu => plan_gpu_step(self, effect, dt, inputs),
        }
        let id = self.effect_ref().id();
        self.core_mut().resolved_effect = Some(id);
    }

    /// Take on `effect` in a frame that does not simulate this system
    /// (inactive, disabled or without a transform): its parameters and
    /// simulation space become current, and `transform`, when the node has
    /// one, is tracked so that moving while not simulated is not read as
    /// emitter velocity on the next step.
    fn sync_unsimulated(&mut self, effect: &CompiledEffect, transform: Option<EmitterTransform<Self::Vec>>) {
        let id = self.effect_ref().id();
        let (parameters, core) = self.parts_mut();
        core.sync_effect(effect, parameters);
        core.frame_simulated = false;
        core.gpu.discard_plan();
        core.resolved_effect = Some(id);
        if let Some(transform) = transform {
            core.transform = Some(transform);
        }
    }

    fn drain_death_events(&mut self) -> std::vec::Drain<'_, <Self::Events as ParticleEvents>::Death> {
        self.core_mut().death_events.drain(..)
    }

    fn drain_collision_events(&mut self) -> std::vec::Drain<'_, <Self::Events as ParticleEvents>::Collision> {
        self.core_mut().collision_events.drain(..)
    }

    /// The runtime state of each authored sub-emitter, in authored order
    /// (empty until the first sub-emitter step).
    fn sub_emitter_states(&self) -> &[SubEmitterState<Self::Vec>] {
        &self.core().sub_emitters
    }

    /// Release and advance this emitter's sub-emitters for one step.
    ///
    /// Call once per frame straight after the simulate step and before
    /// draining the death and collision events, which the release reads.
    /// `children[i]` is the compiled child of `effect.sub_emitters[i]`
    /// (`None` while it loads); a shorter slice leaves the remaining entries
    /// unresolved.
    fn simulate_sub_emitters(
        &mut self,
        effect: &CompiledEffect,
        children: &[Option<Arc<CompiledEffect>>],
        dt: f32,
        budget: Option<&mut crate::budget::VfxBudget>,
    ) {
        let core = self.core_mut();
        if effect.sub_emitters.is_empty() && core.sub_emitters.is_empty() {
            return;
        }
        sync_states(&mut core.sub_emitters, &effect.sub_emitters);
        if !core.frame_simulated {
            return;
        }
        let seed = fold_seed(self.active_seed());
        let dt = self.scaled_dt(dt);
        match Self::BACKEND {
            ParticleBackend::Cpu => {
                release_cpu_children(self.core_mut(), effect, children, seed, dt, budget);
            }
            ParticleBackend::Gpu => {
                plan_gpu_children(self.core_mut(), effect, children, seed, dt, budget);
            }
        }
    }

    /// How many times this emitter has been cleared. The executor compares
    /// it with the generation its buffers last matched.
    fn clear_generation(&self) -> u32 {
        self.core().clear_generation
    }

    /// Take the plan the GPU executor runs this frame, leaving an empty one.
    fn take_gpu_plan(&mut self) -> GpuFramePlan {
        std::mem::take(&mut self.core_mut().gpu.plan)
    }

    /// Hand a consumed plan back so its allocations are reused.
    fn return_gpu_plan(&mut self, mut plan: GpuFramePlan) {
        let gpu = &mut self.core_mut().gpu;
        if plan.frame > gpu.executed {
            gpu.cancel_plan(plan.frame);
        }
        if gpu.plan.is_empty() {
            plan.clear();
            gpu.plan = plan;
        }
    }

    /// Record an alive-count readback of this emitter's particles.
    #[cfg(not(target_arch = "wasm32"))]
    fn record_gpu_sample(&mut self, sample: AliveSample) {
        let core = self.core_mut();
        if sample.clear_generation != core.clear_generation {
            return;
        }
        let gpu = &mut core.gpu;
        if gpu.sample.is_none_or(|current| current.frame <= sample.frame) {
            gpu.main_admissions
                .reconcile(sample.frame, sample.alive, gpu.lifetime_bound);
            gpu.child_admissions
                .reconcile(sample.frame, sample.children, gpu.child_lifetime);
            gpu.sample = Some(sample);
        }
    }

    fn record_gpu_execution(&mut self, frame: u64, steps: &[f32], child_dt: f32) {
        let core = self.core_mut();
        core.gpu.executed = core.gpu.executed.max(frame);
        for &dt in steps {
            core.gpu.main_admissions.advance(frame, dt);
        }
        core.gpu.child_admissions.advance(frame, child_dt);
        if core.is_spent() && frame > core.gpu.last_spawn {
            let dt = steps.iter().sum::<f32>();
            // Seeking can advance the parent while its children are paused.
            // Completion must wait for both device clocks.
            let dt = if core.gpu.child_lifetime > 0.0 {
                dt.min(child_dt)
            } else {
                dt
            };
            core.gpu.idle += dt;
        }
    }
}

impl<C: ParticleSystemComponent> ParticleSystemExt for C {}

/// Release and advance the sub-emitters on the CPU. Children follow the
/// parent: a paused or stopped emitter neither releases nor advances them.
fn release_cpu_children<V: SimVec, E: ParticleEvents>(
    core: &mut EmitterCore<V, E>,
    effect: &CompiledEffect,
    children: &[Option<Arc<CompiledEffect>>],
    seed: u32,
    dt: f32,
    mut budget: Option<&mut crate::budget::VfxBudget>,
) {
    if core.playback.run != RunState::Running {
        return;
    }
    let sources = TriggerSources::<V, E> {
        births: &core.births,
        deaths: &core.death_events,
        death_seeds: &core.death_seeds,
        collisions: &core.collision_events,
        collision_seeds: &core.collision_seeds,
    };
    for (index, sub) in core.sub_emitters.iter_mut().enumerate() {
        let Some(Some(child)) = children.get(index) else {
            continue;
        };
        sub.report_nested_chain(child);
        release(
            sub,
            child,
            effect.sub_emitters[index].count,
            &sources,
            seed,
            index,
            budget.as_deref_mut(),
        );
    }
    for (index, sub) in core.sub_emitters.iter_mut().enumerate() {
        if let Some(Some(child)) = children.get(index) {
            advance::<V, E>(sub, child, dt);
        }
    }
}

/// Run a GPU emitter's timeline for this frame and record its steps for the
/// GPU executor (see [`crate::gpu::GpuFramePlan`]).
fn plan_gpu_step<C: ParticleSystemComponent>(
    system: &mut C,
    effect: &CompiledEffect,
    dt: f32,
    inputs: StepInputs<'_, C::Vec>,
) {
    let (parameters, core) = system.parts_mut();
    // Any plan still here was never consumed by the executor.
    core.gpu.discard_plan();
    let mut plan = std::mem::take(&mut core.gpu.plan);
    core.gpu.planned += 1;
    plan.frame = core.gpu.planned;
    plan.position = crate::buffer::ParticleVec::to_vec3(inputs.transform.position).to_glam();
    plan.rotation = (<C::Vec as SimVec>::rotation_quat(inputs.transform.rotation)).to_glam();
    plan.seed = fold_seed(inputs.seed);
    let mut runner = GpuRunner {
        plan: &mut plan,
        released: false,
    };
    drive_emitter(core, effect, inputs, parameters, dt, &mut runner);
    let released = runner.released;
    if !plan.steps.is_empty() {
        plan.parameters.extend_from_slice(&core.parameters);
        if released {
            core.gpu.last_spawn = core.gpu.planned;
        }
        if released || !core.is_spent() {
            core.gpu.idle = 0.0;
        }
    }
    core.gpu.plan = plan;
}

/// Record each sub-emitter's release and step, which the executor runs
/// after the parent's steps. Children follow the parent: a paused or
/// stopped emitter neither releases nor advances them.
fn plan_gpu_children<V: SimVec, E: ParticleEvents>(
    core: &mut EmitterCore<V, E>,
    effect: &CompiledEffect,
    children: &[Option<Arc<CompiledEffect>>],
    seed: u32,
    dt: f32,
    mut budget: Option<&mut crate::budget::VfxBudget>,
) {
    let dt = sanitize_dt(dt);
    let running = core.playback.run == RunState::Running && dt > 0.0;
    let mut lifetime = 0.0f32;
    for (index, sub) in core.sub_emitters.iter_mut().enumerate() {
        let child = children.get(index).and_then(Option::as_ref);
        if let Some(child) = child {
            // A child's program runs with its default parameters.
            let longest = child
                .initial
                .lifetime
                .max_abs_with(&child.luts, &child.default_parameters);
            if longest.is_finite() {
                lifetime = lifetime.max(longest);
            }
        }
        let (Some(child), Some(desc)) = (child, effect.sub_emitters.get(index)) else {
            continue;
        };
        sub.report_nested_chain(child);
        if !running {
            continue;
        }
        let time = sub.tick(dt);
        let trail = child
            .layout
            .trail
            .then(|| TrailTick::advance(&mut sub.gpu_trail_clock, dt, child.trail_interval));
        let events = match desc.event {
            crate::effect::SubEmitterEventDesc::Birth => core
                .gpu
                .plan
                .steps
                .iter()
                .filter(|step| step.capture)
                .fold(0u32, |sum, step| sum.saturating_add(step.spawn)),
            crate::effect::SubEmitterEventDesc::Death => core.gpu.main_admissions.count(),
            // Depth collisions are consumed a frame later, including
            // collisions that killed their parent on the device.
            crate::effect::SubEmitterEventDesc::Collision => MAX_PARTICLE_CAPACITY,
        };
        let wanted = events
            .saturating_mul(desc.count)
            .min(child.lifecycle.max_particles)
            .min(MAX_PARTICLE_CAPACITY);
        let spawn = budget.as_deref_mut().map_or(wanted, |budget| budget.reserve(wanted));
        let longest = child
            .initial
            .lifetime
            .max_abs_with(&child.luts, &child.default_parameters);
        core.gpu.child_admissions.admit(
            core.gpu.planned,
            spawn,
            if longest.is_finite() { longest.max(0.0) } else { 0.0 },
        );
        core.gpu.plan.children.push(GpuChildStep {
            index,
            effect: Arc::clone(child),
            event: desc.event,
            count: desc.count,
            spawn,
            seed: sub_emitter_seed(seed, index),
            dt,
            time,
            trail,
        });
    }
    core.gpu.child_lifetime = core.gpu.child_lifetime.max(lifetime);
}
