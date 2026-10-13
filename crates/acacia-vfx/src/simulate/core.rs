/// Upper bound (seconds) on a single simulation step's delta time.
///
/// `Time::delta_secs()` is not upper-bounded, so a hitch, breakpoint, or a
/// paused-then-resumed window can hand the sim one enormous `dt`. Feeding that
/// straight in would age and teleport every particle by a full frame's worth of
/// motion at once. We clamp to 1 s — the same cap the previous prototype
/// (`ParticleSystem::update`) used — which keeps a recovered hitch to at most
/// one second of catch-up rather than an unbounded jump.
///
/// `pub(crate)` so the GPU spawn path (`ParticleSystem3D::gpu_spawn_step`) applies
/// the same finite-check + clamp + skip-on-`dt<=0` guard, keeping the GPU spawn
/// timeline identical to the CPU one (and making the first dt==0 frame a no-op so
/// a `time:0` burst fires exactly once).
pub(crate) const MAX_DELTA_SECS: f32 = 1.0;

/// All the runtime state a single emitter needs simulated for one step.
///
/// Grouping the `&mut` runtime fields into one struct keeps
/// [`simulate_emitter`]'s signature manageable and lets the per-emitter
/// `simulate_step` method hand its private fields over by reference.
pub struct SimulateState<'a, V: ParticleVec + Lerp> {
    /// Live particle storage (sized lazily on first run).
    pub particles: &'a mut ParticleBuffer<V>,
    /// Fractional spawn-rate accumulator, carried across steps.
    pub accumulator: &'a mut f32,
    /// Seconds the emitter has been playing (advanced by `dt` here).
    pub elapsed: &'a mut f32,
    /// Script-queued spawn count, drained to zero here.
    pub pending_emit: &'a mut u32,
    /// Emitter world position at the end of the previous step; updated here.
    pub last_world_pos: &'a mut Option<V>,
    /// Drain target for [`ParticleDeathEvent`]s captured this step.
    ///
    /// `Some` only when the effect's [`EventConfig::death`](crate::events::EventConfig::death)
    /// is set; the ECS system then forwards these into an
    /// [`EventWriter`](acacia_ecs::EventWriter). `None` (the common case) keeps
    /// the allocation-free kill path.
    pub death_events: Option<&'a mut Vec<ParticleDeathEvent>>,
    /// Drain target for [`ParticleCollisionEvent`]s captured this step.
    ///
    /// `Some` only when the caller wants the hits reported — the effect's
    /// [`EventConfig::collision`](crate::events::EventConfig::collision) is set
    /// or a `Collision` sub-emitter is authored — *and* the ECS system supplied
    /// a provider. `None` is the common case, and does not by itself disable
    /// the swept query: an effect that only wants
    /// [`CollisionConfig::response`](crate::events::CollisionConfig::response)
    /// still runs it and simply reports nothing.
    pub collision_events: Option<&'a mut Vec<ParticleCollisionEvent>>,
    /// Drain target for the particles spawned this step, in the form the
    /// sub-emitter release loop reads them
    /// ([`TriggerPoint`](crate::sub_emitter::TriggerPoint)).
    ///
    /// `Some` only when the effect authors a `Birth` sub-emitter. Captured
    /// straight after spawning — before aging, modifiers, and integration — so
    /// each point is the particle's birth position and birth velocity.
    pub birth_points: Option<&'a mut Vec<TriggerPoint<V>>>,
}

/// Per-emitter immutable inputs for one simulate step.
pub struct EmitterInputs<'a, V: ParticleVec + Lerp, S, R>
where
    S: FnMut(&mut Rng) -> (V, V),
    R: Fn(V) -> V,
{
    /// The resolved effect asset (spawn rate, ranges, bursts).
    pub effect: &'a ParticleEffect,
    /// The emitter's runtime modifier list for this dimension.
    pub modifiers: &'a [Modifier<V>],
    /// Shape sampler producing `(local_pos, dir)` pairs.
    pub sample: S,
    /// Rotate a local vector into world space (identity if no rotation).
    pub rotate: R,
    /// Per-emitter cap on simultaneously live particles.
    pub max_particles: u32,
    /// Simulation backend; `Gpu` short-circuits the CPU path.
    pub backend: ParticleBackend,
    /// Current playback state; only `Playing` simulates.
    pub state: EmitterState,
    /// Deterministic RNG seed.
    pub seed: u64,
    /// Emitter world position this frame.
    pub world_pos: V,
    /// Distance from the camera to the emitter, if known. Drives distance LOD
    /// when the effect has an [`lod`](ParticleEffect::lod) config; `None` means
    /// "no camera info" and is treated as full LOD (scale `1.0`).
    pub distance: Option<f32>,
    /// Whether the emitter is inside the view frustum this frame. Combined with
    /// the effect's [`culling`](ParticleEffect::culling) config to decide
    /// whether to advance simulation while off-screen. `true` means "in view or
    /// unknown" — with no camera to test against there is nothing to cull by.
    pub visible: bool,
    /// Frame-scoped global particle budget, if present. When `Some`, spawns are
    /// clamped so the combined live count across emitters never exceeds the
    /// budget; existing particles are never killed to make room.
    pub budget: Option<&'a mut VfxBudget>,
    /// Per-particle swept collision query provider, used only when the effect
    /// opts into collision events or into the contact response.
    pub collision_provider: Option<&'a dyn CollisionProvider>,
}

#[cfg(all(feature = "particles3d", feature = "physics-3d"))]
struct PhysicsCollisionProvider3D<'a> {
    world: &'a PhysicsWorld3D,
}

#[cfg(all(feature = "particles3d", feature = "physics-3d"))]
impl CollisionProvider for PhysicsCollisionProvider3D<'_> {
    fn raycast(&self, prev: Vec3, curr: Vec3, layers: u32) -> Option<ParticleCollisionEvent> {
        let delta = curr - prev;
        let max_distance = delta.length();
        if max_distance <= 1.0e-6 || !max_distance.is_finite() {
            return None;
        }
        let hit = self.world.raycast_query(
            prev,
            delta,
            max_distance,
            PhysicsQueryFilter3D {
                layer_mask: layers,
                trigger_mode: QueryTriggerMode3D::Collide,
                hit_backfaces: false,
                ignore_entity: None,
            },
        )?;
        Some(ParticleCollisionEvent {
            position: hit.point,
            normal: hit.normal,
            collided: Some(hit.entity),
        })
    }
}

#[cfg(all(feature = "particles2d", feature = "physics-2d"))]
struct PhysicsCollisionProvider2D<'a> {
    world: &'a PhysicsWorld2D,
}

#[cfg(all(feature = "particles2d", feature = "physics-2d"))]
impl CollisionProvider for PhysicsCollisionProvider2D<'_> {
    fn raycast(&self, prev: Vec3, curr: Vec3, layers: u32) -> Option<ParticleCollisionEvent> {
        let origin = prev.truncate();
        let delta = curr.truncate() - origin;
        let max_distance = delta.length();
        if max_distance <= 1.0e-6 || !max_distance.is_finite() {
            return None;
        }
        let hit = self.world.raycast(
            origin,
            delta / max_distance,
            max_distance,
            PhysicsQuery2D {
                layers: Some(layers),
                trigger_mode: QueryTriggerMode2D::Collide,
                ignore: None,
            },
        )?;
        Some(ParticleCollisionEvent {
            position: hit.point.extend(0.0),
            normal: hit.normal.extend(0.0),
            collided: Some(hit.entity),
        })
    }
}

/// Advance one emitter by `dt`, returning early for non-simulating emitters.
///
/// Steps (matching the module-level ordering):
/// 1. Skip unless `Playing` on the `Cpu` backend, and (when culled) unless the
///    effect's culling config keeps simulating off-screen.
/// 2. Ensure buffer capacity == `max_particles` (lazy first-run sizing).
/// 3. Advance `elapsed` and derive this frame's emitter velocity from the
///    world-position delta (`(pos - last_pos) / dt`), then record `last_pos`.
/// 4. Spawn: continuous rate (fractional accumulator) + scheduled bursts +
///    drained pending emits, scaled by distance LOD and clamped to the global
///    particle budget, then record the births for `Birth` sub-emitters.
/// 5. `age += dt` for all live particles.
/// 6. Apply each modifier in author order.
/// 7. `pos += vel * dt`, then (when the effect collides with the world) raycast
///    the swept segment, bounce the particle off any contact, and record the
///    hit for the event stream.
/// 8. Kill expired particles (capturing death events when enabled).
pub fn simulate_emitter<V, S, R>(
    state: SimulateState<'_, V>,
    mut inputs: EmitterInputs<'_, V, S, R>,
    dt: f32,
) where
    V: ParticleVec + Lerp,
    S: FnMut(&mut Rng) -> (V, V),
    R: Fn(V) -> V,
{
    // 1. Only CPU-backed, Playing emitters simulate here. The render compute path
    //    advances GPU-backed emitters; Paused/Stopped emitters retain their buffers untouched.
    //    Frustum-culled emitters also skip the step when the effect opts out of
    //    off-screen simulation (`simulate_off_screen = false`): elapsed is
    //    frozen and the buffer is left as-is until the emitter re-enters view.
    let frozen_by_culling = !should_simulate_while_culled(inputs.visible, &inputs.effect.culling);
    if inputs.backend == ParticleBackend::Gpu
        || inputs.state != EmitterState::Playing
        || frozen_by_culling
    {
        // Keep last_world_pos current so velocity doesn't spike when the
        // emitter resumes after a pause/teleport/cull.
        *state.last_world_pos = Some(inputs.world_pos);
        return;
    }

    // Sanitize the delta time before it drives any of the sim arithmetic
    // (`elapsed += dt`, emitter velocity `1/dt`, `age += dt`, `pos += vel*dt`).
    // `Time::delta_secs()` is neither finite-guaranteed nor upper-bounded, so a
    // non-finite delta would smear NaN through every particle and one huge
    // delta after a hitch would age/teleport them all at once. Drop non-finite
    // deltas to 0 and clamp the rest to `[0, MAX_DELTA_SECS]`; then skip the
    // whole step when nothing advances. This mirrors the previous prototype's
    // `dt = if delta.is_finite() { delta.clamp(0.0, 1.0) } else { 0.0 }` plus
    // its `dt <= 0.0` early return. Bug-1's t=0-burst start is keyed off the
    // (still-empty) buffer at the time origin, not off this step running, so
    // skipping zero/negative deltas here never suppresses the first burst: the
    // first delta that actually advances is still recognized as the start.
    let dt = if dt.is_finite() {
        dt.clamp(0.0, MAX_DELTA_SECS)
    } else {
        0.0
    };
    if dt <= 0.0 {
        // No time passes: keep last_world_pos current (no velocity spike on the
        // next real step) and leave the buffer/elapsed untouched.
        *state.last_world_pos = Some(inputs.world_pos);
        return;
    }

    // 2. Lazily size the buffer to max_particles. Only grows while empty so no
    //    live particle is ever discarded; a zero cap leaves it untouched.
    if inputs.max_particles > 0
        && state.particles.is_empty()
        && state.particles.capacity() < inputs.max_particles
    {
        *state.particles = ParticleBuffer::with_capacity(inputs.max_particles);
    }

    // 3. Advance time and derive emitter velocity from the world-pos delta.
    let elapsed_prev = *state.elapsed;
    // Whether this is the emitter's very first simulate step of its current
    // playback epoch — the one (and only one) step on which bursts scheduled at
    // `time == 0` must fire, by including the spawn window's lower bound so
    // `(0, dt]` becomes `[0, dt]`.
    //
    // This must be a *persistent property of the runtime state*, not
    // `elapsed_prev == 0.0` alone: the engine delivers `dt == 0.0` on the first
    // frame (`Time::delta_secs` starts at 0), so `elapsed` stays 0 across the
    // first two steps. Keying solely off `elapsed_prev == 0.0` would mark *both*
    // of those steps as the start and fire a one-shot `time: 0` burst twice
    // (2N particles). We instead derive "at the emission start" from state that
    // a real first step mutates: the buffer is still empty and we are at the
    // time origin. After the start step spawns the burst, the buffer is no
    // longer empty, so a following zero-dt step is correctly *not* treated as a
    // second start. Because `restart()`/`clear()` empty the buffer and reset
    // `elapsed` to 0, a restarted emitter re-fires its `time: 0` burst exactly
    // once, as intended.
    let at_emission_start = elapsed_prev == 0.0 && state.particles.is_empty();
    *state.elapsed += dt;
    let elapsed_now = *state.elapsed;
    let include_burst_start = at_emission_start;

    let world_vel = match (*state.last_world_pos, dt > 0.0) {
        (Some(last), true) => (inputs.world_pos + last * -1.0) * (1.0 / dt),
        // First frame (no history) or a zero dt: no measurable velocity.
        _ => V::zero(),
    };
    *state.last_world_pos = Some(inputs.world_pos);

    let mut rng = Rng::new(inputs.seed.wrapping_add(elapsed_to_stream(elapsed_prev)));

    let transform = SpawnTransform {
        world_pos: inputs.world_pos,
        world_vel,
        rotate: &inputs.rotate,
    };

    // 4. Spawn from all three sources. The sampler is borrowed per call.
    //
    // Distance LOD scales the continuous spawn rate before the accumulator, so
    // a Reduced-band emitter spawns `factor`x as many over time (bursts and
    // scripted emits keep their authored counts). With no LOD config or no
    // camera distance, the scale is 1.0.
    let lod_scale = match (&inputs.effect.lod, inputs.distance) {
        (Some(lod), Some(distance)) => lod_spawn_scale(distance, lod),
        _ => 1.0,
    };
    let effective_spawn_rate = inputs.effect.spawn_rate * lod_scale;

    // Global budget: clamp the effective cap so new spawns cannot push the
    // combined live count past the budget. The frame headroom
    // (`frame_remaining`) already has *every* simulatable emitter's existing
    // particles subtracted (done once, before any emitter spawns, by
    // `vfx_budget_begin_frame`), so spawns reserved here are the only thing that
    // can consume it — existing particles are never killed to make room. With no
    // budget resource, the per-emitter `max_particles` is the only cap.
    let live_now = state.particles.count();
    let effective_max = match inputs.budget.as_deref_mut() {
        Some(budget) => {
            let spawn_room = budget.frame_remaining();
            inputs
                .max_particles
                .min(live_now.saturating_add(spawn_room))
        }
        None => inputs.max_particles,
    };

    {
        let mut params = SpawnParams {
            speed_range: inputs.effect.speed_range,
            lifetime_range: inputs.effect.lifetime_range,
            sample: &mut inputs.sample,
            modifiers: inputs.modifiers,
        };
        spawn_rate(
            state.particles,
            state.accumulator,
            effective_spawn_rate,
            effective_max,
            dt,
            &mut params,
            &transform,
            &mut rng,
        );
    }
    {
        let mut params = SpawnParams {
            speed_range: inputs.effect.speed_range,
            lifetime_range: inputs.effect.lifetime_range,
            sample: &mut inputs.sample,
            modifiers: inputs.modifiers,
        };
        spawn_bursts(
            state.particles,
            &inputs.effect.bursts,
            effective_max,
            elapsed_prev,
            elapsed_now,
            include_burst_start,
            &mut params,
            &transform,
            &mut rng,
        );
    }
    if *state.pending_emit > 0 {
        let mut params = SpawnParams {
            speed_range: inputs.effect.speed_range,
            lifetime_range: inputs.effect.lifetime_range,
            sample: &mut inputs.sample,
            modifiers: inputs.modifiers,
        };
        spawn_pending(
            state.particles,
            *state.pending_emit,
            effective_max,
            &mut params,
            &transform,
            &mut rng,
        );
        *state.pending_emit = 0;
    }

    // Reserve the particles we actually added from the global budget so later
    // emitters in this frame see the reduced headroom. (Existing particles were
    // already accounted above.)
    if let Some(budget) = inputs.budget.as_deref_mut() {
        let added = state.particles.count().saturating_sub(live_now);
        budget.reserve(added);
    }

    // 4b. Record this step's births for `Birth` sub-emitters. Everything from
    //     `live_now` up is new: the spawn helpers only ever push (they never
    //     reorder), and the swap-remove kill pass runs at the very end of the
    //     step. Reading here — before aging, modifiers, and integration — gives
    //     each child the parent's true birth position and velocity.
    if let Some(births) = state.birth_points {
        let count = state.particles.count() as usize;
        for i in live_now as usize..count {
            births.push(TriggerPoint {
                position: state.particles.positions()[i],
                velocity: state.particles.velocities()[i],
            });
        }
    }

    // 5. Age every live particle.
    for age in state.particles.ages_mut() {
        *age += dt;
    }

    // 6. Apply modifiers in author order.
    let ctx = ModifierContext {
        delta_time: dt,
        elapsed: elapsed_now,
        emitter_position: inputs.world_pos,
        emitter_velocity: world_vel,
    };
    for modifier in inputs.modifiers {
        modifier.apply(state.particles, &ctx);
    }

    // 7. Integrate position with the post-modifier velocity (semi-implicit
    //    Euler, matching the modifier crate's gravity test expectations).
    //    When the effect collides with the world, raycast the swept segment
    //    from the previous to the current particle position; the single hit
    //    that query returns feeds both consumers below.
    let count = state.particles.count() as usize;
    let mut collision_events = state.collision_events;
    let collision = inputs.effect.collision;
    // Two independent opt-ins want the swept query, and each is enough on its
    // own. A `Some` capture target means the effect publishes collision events
    // or authors a `Collision` sub-emitter; `response` means it bounces its
    // particles off the world. An effect that asks for both is still queried
    // exactly once per particle per step.
    let collision_provider = if collision_events.is_some() || collision.response {
        inputs.collision_provider
    } else {
        None
    };
    for i in 0..count {
        let v = state.particles.velocities()[i];
        let prev = state.particles.positions()[i];
        let curr = prev + v * dt;
        state.particles.positions_mut()[i] = curr;
        let Some(provider) = collision_provider else {
            continue;
        };
        let Some(hit) = provider.raycast(prev.to_vec3(), curr.to_vec3(), collision.layers) else {
            continue;
        };
        // Response first: it overwrites the position this step just integrated,
        // and the event reports the contact either way.
        if collision.response {
            apply_collision_response(state.particles, i, &hit, &collision);
        }
        if let Some(out) = collision_events.as_deref_mut() {
            out.push(hit);
        }
    }

    // 7b. Record this step's positions for a ribbon-rendered effect. The
    //     history lives in the particle buffer (not a render-side table) so
    //     the kill pass's swap-remove carries each particle's own trail with
    //     it. `enable_trail` is idempotent and seeds from the current
    //     positions, so an effect switched to `Trail` mid-flight starts from a
    //     point rather than a streak out of the world origin.
    if inputs.effect.render_mode == RenderMode::Trail {
        state.particles.enable_trail();
        state.particles.record_trail();
    }

    // 8. Kill expired particles. When death events are enabled, capture each
    //    dying particle's final state before the swap-remove; otherwise use the
    //    allocation-free fast path.
    match state.death_events {
        Some(out) => {
            kill_expired_with_events(state.particles, out);
        }
        None => {
            kill_expired(state.particles);
        }
    }
}

/// Fold an `elapsed` time into an RNG stream offset.
///
/// Spawning re-seeds each step from `seed + f(elapsed_prev)` so a given seed +
/// timeline replays identically while successive frames still draw distinct
/// values. The mapping quantizes `elapsed` to a stable integer so it is robust
/// against tiny float jitter.
///
/// Resolution is **microseconds**, not milliseconds. Quantizing to whole
/// milliseconds collapsed every step within the same millisecond onto one
/// stream id, so two consecutive steps with a sub-millisecond delta (high frame
/// rates, or several sub-steps within a frame) re-seeded the identical RNG
/// stream and produced correlated spawn positions, directions, speeds, and
/// lifetimes (visible clumping). A microsecond resolution gives distinct stream
/// ids whenever `elapsed` differs by >= 1 microsecond while staying fully
/// deterministic — the same `elapsed` sequence always maps to the same ids, so
/// a fixed seed + fixed step/dt sequence still replays bit-for-bit.
///
/// `pub(crate)` so the GPU spawn path (`gpu::SimParams::from_effect`) folds the
/// *same* per-step offset into its spawn seed, keeping the CPU and GPU spawn RNG
/// decorrelated across frames in lockstep (a `time:0` burst handed to either
/// backend draws from the same stream id for `elapsed_prev`).
pub(crate) fn elapsed_to_stream(elapsed: f32) -> u64 {
    // Microseconds, clamped to non-negative, as a stable per-step stream id.
    (elapsed.max(0.0) * 1_000_000.0) as u64
}

// ---------------------------------------------------------------------------
// Per-dimension shape samplers (used by the emitter `simulate_step` method)
// ---------------------------------------------------------------------------

/// Build a `(local_pos, dir)` sampler for a concrete 3D shape.
///
/// `mesh` supplies the precomputed [`MeshSampleData`](crate::shape::MeshSampleData)
/// for an [`EmitterShape3D::MeshSurface`](crate::shape::EmitterShape3D::MeshSurface)
/// emitter — resolved + cached from the [`AssetServer`] by
/// [`particle_simulate_3d`] (the GPU prepare path resolves it the same way). When
/// the mesh is `None` (a non-mesh shape, or a mesh that has not finished loading),
/// `MeshSurface` falls back to point behavior (origin + random unit-sphere
/// direction), exactly like the GPU's `mesh_triangle_count == 0` path. The closure
/// borrows the mesh data, which outlives the single `simulate_emitter` call it is
/// consumed in, so it still has no borrow tie to the emitter itself.
#[cfg(feature = "particles3d")]
pub fn sample_shape_3d<'m>(
    shape: crate::shape::EmitterShape3D,
    mesh: Option<&'m crate::shape::MeshSampleData>,
) -> impl FnMut(&mut Rng) -> (Vec3, Vec3) + 'm {
    move |rng| shape.sample(rng, mesh)
}

/// Build a `(local_pos, dir)` sampler for a concrete 2D shape.
///
/// 2D shapes have no mesh-surface variant, so the `mesh` argument (kept for a
/// uniform sampler signature across dimensions in the emitter macro) is ignored.
pub fn sample_shape_2d<'m>(
    shape: crate::shape::EmitterShape2D,
    _mesh: Option<&'m ()>,
) -> impl FnMut(&mut Rng) -> (Vec2, Vec2) + 'm {
    move |rng| shape.sample(rng)
}
