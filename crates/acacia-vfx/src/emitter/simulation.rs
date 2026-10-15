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
            /// Advance this emitter by `dt` seconds of frame time (scaled by
            /// [`simulation_speed`](Self::simulation_speed)) with the emitter
            /// at `position`, oriented by `rotation`.
            ///
            /// The standalone entry point, for driving an emitter outside the
            /// engine's simulate systems: full level of detail, always in
            /// view, no global budget, no collision, no mesh data (a
            /// `MeshSurface` shape spawns at the origin) and no sub-emitters.
            /// Events it reports name
            /// [`Entity::PLACEHOLDER`](acacia_core::Entity::PLACEHOLDER) as their
            /// emitter. Compiles `effect` on every call; the systems share one
            /// compiled form per asset.
            ///
            /// Does nothing unless the emitter runs on the CPU backend.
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
                    self.active_seed(),
                    self.capacity_for(compiled.lifecycle.max_particles),
                );
                self.simulate_compiled(&compiled, dt, inputs);
            }

            /// Advance this emitter by `dt` seconds of frame time against a
            /// compiled effect. Runs with this play's seed, whatever seed
            /// `inputs` carries.
            pub(crate) fn simulate_compiled(
                &mut self,
                effect: &CompiledEffect,
                dt: f32,
                mut inputs: StepInputs<'_, $vec>,
            ) {
                if self.effective_backend() == ParticleBackend::Gpu {
                    self.core.transform = Some(inputs.transform);
                    return;
                }
                let dt = self.scaled_dt(dt);
                inputs.seed = self.active_seed();
                simulate_emitter(&mut self.core, effect, inputs, &self.parameters, dt);
            }

            /// The death events of the most recent step (empty unless the
            /// effect publishes death events or releases a sub-emitter on
            /// death). Positions and velocities are in world space.
            pub fn death_events(&self) -> &[ParticleDeathEvent] {
                &self.core.death_events
            }

            /// Take the death events of the most recent step. The emitter
            /// keeps its buffer's capacity for the next step.
            // Test helpers; the tests drive one dimension.
            #[cfg(test)]
            #[allow(dead_code)]
            pub(crate) fn take_death_events(&mut self) -> Vec<ParticleDeathEvent> {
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
            // Test helpers; the tests drive one dimension.
            #[cfg(test)]
            #[allow(dead_code)]
            pub(crate) fn take_collision_events(&mut self) -> Vec<ParticleCollisionEvent> {
                self.core.collision_events.drain(..).collect()
            }

            pub(crate) fn drain_collision_events(
                &mut self,
            ) -> std::vec::Drain<'_, ParticleCollisionEvent> {
                self.core.collision_events.drain(..)
            }

            /// Advance a GPU emitter's timeline by `dt` seconds of frame time
            /// and return what the GPU spawn kernel should release this frame.
            ///
            /// The CPU owns the lifecycle and the spawn plan on both backends,
            /// so the counts match the CPU path for the same timeline. Returns
            /// `None` for an emitter that does not run on the GPU, is not
            /// running, is frozen by off-screen culling, or saw no time pass.
            ///
            /// Once emission ended, the emitter finishes when its longest
            /// possible particle lifetime has passed without a spawn. An effect
            /// whose lifetime a parameter decides keeps finishing until the
            /// GPU reports its alive count.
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
                let dt = sanitize_dt(self.scaled_dt(dt));
                let active_seed = self.active_seed();
                let seed = fold_seed(active_seed);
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
                if core.seek.take().is_some() {
                    tracing::warn!(
                        "ParticleSystem simulate() is not supported on the GPU backend yet; ignoring it"
                    );
                }
                core.resolve_parameters(effect, &self.parameters);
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
                let mut pending = std::mem::take(&mut core.pending_emit);
                if !core.emit_requests.is_empty() {
                    tracing::warn!(
                        "ParticleSystem emit_with overrides are not supported on the GPU backend yet; spawning the particles without them"
                    );
                    for request in core.emit_requests.drain(..) {
                        pending = pending.saturating_add(request.count);
                    }
                }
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
                if want > 0 || core.playback.emitting || core.playback.start_pending {
                    core.idle = 0.0;
                } else {
                    core.idle += dt;
                    if effect.max_lifetime.is_some_and(|longest| core.idle > longest) {
                        core.finish();
                    }
                }
                Some(GpuSpawnStep {
                    spawn_count: want,
                    world_pos: transform.position,
                    world_vel: delta * (1.0 / dt),
                    elapsed: core.playback.time,
                    elapsed_prev,
                    seed: active_seed,
                })
            }
        }
    };
}
