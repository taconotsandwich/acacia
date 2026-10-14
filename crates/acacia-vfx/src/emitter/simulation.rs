// ---------------------------------------------------------------------------
// Emitter simulation entry points (per emitter dimension)
// ---------------------------------------------------------------------------

/// Generate the simulate/event half of a concrete emitter component.
///
/// Split from `define_emitter!` to keep each file under the source line cap;
/// the macros are invoked back-to-back per dimension in `runtime.rs`.
macro_rules! define_emitter_simulation {
    ($name:ident, $vec:ty, $rot:ty) => {
        impl $name {
            /// Advance this emitter by `dt` with the emitter at `position`,
            /// oriented by `rotation`.
            ///
            /// The standalone entry point: full level of detail, always in
            /// view, no global budget, no collision and no mesh data (a
            /// `MeshSurface` shape spawns at the origin). The engine's
            /// simulate systems supply all of those. Compiles `effect` on
            /// every call; the systems share one compiled form per asset.
            ///
            /// Does nothing unless the emitter is playing on the CPU backend.
            pub fn simulate_step(
                &mut self,
                effect: &ParticleEffect,
                dt: f32,
                position: $vec,
                rotation: $rot,
            ) {
                let compiled = CompiledEffect::compile(effect);
                let inputs = StepInputs::standalone(
                    EmitterTransform::new(position, rotation),
                    self.seed,
                    self.capacity_for(compiled.lifecycle.max_particles),
                );
                self.simulate_compiled(&compiled, dt, inputs);
            }

            /// Advance this emitter by `dt` against a compiled effect.
            pub(crate) fn simulate_compiled(
                &mut self,
                effect: &CompiledEffect,
                dt: f32,
                inputs: StepInputs<'_, $vec>,
            ) {
                if self.effective_backend() == ParticleBackend::Gpu {
                    self.core.transform = Some(inputs.transform);
                    return;
                }
                simulate_emitter(&mut self.core, effect, inputs, dt);
            }

            /// The death events of the most recent step (empty unless the
            /// effect publishes death events or releases a sub-emitter on
            /// death). Positions and velocities are in world space.
            pub fn death_events(&self) -> &[ParticleDeathEvent] {
                &self.core.death_events
            }

            /// Take the death events of the most recent step. The emitter
            /// keeps its buffer's capacity for the next step.
            pub fn take_death_events(&mut self) -> Vec<ParticleDeathEvent> {
                self.core.death_events.drain(..).collect()
            }

            pub(crate) fn drain_death_events(&mut self) -> std::vec::Drain<'_, ParticleDeathEvent> {
                self.core.death_events.drain(..)
            }

            /// The collision events of the most recent step (empty unless the
            /// effect collides with the world and publishes collisions or
            /// releases a sub-emitter on collision).
            pub fn collision_events(&self) -> &[ParticleCollisionEvent] {
                &self.core.collision_events
            }

            /// Take the collision events of the most recent step. The emitter
            /// keeps its buffer's capacity for the next step.
            pub fn take_collision_events(&mut self) -> Vec<ParticleCollisionEvent> {
                self.core.collision_events.drain(..).collect()
            }

            pub(crate) fn drain_collision_events(
                &mut self,
            ) -> std::vec::Drain<'_, ParticleCollisionEvent> {
                self.core.collision_events.drain(..)
            }

            /// Advance a GPU emitter's timeline by `dt` and return what the
            /// GPU spawn kernel should release this frame.
            ///
            /// The CPU owns the lifecycle and the spawn plan on both backends,
            /// so the counts match the CPU path for the same timeline. Returns
            /// `None` for an emitter that does not run on the GPU, is not
            /// playing, is frozen by off-screen culling, or saw no time pass.
            #[allow(dead_code, clippy::too_many_arguments)]
            pub(crate) fn gpu_spawn_step(
                &mut self,
                effect: &CompiledEffect,
                dt: f32,
                transform: EmitterTransform<$vec>,
                distance: Option<f32>,
                visible: bool,
                budget: Option<&mut VfxBudget>,
            ) -> Option<GpuSpawnStep<$vec>> {
                let frozen = !should_simulate_while_culled(visible, &effect.culling);
                let dt = sanitize_dt(dt);
                let core = &mut self.core;
                if self.backend != ParticleBackend::Gpu
                    || core.cpu_route
                    || core.playback.run != RunState::Running
                    || frozen
                    || dt <= 0.0
                {
                    core.transform = Some(transform);
                    return None;
                }
                let seed = fold_seed(self.seed);
                core.parameters.clear();
                core.parameters
                    .extend_from_slice(&effect.default_parameters);
                if core.playback.start_pending {
                    core.playback.begin(effect, seed, &core.parameters);
                }
                let previous = core.transform.unwrap_or(transform);
                core.transform = Some(transform);
                let delta = transform.position + previous.position * -1.0;
                let elapsed_prev = core.playback.time;
                let lod_scale = match (&effect.lod, distance) {
                    (Some(lod), Some(distance)) => lod_spawn_scale(distance, lod),
                    _ => 1.0,
                };
                let pending = std::mem::take(&mut core.pending_emit);
                core.playback.plan(
                    effect,
                    PlanInputs {
                        seed,
                        parameters: &core.parameters,
                        dt,
                        lod_scale,
                        moved: delta.length(),
                        pending,
                    },
                    &mut core.batches,
                );
                let mut want = core
                    .batches
                    .iter()
                    .fold(0u32, |sum, batch| sum.saturating_add(batch.count));
                if let Some(budget) = budget {
                    want = budget.reserve(want);
                }
                core.playback.spawned = core.playback.spawned.wrapping_add(want);
                Some(GpuSpawnStep {
                    spawn_count: want,
                    world_pos: transform.position,
                    world_vel: delta * (1.0 / dt),
                    elapsed: core.playback.time,
                    elapsed_prev,
                    seed: self.seed,
                })
            }
        }
    };
}
