// ---------------------------------------------------------------------------
// Emitter simulation entry points (per particle system)
// ---------------------------------------------------------------------------

/// Generate the simulate half of a concrete particle system component.
///
/// Split from `define_emitter!` to keep each file under the source line cap;
/// the macros are invoked back-to-back per system in `runtime.rs`. The step
/// itself comes from the backend half (`define_emitter_cpu!` or
/// `define_emitter_gpu!`) as `step_backend`.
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
            /// A GPU system only records the step for the GPU executor,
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
                self.step_backend(effect, dt, inputs);
                self.core.resolved_effect = Some(self.effect.id());
            }

            /// Take on `effect` in a frame that does not simulate this system
            /// (inactive, disabled or without a transform): its parameters and
            /// simulation space become current, and `transform`, when the node
            /// has one, is tracked so that moving while not simulated is not
            /// read as emitter velocity on the next step.
            pub(crate) fn sync_unsimulated(
                &mut self,
                effect: &CompiledEffect,
                transform: Option<EmitterTransform<$vec>>,
            ) {
                self.core.sync_effect(effect, &self.parameters);
                self.core.frame_simulated = false;
                self.core.gpu.discard_plan();
                self.core.resolved_effect = Some(self.effect.id());
                if let Some(transform) = transform {
                    self.core.transform = Some(transform);
                }
            }

            pub(crate) fn drain_death_events(&mut self) -> std::vec::Drain<'_, ParticleDeathEvent> {
                self.core.death_events.drain(..)
            }

            pub(crate) fn drain_collision_events(
                &mut self,
            ) -> std::vec::Drain<'_, ParticleCollisionEvent> {
                self.core.collision_events.drain(..)
            }
        }
    };
}
