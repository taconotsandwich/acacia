use acacia_core::engine::EntityBits;
use acacia_core::{Entity, Vector4};

use crate::budget::{VfxBudget, should_simulate_while_culled};
use crate::buffer::{MAX_PARTICLE_CAPACITY, ParticleInit};
use crate::compiled::CompiledEffect;
use crate::compiled::values::EvalContext;
use crate::emitter::control::EmitParamsOf;
use crate::emitter::core::EmitterCore;
use crate::emitter::playback::{PlanInputs, RunState};
use crate::events::CollisionProvider;
use crate::events::kit::ParticleEvents;
use crate::lod::lod_spawn_scale;
use crate::mesh_source::SurfaceSamples;
use crate::parameters::ParticleParameterOverrides;
use crate::random::{ParticleRandom, channel, fold_seed, particle_seed};
use crate::space::{EmitterTransform, SimFrame, SimVec};
use crate::sub_emitter::TriggerPoint;

use super::execute::{OpContext, integrate, kill_expired_in, run_ops};

/// Upper bound (seconds) on a single simulation step's delta time.
///
/// `Time::delta_time()` is not upper-bounded, so a hitch or a resumed window
/// can hand the simulation one enormous `dt`; clamping keeps a recovered
/// hitch to at most one second of catch-up.
pub(crate) const MAX_DELTA_SECS: f32 = 1.0;

/// The fixed step prewarming and seeking simulate in.
pub(super) const PREWARM_STEP: f32 = 1.0 / 30.0;

/// The most fixed steps one prewarm or seek runs (about five and a half
/// minutes of simulated time).
pub(super) const MAX_FIXED_STEPS: u32 = 10_000;

/// Set once a prewarm or seek has been cut short, so the warning is given
/// once.
static FIXED_STEPS_CUT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The step lengths a prewarm or seek of `seconds` runs: whole
/// [`PREWARM_STEP`]s, then one shorter step for what is left, so the steps
/// add up to `seconds`. At most [`MAX_FIXED_STEPS`] run; a longer span is
/// cut short, with a one-time warning.
pub(crate) fn fixed_steps(seconds: f32) -> impl Iterator<Item = f32> {
    let seconds = if seconds.is_finite() { seconds.max(0.0) } else { 0.0 };
    let steps = seconds / PREWARM_STEP;
    // Within rounding of a whole number of steps, there is no remainder.
    let nearest = steps.round();
    let (whole, remainder) = if (steps - nearest).abs() <= steps.max(1.0) * 4.0 * f32::EPSILON {
        (nearest, 0.0)
    } else {
        let whole = steps.floor();
        (whole, seconds - whole * PREWARM_STEP)
    };
    let wanted = whole + if remainder > 0.0 { 1.0 } else { 0.0 };
    if wanted > MAX_FIXED_STEPS as f32 && !FIXED_STEPS_CUT.swap(true, std::sync::atomic::Ordering::Relaxed) {
        tracing::warn!(
            seconds,
            max_steps = MAX_FIXED_STEPS,
            "a particle prewarm or seek this long is cut short"
        );
    }
    let whole = (whole as u32).min(MAX_FIXED_STEPS);
    let remainder = (remainder > 0.0 && whole < MAX_FIXED_STEPS).then_some(remainder);
    std::iter::repeat_n(PREWARM_STEP, whole as usize).chain(remainder)
}

/// Sanitize a frame delta: non-finite becomes `0`, the rest is clamped to
/// `[0, MAX_DELTA_SECS]`.
pub(crate) fn sanitize_dt(dt: f32) -> f32 {
    if dt.is_finite() {
        dt.clamp(0.0, MAX_DELTA_SECS)
    } else {
        0.0
    }
}

/// What one emitter step runs against besides the emitter and its effect.
pub(crate) struct StepInputs<'a, V: SimVec> {
    /// The emitter's entity, named in the events it reports.
    pub owner: Entity,
    /// The emitter's transform this frame.
    pub transform: EmitterTransform<V>,
    /// The seed this play runs with.
    pub seed: u64,
    /// The particle cap.
    pub capacity: u32,
    /// Camera distance for level of detail (`None`: full detail).
    pub distance: Option<f32>,
    /// Whether the emitter is in view (`true` when unknown).
    pub visible: bool,
    /// The frame's global particle budget, if any.
    pub budget: Option<&'a mut VfxBudget>,
    /// Surface data for a `MeshSurface` shape (`None`: spawn at the origin).
    pub mesh: Option<&'a dyn SurfaceSamples>,
    /// Swept collision queries, used when the effect collides with the world.
    pub collision: Option<&'a dyn CollisionProvider>,
}

impl<V: SimVec> StepInputs<'_, V> {
    /// Inputs for a standalone step: full detail, in view, no budget, no
    /// mesh, no collision.
    pub(crate) fn standalone(transform: EmitterTransform<V>, seed: u64, capacity: u32) -> Self {
        Self {
            owner: Entity::PLACEHOLDER,
            transform,
            seed,
            capacity,
            distance: None,
            visible: true,
            budget: None,
            mesh: None,
            collision: None,
        }
    }
}

/// The per-step values every phase of a step reads.
#[derive(Clone, Copy)]
pub(crate) struct StepContext<'a, V: SimVec> {
    pub effect: &'a CompiledEffect,
    pub frame: SimFrame<V>,
    pub seed: u32,
    pub dt: f32,
    /// World-space emitter velocity.
    pub emitter_velocity: V,
    pub moved: f32,
    pub lod_scale: f32,
    pub mesh: Option<&'a dyn SurfaceSamples>,
    pub collision: Option<&'a dyn CollisionProvider>,
    /// Whether this step reports events (prewarm and seek steps do not).
    pub capture: bool,
}

/// Where an emitter's steps run.
///
/// [`drive_emitter`] owns the timeline (start, prewarm, seek, the frame's
/// step, finishing) for both backends; a runner owns the particles. The CPU
/// runner simulates each step at once; the GPU runner records it for the
/// GPU executor, which replays the same steps on the device.
pub(crate) trait StepRunner<V: SimVec, E: ParticleEvents> {
    /// Whether every particle (sub-emitters' included) is known to have died.
    fn all_dead(&self, core: &EmitterCore<V, E>, effect: &CompiledEffect) -> bool;

    /// Get the particle store ready for `effect` before this frame's steps.
    fn prepare(&mut self, core: &mut EmitterCore<V, E>, effect: &CompiledEffect, capacity: u32);

    /// Run (or record) one step.
    fn step(
        &mut self,
        core: &mut EmitterCore<V, E>,
        ctx: StepContext<'_, V>,
        capacity: u32,
        budget: Option<&mut VfxBudget>,
    );
}

/// Runs steps on the CPU, in place.
pub(crate) struct CpuRunner;

impl<V: SimVec, E: ParticleEvents> StepRunner<V, E> for CpuRunner {
    fn all_dead(&self, core: &EmitterCore<V, E>, _effect: &CompiledEffect) -> bool {
        !core.has_live_particles()
    }

    fn prepare(&mut self, core: &mut EmitterCore<V, E>, effect: &CompiledEffect, capacity: u32) {
        // Grows in place, live particles kept; a lower cap drains instead.
        core.particles.reserve_total(capacity);
        core.particles.apply_layout(&effect.layout);
    }

    fn step(
        &mut self,
        core: &mut EmitterCore<V, E>,
        ctx: StepContext<'_, V>,
        capacity: u32,
        budget: Option<&mut VfxBudget>,
    ) {
        step(core, ctx, capacity, budget);
    }
}

/// Advance one emitter by `dt` on the CPU.
///
/// A running emitter (not culled by its effect's off-screen policy) plans
/// its spawns from the lifecycle timeline, spawns, ages its particles, runs
/// the effect's ops in authored order, integrates motion with collision,
/// records trails and retires particles whose `age >= lifetime`. An emitter
/// whose emission ended finishes on its own at the first step after its last
/// particle (sub-emitters' included) died.
///
/// A queued seek runs first, whatever the frame time: its seconds in fixed
/// steps without events, leaving the emitter paused.
pub(crate) fn simulate_emitter<V: SimVec, E: ParticleEvents>(
    core: &mut EmitterCore<V, E>,
    effect: &CompiledEffect,
    inputs: StepInputs<'_, V>,
    overrides: &ParticleParameterOverrides,
    dt: f32,
) {
    drive_emitter(core, effect, inputs, overrides, dt, &mut CpuRunner);
}

/// Run one emitter's frame through `runner`: the start of playback (with its
/// prewarm), a queued seek, or the frame's own step. See
/// [`simulate_emitter`] for what a step does.
pub(crate) fn drive_emitter<V: SimVec, E: ParticleEvents, R: StepRunner<V, E>>(
    core: &mut EmitterCore<V, E>,
    effect: &CompiledEffect,
    mut inputs: StepInputs<'_, V>,
    overrides: &ParticleParameterOverrides,
    dt: f32,
    runner: &mut R,
) {
    core.sync_effect(effect, overrides);
    core.frame_simulated = false;
    core.death_events.clear();
    core.death_seeds.clear();
    core.collision_events.clear();
    core.collision_seeds.clear();
    core.births.clear();
    let seek = core.seek.take().filter(|_| core.playback.run != RunState::Stopped);
    let frozen = !should_simulate_while_culled(inputs.visible, &effect.culling);
    let dt = sanitize_dt(dt);
    if seek.is_none() && (core.playback.run != RunState::Running || frozen || dt <= 0.0) {
        // Track the transform anyway, so motion while paused, culled or on a
        // zero-length frame is not read as velocity on the next real step.
        core.transform = Some(inputs.transform);
        return;
    }

    if seek.is_none() && core.is_spent() && runner.all_dead(core, effect) {
        // Emission ended and the last particle (sub-emitters' included) died
        // on an earlier step, whose events have been delivered: finished.
        core.finish();
        core.transform = Some(inputs.transform);
        return;
    }

    let capacity = inputs.capacity.min(MAX_PARTICLE_CAPACITY);
    runner.prepare(core, effect, capacity);

    let seed = fold_seed(inputs.seed);
    let previous = core.transform.unwrap_or(inputs.transform);
    core.transform = Some(inputs.transform);
    let frame = SimFrame {
        transform: inputs.transform,
        local: effect.lifecycle.local,
    };
    let lod_scale = match (&effect.lod, inputs.distance) {
        (Some(lod), Some(distance)) => lod_spawn_scale(distance, lod),
        _ => 1.0,
    };
    let mut ctx = StepContext {
        effect,
        frame,
        seed,
        dt: PREWARM_STEP,
        emitter_velocity: V::zero(),
        moved: 0.0,
        lod_scale,
        mesh: inputs.mesh,
        collision: None,
        capture: false,
    };

    if core.playback.start_pending
        && core.playback.begin(effect, seed, &core.parameters)
        && let Some(duration) = effect.lifecycle.duration
    {
        for step in fixed_steps(duration) {
            ctx.dt = step;
            runner.step(core, ctx, capacity, inputs.budget.as_deref_mut());
        }
    }

    if let Some(seconds) = seek {
        for step in fixed_steps(seconds) {
            ctx.dt = step;
            runner.step(core, ctx, capacity, inputs.budget.as_deref_mut());
        }
        core.playback.run = RunState::Paused;
        return;
    }

    let delta = inputs.transform.position + previous.position * -1.0;
    ctx.dt = dt;
    ctx.emitter_velocity = delta * (1.0 / dt);
    ctx.moved = delta.length();
    ctx.collision = inputs.collision.filter(|_| effect.queries_world());
    ctx.capture = true;
    core.frame_simulated = true;
    runner.step(core, ctx, capacity, inputs.budget.as_deref_mut());
    for event in &mut core.death_events {
        E::name_death(event, inputs.owner, V::DIMENSION);
    }
    for event in &mut core.collision_events {
        E::name_collision(event, inputs.owner, V::DIMENSION);
    }
}

/// One step of a running emitter.
fn step<V: SimVec, E: ParticleEvents>(
    core: &mut EmitterCore<V, E>,
    ctx: StepContext<'_, V>,
    capacity: u32,
    budget: Option<&mut VfxBudget>,
) {
    let effect = ctx.effect;
    let pending = std::mem::take(&mut core.pending_emit);
    let mut batches = std::mem::take(&mut core.batches);
    core.playback.plan(
        effect,
        PlanInputs {
            seed: ctx.seed,
            parameters: &core.parameters,
            dt: ctx.dt,
            lod_scale: ctx.lod_scale,
            moved: ctx.moved,
            pending,
        },
        &mut batches,
    );

    let live = core.particles.count();
    let mut room = capacity.min(core.particles.capacity()).saturating_sub(live);
    if let Some(budget) = budget.as_deref() {
        room = room.min(budget.frame_remaining());
    }
    for batch in &batches {
        let count = batch.count.min(room);
        spawn_batch(core, ctx, batch.x, count, None);
        room -= count;
    }
    core.batches = batches;
    if !core.emit_requests.is_empty() {
        let requests = std::mem::take(&mut core.emit_requests);
        let x = core.playback.progress(effect);
        for request in &requests {
            let count = request.count.min(room);
            spawn_batch(core, ctx, x, count, Some(&request.params));
            room -= count;
        }
        core.emit_requests = requests;
        core.emit_requests.clear();
    }
    let added = core.particles.count() - live;
    if let Some(budget) = budget {
        budget.reserve(added);
    }

    if ctx.capture && effect.fires.birth {
        let start = live as usize;
        let born = core.particles.positions()[start..]
            .iter()
            .zip(&core.particles.velocities()[start..])
            .zip(&core.particles.seeds()[start..]);
        for ((position, velocity), seed) in born {
            core.births.push(TriggerPoint {
                position: ctx.frame.point_to_world(*position),
                velocity: ctx.frame.vector_to_world(*velocity),
                seed: *seed,
            });
        }
    }

    for age in core.particles.ages_mut() {
        *age += ctx.dt;
    }
    let ops = OpContext {
        dt: ctx.dt,
        time: core.playback.time,
        frame: ctx.frame,
        emitter_velocity: ctx.emitter_velocity,
        eval: EvalContext {
            luts: &effect.luts,
            parameters: &core.parameters,
        },
    };
    run_ops(&mut core.particles, effect, &ops, &mut core.scratch);
    let capture_collisions = ctx.capture && (effect.events.collision || effect.fires.collision);
    let collisions = capture_collisions.then_some((&mut core.collision_events, &mut core.collision_seeds));
    integrate::<V, E>(
        &mut core.particles,
        &core.scratch.offset,
        &ops,
        ctx.collision.map(|provider| (provider, &effect.collision)),
        collisions,
    );
    if effect.layout.trail {
        core.particles.record_trail(ctx.dt, effect.trail_interval);
    }
    let capture_deaths = ctx.capture && (effect.events.death || effect.fires.death);
    let deaths = capture_deaths.then_some((&mut core.death_events, &mut core.death_seeds));
    kill_expired_in::<V, E>(&mut core.particles, ctx.frame, deaths);
}

/// Spawn `count` particles whose start values evaluate at emission-cycle
/// progress `x`, with `params` overriding what they set.
fn spawn_batch<V: SimVec, E: ParticleEvents>(
    core: &mut EmitterCore<V, E>,
    ctx: StepContext<'_, V>,
    x: f32,
    count: u32,
    params: Option<&EmitParamsOf<V>>,
) {
    let effect = ctx.effect;
    let eval = EvalContext {
        luts: &effect.luts,
        parameters: &core.parameters,
    };
    let frame = ctx.frame;
    for _ in 0..count {
        let index = core.playback.spawned;
        core.playback.spawned = index.wrapping_add(1);
        let random = ParticleRandom::new(particle_seed(ctx.seed, index));
        let (shape_position, direction) = effect.shape.sample::<V>(random, ctx.mesh);
        let speed = effect.initial.speed.eval(x, random, channel::SPEED, eval);
        let mut init = initial_values(effect, random, x, eval);
        if frame.local {
            // Particles that move with the emitter inherit nothing from it.
            init.position = shape_position;
            init.velocity = direction * finite(speed);
        } else {
            let mut inherit = 0.0;
            for (factor, channel) in &effect.ops.inherit_initial {
                inherit += factor.eval(0.0, random, *channel, eval);
            }
            init.position = frame.transform.point_to_world(shape_position);
            init.velocity =
                frame.transform.vector_to_world(direction) * finite(speed) + ctx.emitter_velocity * finite(inherit);
        }
        if let Some(params) = params {
            apply_emit_params(&mut init, params, frame, shape_position);
        }
        if core.particles.push_particle(init).is_none() {
            break;
        }
    }
}

/// Replace what `params` overrides in a new particle's start values. Its
/// world-space position and velocity are stored in the emitter's frame for a
/// local-space effect.
fn apply_emit_params<V: SimVec>(
    init: &mut ParticleInit<V>,
    params: &EmitParamsOf<V>,
    frame: SimFrame<V>,
    shape_position: V,
) {
    if let Some(position) = params.position {
        let mut position = frame.point_from_world(position);
        if params.apply_shape_to_position {
            position = position + frame.vector_from_emitter(shape_position);
        }
        init.position = position;
    }
    if let Some(velocity) = params.velocity {
        init.velocity = frame.vector_from_world(velocity);
    }
    if let Some(lifetime) = params.lifetime {
        init.lifetime = finite(lifetime).max(0.0);
    }
    if let Some(size) = params.size {
        init.size = finite(size);
    }
    if let Some(rotation) = params.rotation {
        init.rotation = V::finite_rotation(rotation);
    }
    if let Some(angular_velocity) = params.angular_velocity {
        init.angular_velocity = V::finite_spin(angular_velocity);
    }
    if let Some(color) = params.color {
        init.color = finite_vec4(color);
    }
    if let Some(custom_data) = params.custom_data {
        init.custom_data = finite_custom_data(custom_data);
    }
}

/// A particle's start values other than position and velocity.
pub(crate) fn initial_values<V: SimVec>(
    effect: &CompiledEffect,
    random: ParticleRandom,
    x: f32,
    eval: EvalContext<'_>,
) -> ParticleInit<V> {
    let initial = &effect.initial;
    let lifetime = initial.lifetime.eval(x, random, channel::LIFETIME, eval);
    ParticleInit {
        position: V::zero(),
        velocity: V::zero(),
        lifetime: if lifetime.is_finite() { lifetime.max(0.0) } else { 0.0 },
        seed: random.seed(),
        color: finite_vec4(initial.color.eval(x, random, channel::COLOR, eval)),
        size: finite(initial.size.eval(x, random, channel::SIZE, eval)),
        rotation: V::rotation_from_angle(finite(initial.rotation.eval(x, random, channel::ROTATION, eval))),
        angular_velocity: V::spin_from_rate(finite(initial.angular_velocity.eval(
            x,
            random,
            channel::ANGULAR_VELOCITY,
            eval,
        ))),
        custom_data: Vector4::ZERO,
    }
}

/// `value`, or `0` when it is not finite.
#[inline]
pub(crate) fn finite(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

fn finite_vec4(value: Vector4) -> Vector4 {
    if value.is_finite() { value } else { Vector4::ONE }
}

/// Custom data from untrusted input, or zeros when any component is not
/// finite.
pub(crate) fn finite_custom_data(value: Vector4) -> Vector4 {
    if value.is_finite() { value } else { Vector4::ZERO }
}
