// ---------------------------------------------------------------------------
// Sub-emitter release (per particle system)
// ---------------------------------------------------------------------------

/// Generate the sub-emitter half of a concrete particle system component.
/// The release itself comes from the backend half as `release_children`.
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
                self.core.sub_live_count()
            }

            /// Particles born during the most recent step, in world space
            /// (empty unless the effect releases a sub-emitter on birth).
            // Test helpers; the tests drive one system.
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
                budget: Option<&mut crate::budget::VfxBudget>,
            ) {
                if effect.sub_emitters.is_empty() && self.core.sub_emitters.is_empty() {
                    return;
                }
                sync_states(&mut self.core.sub_emitters, &effect.sub_emitters);
                if !self.core.frame_simulated {
                    return;
                }
                self.release_children(effect, children, dt, budget);
            }
        }
    };
}
