// ---------------------------------------------------------------------------
// Emitter component definitions
// ---------------------------------------------------------------------------

/// Generate a concrete, dimension-specific emitter component.
///
/// The 3D and 2D emitters are identical apart from the particle vector type, so
/// a macro keeps them in lockstep while still producing concrete (non-generic)
/// component types.
macro_rules! define_emitter {
    (
        $(#[$meta:meta])*
        $name:ident, $vec:ty, $doc_dim:literal,
        shadow = $shadow:ident = $shadow_str:literal,
        shape_method = $shape_method:ident,
        modifiers_method = $modifiers_method:ident,
        sampler = $sampler:path,
        mesh = $mesh:ty
    ) => {
        /// Authored (serde-visible) fields of the emitter, used purely as the
        /// `#[serde(from)]` source so deserialization runs through the same
        /// `auto_play` -> [`EmitterState`] initialization as every other
        /// constructor (the runtime `state` field is `#[serde(skip)]`, so a
        /// derived `Deserialize` would otherwise always reset it to `Playing`
        /// and ignore a deserialized `auto_play = false`).
        #[derive(serde::Deserialize)]
        struct $shadow {
            effect: AssetRef<ParticleEffect>,
            #[serde(default)]
            backend: ParticleBackend,
            #[serde(default)]
            seed: u64,
            #[serde(default)]
            max_particles: u32,
            #[serde(default = "default_true")]
            auto_play: bool,
        }

        impl From<$shadow> for $name {
            fn from(shadow: $shadow) -> Self {
                Self::from_authored(
                    shadow.effect,
                    shadow.backend,
                    shadow.seed,
                    shadow.max_particles,
                    shadow.auto_play,
                )
            }
        }

        $(#[$meta])*
        #[doc = concat!("A ", $doc_dim, " particle emitter component.")]
        #[derive(Debug, Clone, serde::Serialize, serde::Deserialize, acacia_ecs::Component)]
        // Deserialize routes through the authored-fields shadow so `auto_play`
        // initializes `state` (see `$shadow`). Serialize stays derived (it skips
        // the runtime fields), so the on-disk format is unchanged.
        #[serde(from = $shadow_str)]
        pub struct $name {
            /// Reference to the effect asset describing this emitter's behavior.
            ///
            /// Serializable id wrapper; resolve into a live
            /// [`Handle<ParticleEffect>`] via the asset system before reading
            /// effect data.
            pub effect: AssetRef<ParticleEffect>,
            /// CPU vs GPU simulation backend for this emitter.
            #[serde(default)]
            pub backend: ParticleBackend,
            /// Deterministic RNG seed; a given seed replays identically.
            #[serde(default)]
            pub seed: u64,
            /// Per-emitter cap on simultaneously live particles.
            #[serde(default)]
            pub max_particles: u32,
            /// Whether the emitter begins [`EmitterState::Playing`] on spawn.
            #[serde(default = "default_true")]
            pub auto_play: bool,

            /// Live particle storage (runtime-only).
            #[serde(skip)]
            particles: ParticleBuffer<$vec>,
            /// Fractional spawn accumulator (runtime-only).
            #[serde(skip)]
            accumulator: f32,
            /// Seconds the emitter has been playing (runtime-only).
            #[serde(skip)]
            elapsed: f32,
            /// Current playback state (runtime-only).
            #[serde(skip)]
            state: EmitterState,
            /// Particles queued by [`emit`](Self::emit) for the next simulate
            /// step to spawn (runtime-only). Drained to zero each step.
            #[serde(skip)]
            pending_emit: u32,
            /// Emitter world position recorded at the end of the previous
            /// simulate step (runtime-only). Used to derive the per-frame
            /// emitter velocity (`(pos - last_pos) / dt`) that drives
            /// inherited-velocity modifiers. `None` until the first step.
            #[serde(skip)]
            last_world_pos: Option<$vec>,
            /// Death events captured during the most recent simulate step
            /// (runtime-only). Populated only when the effect enables death
            /// events; drained by [`take_death_events`](Self::take_death_events)
            /// (the ECS system forwards them to an `EventWriter`).
            #[serde(skip)]
            death_events: Vec<crate::events::ParticleDeathEvent>,
            /// Collision events captured during the most recent simulate step
            /// (runtime-only). Populated only when the effect enables collision
            /// events or authors a `Collision` sub-emitter, and the simulate
            /// system has a collision provider; drained by
            /// [`take_collision_events`](Self::take_collision_events).
            #[serde(skip)]
            collision_events: Vec<crate::events::ParticleCollisionEvent>,
            /// Particles born during the most recent simulate step
            /// (runtime-only). Populated only when the effect authors a `Birth`
            /// sub-emitter; read by
            /// [`simulate_sub_emitters`](Self::simulate_sub_emitters).
            #[serde(skip)]
            births: Vec<crate::sub_emitter::TriggerPoint<$vec>>,
            /// Live particles released by each authored sub-emitter
            /// (runtime-only), kept one-to-one with the effect's
            /// `sub_emitters` list. Never serialized: like the particle buffer,
            /// this is simulation state, not authored data.
            #[serde(skip)]
            sub_emitters: Vec<crate::sub_emitter::SubEmitterState<$vec>>,
        }

        impl acacia_ecs::EnableableComponent for $name {}

        impl Default for $name {
            fn default() -> Self {
                Self::from_authored(
                    AssetRef::nil(),
                    ParticleBackend::Cpu,
                    0,
                    1000,
                    true,
                )
            }
        }

        impl $name {
            /// Build an emitter from its authored fields, deriving the initial
            /// playback [`state`](EmitterState) from `auto_play`
            /// (`true` -> [`Playing`](EmitterState::Playing),
            /// `false` -> [`Stopped`](EmitterState::Stopped)).
            ///
            /// This is the single construction chokepoint: `Default`, the serde
            /// `#[serde(from)]` path, and the FFI `into` conversion all funnel
            /// through here so `auto_play` can never be silently ignored. The
            /// runtime fields (particles, accumulator, elapsed, pending emit,
            /// death events) start empty.
            pub fn from_authored(
                effect: AssetRef<ParticleEffect>,
                backend: ParticleBackend,
                seed: u64,
                max_particles: u32,
                auto_play: bool,
            ) -> Self {
                Self {
                    effect,
                    backend,
                    seed,
                    max_particles,
                    auto_play,
                    particles: ParticleBuffer::default(),
                    accumulator: 0.0,
                    elapsed: 0.0,
                    state: EmitterState::from_auto_play(auto_play),
                    pending_emit: 0,
                    last_world_pos: None,
                    death_events: Vec::new(),
                    collision_events: Vec::new(),
                    births: Vec::new(),
                    sub_emitters: Vec::new(),
                }
            }

            /// Create an emitter referencing `effect`.
            ///
            /// The handle's [`AssetId`](acacia_core::AssetId) is recorded as the
            /// effect reference; the handle itself is not stored (it is
            /// runtime-only and re-resolved by the asset system). Other fields
            /// take their [`Default`] values.
            pub fn new(effect: Handle<ParticleEffect>) -> Self {
                Self {
                    effect: AssetRef::new(effect.id()),
                    ..Default::default()
                }
            }

            /// Create an emitter from a serializable [`AssetRef`] reference.
            pub fn from_ref(effect: AssetRef<ParticleEffect>) -> Self {
                Self {
                    effect,
                    ..Default::default()
                }
            }

            /// Transition to [`EmitterState::Playing`].
            pub fn play(&mut self) {
                self.state = EmitterState::Playing;
            }

            /// Transition to [`EmitterState::Paused`], retaining live particles.
            pub fn pause(&mut self) {
                self.state = EmitterState::Paused;
            }

            /// Transition to [`EmitterState::Stopped`] and clear all particles.
            pub fn stop(&mut self) {
                self.state = EmitterState::Stopped;
                self.clear();
            }

            /// Clear particles, reset playback time, and start playing again.
            pub fn restart(&mut self) {
                self.clear();
                self.elapsed = 0.0;
                self.state = EmitterState::Playing;
            }

            /// Whether the emitter is currently playing.
            pub fn is_playing(&self) -> bool {
                self.state == EmitterState::Playing
            }

            /// Whether the emitter is currently paused.
            pub fn is_paused(&self) -> bool {
                self.state == EmitterState::Paused
            }

            /// The current playback state.
            pub fn state(&self) -> EmitterState {
                self.state
            }

            /// Number of live particles.
            pub fn particle_count(&self) -> u32 {
                self.particles.count()
            }

            /// Read-only access to the particle buffer.
            pub fn particles(&self) -> &ParticleBuffer<$vec> {
                &self.particles
            }

            /// Mutable access to the particle buffer (for the simulate unit).
            pub fn particles_mut(&mut self) -> &mut ParticleBuffer<$vec> {
                &mut self.particles
            }

            /// Clear all live particles (including every sub-emitter's released
            /// particles) and reset the spawn accumulator.
            pub fn clear(&mut self) {
                self.particles.clear();
                self.accumulator = 0.0;
                self.pending_emit = 0;
                self.births.clear();
                for sub in &mut self.sub_emitters {
                    sub.clear();
                }
            }

            /// Queue `count` particles to be spawned on the next simulate step.
            ///
            /// This is the script-facing entry point (`emitter.Emit(n)`): the
            /// count is accumulated into a pending counter that the
            /// `ParticleSimulate` system drains, so emission uses the same shape
            /// sampling, speed/lifetime ranges, and seeded RNG as the continuous
            /// spawn rate. Queuing is skipped while [`EmitterState::Stopped`].
            ///
            /// Repeated calls in one frame add up. Nothing spawns here directly
            /// — the next simulate step does the work (and respects
            /// [`max_particles`](Self::max_particles)).
            pub fn emit(&mut self, count: u32) {
                if self.state == EmitterState::Stopped {
                    return;
                }
                self.pending_emit = self.pending_emit.saturating_add(count);
            }

            /// Number of particles queued by [`emit`](Self::emit) and not yet
            /// drained by a simulate step.
            pub fn pending_emit(&self) -> u32 {
                self.pending_emit
            }

            /// Seconds the emitter has been playing.
            pub fn elapsed(&self) -> f32 {
                self.elapsed
            }

            /// The fractional spawn accumulator carried between steps.
            pub fn accumulator(&self) -> f32 {
                self.accumulator
            }

            /// Advance this emitter's simulation by `dt`.
            ///
            /// Builds the dimension-specific shape sampler and runtime modifier
            /// list from `effect`, then forwards every runtime field to
            /// [`simulate_emitter`](crate::simulate::simulate_emitter). `rotate`
            /// maps a local-space vector into world space (it receives the
            /// emitter's world rotation from the ECS system; tests pass
            /// identity). `world_pos` is the emitter's world-space position this
            /// frame.
            ///
            /// This is the simple entry point: no camera distance (full LOD),
            /// always visible, and no global budget. Use
            /// [`simulate_step_with`](Self::simulate_step_with) to supply LOD
            /// distance, frustum visibility, and a shared
            /// [`VfxBudget`](crate::budget::VfxBudget).
            ///
            /// No-op unless the emitter is [`Playing`](EmitterState::Playing) on
            /// the [`Cpu`](ParticleBackend::Cpu) backend (the GPU path is a
            /// later unit).
            pub fn simulate_step<R>(
                &mut self,
                effect: &ParticleEffect,
                dt: f32,
                world_pos: $vec,
                rotate: R,
            )
            where
                R: Fn($vec) -> $vec,
            {
                self.simulate_step_with(effect, dt, world_pos, rotate, None, true, None, None);
            }

            /// Advance this emitter's simulation by `dt`, with LOD distance,
            /// frustum visibility, and an optional shared particle budget.
            ///
            /// - `distance`: camera-to-emitter distance for distance LOD
            ///   (`None` = full LOD).
            /// - `visible`: whether the emitter is in the view frustum; combined
            ///   with the effect's culling config to decide off-screen
            ///   simulation.
            /// - `budget`: the frame-scoped [`VfxBudget`](crate::budget::VfxBudget)
            ///   shared across emitters; spawns are clamped to its remaining
            ///   headroom (existing particles are never killed).
            ///
            /// Death events (when the effect enables them) are captured into the
            /// emitter's internal buffer; drain them with
            /// [`take_death_events`](Self::take_death_events).
            ///
            /// `mesh` supplies the precomputed
            /// [`MeshSampleData`](crate::shape::MeshSampleData) for a
            /// `MeshSurface` emitter, resolved + cached from the
            /// [`AssetServer`](acacia_loader::AssetServer) by the ECS simulate
            /// system (the same data the GPU prepare path resolves). It is `None`
            /// for non-mesh shapes, for the 2D emitter (no mesh-surface variant),
            /// and while the mesh is still loading — in which case `MeshSurface`
            /// takes the Point fallback, matching the GPU's no-triangles path.
            // The inputs (distance / visibility / budget / mesh) are each
            // independent simulation drivers; bundling them into a struct would
            // only move the boilerplate to call sites (mirrors the spawn.rs
            // `#[allow]`).
            #[allow(clippy::too_many_arguments)]
            pub fn simulate_step_with<R>(
                &mut self,
                effect: &ParticleEffect,
                dt: f32,
                world_pos: $vec,
                rotate: R,
                distance: Option<f32>,
                visible: bool,
                budget: Option<&mut crate::budget::VfxBudget>,
                mesh: Option<&$mesh>,
            )
            where
                R: Fn($vec) -> $vec,
            {
                self.simulate_step_with_collision(
                    effect,
                    dt,
                    world_pos,
                    rotate,
                    distance,
                    visible,
                    budget,
                    mesh,
                    None,
                );
            }

            /// Advance this emitter's simulation by `dt`, with optional event
            /// collision provider wiring.
            ///
            /// This is the ECS-facing entry point. It keeps the public
            /// [`simulate_step_with`](Self::simulate_step_with) signature
            /// stable for tests and direct callers while allowing the engine
            /// systems to feed physics-backed collision queries when the effect
            /// publishes
            /// [`EventConfig::collision`](crate::events::EventConfig::collision)
            /// events or enables the contact response
            /// ([`CollisionConfig::response`](crate::events::CollisionConfig::response)).
            #[allow(clippy::too_many_arguments)]
            pub fn simulate_step_with_collision<R>(
                &mut self,
                effect: &ParticleEffect,
                dt: f32,
                world_pos: $vec,
                rotate: R,
                distance: Option<f32>,
                visible: bool,
                budget: Option<&mut crate::budget::VfxBudget>,
                mesh: Option<&$mesh>,
                collision_provider: Option<&dyn crate::events::CollisionProvider>,
            )
            where
                R: Fn($vec) -> $vec,
            {
                let shape = effect.shape.$shape_method();
                let modifiers = effect.$modifiers_method();
                let sample = $sampler(shape, mesh);

                // Clear every step so these buffers describe the most recent
                // simulation only; keep collection opt-in to avoid hot-path work.
                self.death_events.clear();
                self.collision_events.clear();
                self.births.clear();
                // A sub-emitter needs the same capture its matching event
                // stream provides, whether or not the effect also publishes
                // that event to the rest of the engine.
                let fires = crate::sub_emitter::authored_events(&effect.sub_emitters);
                let want_death = effect.events.death || fires.death;
                let death_events = if want_death {
                    Some(&mut self.death_events)
                } else {
                    None
                };
                let want_collision =
                    (effect.events.collision || fires.collision) && collision_provider.is_some();
                let collision_events = if want_collision {
                    Some(&mut self.collision_events)
                } else {
                    None
                };
                let birth_points = if fires.birth {
                    Some(&mut self.births)
                } else {
                    None
                };

                let state = crate::simulate::SimulateState {
                    particles: &mut self.particles,
                    accumulator: &mut self.accumulator,
                    elapsed: &mut self.elapsed,
                    pending_emit: &mut self.pending_emit,
                    last_world_pos: &mut self.last_world_pos,
                    death_events,
                    collision_events,
                    birth_points,
                };
                let inputs = crate::simulate::EmitterInputs {
                    effect,
                    modifiers: &modifiers,
                    sample,
                    rotate,
                    max_particles: self.max_particles,
                    backend: self.backend,
                    state: self.state,
                    seed: self.seed,
                    world_pos,
                    distance,
                    visible,
                    budget,
                    collision_provider,
                };
                crate::simulate::simulate_emitter(state, inputs, dt);
            }

            /// Read the death events captured by the most recent simulate step
            /// (empty unless the effect enables death events).
            pub fn death_events(&self) -> &[crate::events::ParticleDeathEvent] {
                &self.death_events
            }

            /// Take (drain) the death events captured by the most recent
            /// simulate step, leaving the internal buffer empty.
            ///
            /// The ECS systems call this and forward the events into an
            /// [`EventWriter`](acacia_ecs::EventWriter); call it once per frame
            /// after simulation.
            pub fn take_death_events(&mut self) -> Vec<crate::events::ParticleDeathEvent> {
                self.death_events.drain(..).collect()
            }

            pub(crate) fn drain_death_events(
                &mut self,
            ) -> std::vec::Drain<'_, crate::events::ParticleDeathEvent> {
                self.death_events.drain(..)
            }

            /// Read the collision events captured by the most recent simulate
            /// step (empty unless the effect enables collision events and a
            /// provider reports hits).
            pub fn collision_events(&self) -> &[crate::events::ParticleCollisionEvent] {
                &self.collision_events
            }

            /// Take (drain) the collision events captured by the most recent
            /// simulate step, leaving the internal buffer empty.
            pub fn take_collision_events(&mut self) -> Vec<crate::events::ParticleCollisionEvent> {
                self.collision_events.drain(..).collect()
            }

            pub(crate) fn drain_collision_events(
                &mut self,
            ) -> std::vec::Drain<'_, crate::events::ParticleCollisionEvent> {
                self.collision_events.drain(..)
            }

            /// Advance the **GPU** emitter's CPU-side bookkeeping by `dt` and
            /// return how many particles the GPU spawn kernel should emit this
            /// frame.
            ///
            /// The CPU still owns spawn-count math, bursts, and emitter
            /// lifecycle on the GPU backend (spec §10); only the per-particle
            /// work runs on the GPU. This reuses the exact same accumulator and
            /// burst-window arithmetic as the CPU path
            /// ([`spawn::rate_spawn_count`](crate::spawn::rate_spawn_count) /
            /// [`spawn::burst_spawn_count`](crate::spawn::burst_spawn_count)), so
            /// both backends release identical counts for a given timeline.
            ///
            /// Advances `elapsed`, the rate `accumulator`, and drains
            /// `pending_emit`; returns [`None`] for a non-simulating emitter
            /// (not `Playing`, not `Gpu`, or frozen by off-screen culling). The
            /// returned count is clamped by distance LOD and the optional global
            /// [`budget`](crate::budget::VfxBudget) (existing GPU particles are
            /// never killed to make room), then the caller clamps it again to
            /// the GPU buffer's free slots.
            #[allow(clippy::too_many_arguments)]
            pub fn gpu_spawn_step(
                &mut self,
                effect: &ParticleEffect,
                dt: f32,
                world_pos: $vec,
                distance: Option<f32>,
                visible: bool,
                budget: Option<&mut crate::budget::VfxBudget>,
            ) -> Option<GpuSpawnStep<$vec>> {
                let frozen = !crate::budget::should_simulate_while_culled(
                    visible,
                    &effect.culling,
                );
                if self.backend != ParticleBackend::Gpu
                    || self.state != EmitterState::Playing
                    || frozen
                {
                    // Keep last position current so emitter velocity doesn't
                    // spike on resume (mirrors the CPU path).
                    self.last_world_pos = Some(world_pos);
                    return None;
                }

                // Sanitize dt exactly like the CPU sim (`simulate_emitter`):
                // `Time::delta_secs()` is neither finite-guaranteed nor
                // upper-bounded, so drop non-finite deltas to 0 and clamp the
                // rest to `[0, MAX_DELTA_SECS]`, then SKIP the whole step when
                // nothing advances. Skipping `dt <= 0.0` also makes the engine's
                // dt==0 first frame a no-op, so `elapsed_prev == 0.0` (the
                // burst-start signal) is true only on the first frame that
                // actually advances time — a `time:0` burst fires exactly once
                // across the dt==0 first frame + the following real frame (the
                // GPU analogue of the CPU `at_emission_start` fix; the CPU keys
                // off its empty buffer, which the CPU can't read for GPU slots).
                let dt = if dt.is_finite() {
                    dt.clamp(0.0, crate::simulate::MAX_DELTA_SECS)
                } else {
                    0.0
                };
                if dt <= 0.0 {
                    // No time passes: keep last_world_pos current (no velocity
                    // spike next real step) and emit nothing this frame.
                    self.last_world_pos = Some(world_pos);
                    return None;
                }

                let elapsed_prev = self.elapsed;
                self.elapsed += dt;
                let elapsed_now = self.elapsed;
                let include_burst_start = elapsed_prev == 0.0;

                let world_vel = match (self.last_world_pos, dt > 0.0) {
                    (Some(last), true) => {
                        (world_pos + last * -1.0) * (1.0 / dt)
                    }
                    _ => <$vec as crate::buffer::ParticleVec>::zero(),
                };
                self.last_world_pos = Some(world_pos);

                // Continuous rate (LOD-scaled) + bursts + drained scripted emits.
                let lod_scale = match (&effect.lod, distance) {
                    (Some(lod), Some(distance)) => {
                        crate::lod::lod_spawn_scale(distance, lod)
                    }
                    _ => 1.0,
                };
                let rate = crate::spawn::rate_spawn_count(
                    &mut self.accumulator,
                    effect.spawn_rate * lod_scale,
                    dt,
                );
                let bursts = crate::spawn::burst_spawn_count(
                    &effect.bursts,
                    elapsed_prev,
                    elapsed_now,
                    include_burst_start,
                );
                let pending = self.pending_emit;
                self.pending_emit = 0;

                let mut want = rate
                    .saturating_add(bursts)
                    .saturating_add(pending);

                // Global budget clamp (spawns only; never kills existing).
                if let Some(budget) = budget {
                    want = budget.reserve(want);
                }

                Some(GpuSpawnStep {
                    spawn_count: want,
                    world_pos,
                    world_vel,
                    elapsed: elapsed_now,
                    elapsed_prev,
                    seed: self.seed,
                })
            }
        }
    };
}
