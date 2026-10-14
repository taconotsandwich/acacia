/// Upper bound (seconds) on a single simulation step's delta time.
///
/// `Time::delta_secs()` is not upper-bounded, so a hitch or a resumed window
/// can hand the simulation one enormous `dt`; clamping keeps a recovered
/// hitch to at most one second of catch-up.
pub(crate) const MAX_DELTA_SECS: f32 = 1.0;

/// The step prewarming simulates a cycle in.
const PREWARM_STEP: f32 = 1.0 / 30.0;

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
    /// The emitter's transform this frame.
    pub transform: EmitterTransform<V>,
    /// The emitter's authored seed.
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
    pub mesh: Option<&'a SurfaceSamples>,
    /// Swept collision queries, used when the effect collides with the world.
    pub collision: Option<&'a dyn CollisionProvider>,
}

impl<V: SimVec> StepInputs<'_, V> {
    /// Inputs for a standalone step: full detail, in view, no budget, no
    /// mesh, no collision.
    pub(crate) fn standalone(transform: EmitterTransform<V>, seed: u64, capacity: u32) -> Self {
        Self {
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
struct StepContext<'a, V: SimVec> {
    effect: &'a CompiledEffect,
    frame: SimFrame<V>,
    seed: u32,
    dt: f32,
    /// World-space emitter velocity.
    emitter_velocity: V,
    moved: f32,
    lod_scale: f32,
    mesh: Option<&'a SurfaceSamples>,
    collision: Option<&'a dyn CollisionProvider>,
    /// Whether this step reports events (prewarm steps do not).
    capture: bool,
}

/// Advance one emitter by `dt`.
///
/// A running emitter (not culled by its effect's off-screen policy) plans
/// its spawns from the lifecycle timeline, spawns, ages its particles, runs
/// the effect's ops in authored order, integrates motion with collision,
/// records trails and retires particles whose `age >= lifetime`. A
/// non-looping effect whose emission ended stops on its own at the first
/// step after its last particle (sub-emitters' included) died.
pub(crate) fn simulate_emitter<V: SimVec>(
    core: &mut EmitterCore<V>,
    effect: &CompiledEffect,
    mut inputs: StepInputs<'_, V>,
    dt: f32,
) {
    core.death_events.clear();
    core.collision_events.clear();
    core.births.clear();
    let frozen = !should_simulate_while_culled(inputs.visible, &effect.culling);
    let dt = sanitize_dt(dt);
    if core.playback.run != RunState::Running || frozen || dt <= 0.0 {
        // Track the transform anyway, so motion while paused, culled or on a
        // zero-length frame is not read as velocity on the next real step.
        core.transform = Some(inputs.transform);
        return;
    }

    if !core.playback.emitting
        && !core.playback.start_pending
        && core.pending_emit == 0
        && !core.has_live_particles()
    {
        // Emission ended and the last particle (sub-emitters' included) died
        // on an earlier step, whose events have been delivered: finished.
        core.playback.stop();
        core.transform = Some(inputs.transform);
        return;
    }

    let capacity = inputs.capacity.min(MAX_PARTICLE_CAPACITY);
    if core.particles.is_empty() && core.particles.capacity() < capacity {
        core.particles = ParticleBuffer::with_capacity(capacity);
    }
    core.particles.apply_layout(&effect.layout);
    if core.local != effect.lifecycle.local {
        // Stored positions are in the other space now; start over.
        core.particles.clear();
        core.local = effect.lifecycle.local;
    }
    core.parameters.clear();
    core.parameters
        .extend_from_slice(&effect.default_parameters);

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

    if core.playback.start_pending && core.playback.begin(effect, seed, &core.parameters) {
        if let Some(duration) = effect.lifecycle.duration {
            let steps = (duration / PREWARM_STEP).ceil().min(10_000.0) as u32;
            for _ in 0..steps {
                step(core, ctx, capacity, None);
            }
        }
    }

    let delta = inputs.transform.position + previous.position * -1.0;
    ctx.dt = dt;
    ctx.emitter_velocity = delta * (1.0 / dt);
    ctx.moved = delta.length();
    ctx.collision = inputs.collision.filter(|_| effect.queries_world());
    ctx.capture = true;
    step(core, ctx, capacity, inputs.budget.as_deref_mut());
}

/// One step of a running emitter.
fn step<V: SimVec>(
    core: &mut EmitterCore<V>,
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
        spawn_batch(core, ctx, batch.x, count);
        room -= count;
    }
    core.batches = batches;
    let added = core.particles.count() - live;
    if let Some(budget) = budget {
        budget.reserve(added);
    }

    if ctx.capture && effect.fires.birth {
        let start = live as usize;
        for (position, velocity) in core.particles.positions()[start..]
            .iter()
            .zip(&core.particles.velocities()[start..])
        {
            core.births.push(TriggerPoint {
                position: ctx.frame.point_to_world(*position),
                velocity: ctx.frame.vector_to_world(*velocity),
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
    let collisions = (ctx.capture && (effect.events.collision || effect.fires.collision))
        .then_some(&mut core.collision_events);
    integrate(
        &mut core.particles,
        &core.scratch.offset,
        &ops,
        ctx.collision.map(|provider| (provider, &effect.collision)),
        collisions,
    );
    if effect.layout.trail {
        core.particles.record_trail(ctx.dt, effect.trail_interval);
    }
    let deaths = (ctx.capture && (effect.events.death || effect.fires.death))
        .then_some(&mut core.death_events);
    kill_expired_in(&mut core.particles, ctx.frame, deaths);
}

/// Spawn `count` particles whose start values evaluate at emission-cycle
/// progress `x`.
fn spawn_batch<V: SimVec>(core: &mut EmitterCore<V>, ctx: StepContext<'_, V>, x: f32, count: u32) {
    let effect = ctx.effect;
    let eval = EvalContext {
        luts: &effect.luts,
        parameters: &core.parameters,
    };
    for _ in 0..count {
        let index = core.playback.spawned;
        core.playback.spawned = index.wrapping_add(1);
        let random = ParticleRandom::new(particle_seed(ctx.seed, index));
        let (position, direction) = V::sample_shape(&effect.shape, random, ctx.mesh);
        let speed = effect.initial.speed.eval(x, random, channel::SPEED, eval);
        let mut init = initial_values(effect, random, x, eval);
        if ctx.frame.local {
            // Particles that move with the emitter inherit nothing from it.
            init.position = position;
            init.velocity = direction * finite(speed);
        } else {
            let mut inherit = 0.0;
            for (factor, channel) in &effect.ops.inherit_initial {
                inherit += factor.eval(0.0, random, *channel, eval);
            }
            init.position = ctx.frame.transform.point_to_world(position);
            init.velocity = ctx.frame.transform.vector_to_world(direction) * finite(speed)
                + ctx.emitter_velocity * finite(inherit);
        }
        if core.particles.push_particle(init).is_none() {
            break;
        }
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
        lifetime: if lifetime.is_finite() {
            lifetime.max(0.0)
        } else {
            0.0
        },
        seed: random.seed(),
        color: finite_vec4(initial.color.eval(x, random, channel::COLOR, eval)),
        size: finite(initial.size.eval(x, random, channel::SIZE, eval)),
        rotation: finite(initial.rotation.eval(x, random, channel::ROTATION, eval)),
        angular_velocity: finite(initial.angular_velocity.eval(
            x,
            random,
            channel::ANGULAR_VELOCITY,
            eval,
        )),
    }
}

/// `value`, or `0` when it is not finite.
#[inline]
pub(crate) fn finite(value: f32) -> f32 {
    if value.is_finite() {
        value
    } else {
        0.0
    }
}

fn finite_vec4(value: Vec4) -> Vec4 {
    if value.is_finite() {
        value
    } else {
        Vec4::ONE
    }
}
