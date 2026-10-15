// ---------------------------------------------------------------------------
// Sub-emitter release (per emitter dimension)
// ---------------------------------------------------------------------------

/// Generate the sub-emitter half of a concrete emitter component.
macro_rules! define_emitter_sub_emitters {
    ($name:ident, $vec:ty) => {
        impl $name {
            /// The runtime state of each authored sub-emitter, in authored
            /// order (empty until the first sub-emitter step).
            pub(crate) fn sub_emitter_states(&self) -> &[SubEmitterState<$vec>] {
                &self.core.sub_emitters
            }

            /// Total live particles across every sub-emitter (the parent's own
            /// [`particle_count`](Self::particle_count) excluded).
            pub fn sub_emitter_particle_count(&self) -> u32 {
                self.core
                    .sub_emitters
                    .iter()
                    .fold(0u32, |sum, sub| sum.saturating_add(sub.particles().count()))
            }

            /// Particles born during the most recent step, in world space
            /// (empty unless the effect releases a sub-emitter on birth).
            // Test helpers; the tests drive one dimension.
            #[cfg(test)]
            #[allow(dead_code)]
            pub(crate) fn birth_points(&self) -> &[TriggerPoint<$vec>] {
                &self.core.births
            }

            /// Release and advance this emitter's sub-emitters for one step.
            ///
            /// Call once per frame straight after the simulate step and before
            /// draining the death and collision events, which the release
            /// reads. `children[i]` is the compiled child of
            /// `effect.sub_emitters[i]` (`None` while it loads); a shorter
            /// slice leaves the remaining entries unresolved.
            pub(crate) fn simulate_sub_emitters(
                &mut self,
                effect: &CompiledEffect,
                children: &[Option<Arc<CompiledEffect>>],
                dt: f32,
            ) {
                let seed = fold_seed(self.active_seed());
                let dt = self.scaled_dt(dt);
                let core = &mut self.core;
                if effect.sub_emitters.is_empty() && core.sub_emitters.is_empty() {
                    return;
                }
                sync_states(&mut core.sub_emitters, &effect.sub_emitters);
                // Children follow the parent: a paused or stopped emitter
                // neither releases nor advances them, and the GPU backend never
                // releases on the CPU.
                let backend = if core.cpu_route {
                    ParticleBackend::Cpu
                } else {
                    self.backend
                };
                if backend == ParticleBackend::Gpu || core.playback.run != RunState::Running {
                    return;
                }
                let sources = TriggerSources {
                    births: &core.births,
                    deaths: &core.death_events,
                    collisions: &core.collision_events,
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
                    );
                }
                for (index, sub) in core.sub_emitters.iter_mut().enumerate() {
                    if let Some(Some(child)) = children.get(index) {
                        advance(sub, child, dt);
                    }
                }
            }
        }
    };
}
