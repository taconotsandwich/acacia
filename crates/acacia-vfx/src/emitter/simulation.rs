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
            /// A GPU emitter only records the step for the GPU executor,
            /// which runs it in the engine's render systems; standalone, its
            /// particles never simulate.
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
                let dt = self.scaled_dt(dt);
                inputs.seed = self.active_seed();
                if self.effective_backend() == ParticleBackend::Gpu {
                    self.plan_gpu_frame(effect, dt, inputs);
                    return;
                }
                self.core.leave_gpu();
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
        }
    };
}
