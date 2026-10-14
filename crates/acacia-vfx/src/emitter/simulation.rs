// ---------------------------------------------------------------------------
// Emitter simulation entry points (per emitter dimension)
// ---------------------------------------------------------------------------

/// Generate the simulate/event half of a concrete emitter component.
///
/// Split from `define_emitter!` to keep each file under the source line cap;
/// the macros are invoked back-to-back per dimension in `runtime.rs`.
macro_rules! define_emitter_simulation {
    (
        $name:ident, $vec:ty,
        shape_method = $shape_method:ident,
        modifiers_method = $modifiers_method:ident,
        sampler = $sampler:path,
        mesh = $mesh:ty
    ) => {
        impl $name {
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
                // Read before the event buffers below borrow fields mutably.
                let max_particles = self.effective_capacity(effect);
                let backend = self.effective_backend();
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
                    max_particles,
                    backend,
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
                if self.effective_backend() != ParticleBackend::Gpu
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
