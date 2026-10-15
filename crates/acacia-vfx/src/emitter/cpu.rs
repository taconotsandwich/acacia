// ---------------------------------------------------------------------------
// The CPU backend half (per dimension)
// ---------------------------------------------------------------------------

/// Generate what only a CPU particle system has: the step and sub-emitter
/// release that run in Rust, the events game code reads and particle access.
macro_rules! define_emitter_cpu {
    ($name:ident, $vec:ty) => {
        impl $name {
            /// Run one step on the CPU.
            fn step_backend(
                &mut self,
                effect: &CompiledEffect,
                dt: f32,
                inputs: StepInputs<'_, $vec>,
            ) {
                simulate_emitter(&mut self.core, effect, inputs, &self.parameters, dt);
            }

            /// Release and advance the sub-emitters on the CPU. Children
            /// follow the parent: a paused or stopped emitter neither
            /// releases nor advances them.
            fn release_children(
                &mut self,
                effect: &CompiledEffect,
                children: &[Option<Arc<CompiledEffect>>],
                dt: f32,
                mut budget: Option<&mut crate::budget::VfxBudget>,
            ) {
                let seed = fold_seed(self.active_seed());
                let dt = self.scaled_dt(dt);
                let core = &mut self.core;
                if core.playback.run != RunState::Running {
                    return;
                }
                let sources = TriggerSources {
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
                        advance(sub, child, dt);
                    }
                }
            }

            /// The death events of the most recent step (empty unless the
            /// effect publishes death events or releases a sub-emitter on
            /// death). Positions and velocities are in world space.
            pub fn death_events(&self) -> &[ParticleDeathEvent] {
                &self.core.death_events
            }

            /// Take the death events of the most recent step. The emitter
            /// keeps its buffer's capacity for the next step.
            // Test helpers; the tests drive one system.
            #[cfg(test)]
            #[allow(dead_code)]
            pub(crate) fn take_death_events(&mut self) -> Vec<ParticleDeathEvent> {
                self.core.death_events.drain(..).collect()
            }

            /// The collision events of the most recent step (empty unless the
            /// effect collides with the world and publishes collisions or
            /// releases a sub-emitter on collision).
            pub fn collision_events(&self) -> &[ParticleCollisionEvent] {
                &self.core.collision_events
            }

            /// Take the collision events of the most recent step. The emitter
            /// keeps its buffer's capacity for the next step.
            // Test helpers; the tests drive one system.
            #[cfg(test)]
            #[allow(dead_code)]
            pub(crate) fn take_collision_events(&mut self) -> Vec<ParticleCollisionEvent> {
                self.core.collision_events.drain(..).collect()
            }

            /// Append every live particle, in world space, to `out` after
            /// clearing it.
            pub fn read_particles(&self, out: &mut Vec<Particle<$vec>>) {
                out.clear();
                out.extend(self.core.live_particles());
            }

            /// The live particles, in world space, one at a time: what
            /// [`read_particles`](Self::read_particles) collects, with no
            /// buffer to fill.
            pub fn live_particles(&self) -> impl ExactSizeIterator<Item = Particle<$vec>> + '_ {
                self.core.live_particles()
            }

            /// Replace the live particles with `particles` (world space),
            /// keeping the first [`max_particles`](Self::max_particles) of
            /// them (the effect's cap when that is `0`), and none before the
            /// effect has loaded. The `i`-th particle written keeps the random
            /// seed of the `i`-th live one, so a read-modify-write that keeps
            /// the order keeps every survivor's per-particle random values;
            /// written colors, sizes and rotations become the particles' start
            /// values, which over-lifetime modifiers keep scaling. Returns how
            /// many were written.
            pub fn write_particles(&mut self, particles: &[Particle<$vec>]) -> u32 {
                self.write_particles_from(particles.iter().copied())
            }

            /// [`write_particles`](Self::write_particles) from an iterator,
            /// so the particles need not be collected first.
            pub fn write_particles_from<I>(&mut self, particles: I) -> u32
            where
                I: IntoIterator<Item = Particle<$vec>>,
                I::IntoIter: ExactSizeIterator,
            {
                let seed = fold_seed(self.active_seed());
                let capacity = self
                    .core
                    .effect_max
                    .filter(|_| self.core.resolved_effect == Some(self.effect.id()))
                    .map_or(0, |effect_max| self.capacity_for(effect_max));
                self.core.write_particles(particles, seed, capacity)
            }
        }
    };
}
