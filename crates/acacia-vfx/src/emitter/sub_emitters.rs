// ---------------------------------------------------------------------------
// Sub-emitter release (per emitter dimension)
// ---------------------------------------------------------------------------

/// Generate the sub-emitter half of a concrete emitter component.
///
/// Split from `define_emitter!` because releasing a child needs the dimension's
/// *shape sampler* and *basis rotation* — the same reason the simulate step
/// does — and because the emitter component definition is already a full file.
/// The two macros are invoked back-to-back per dimension in `runtime.rs`.
macro_rules! define_emitter_sub_emitters {
    (
        $name:ident, $vec:ty,
        shape_method = $shape_method:ident,
        modifiers_method = $modifiers_method:ident,
        sampler = $sampler:path,
        mesh = $mesh:ty,
        rotate_from_dir = $rotate_from_dir:path
    ) => {
        impl $name {
            /// The runtime state of each authored sub-emitter, in authored
            /// order (empty until the first
            /// [`simulate_sub_emitters`](Self::simulate_sub_emitters) call).
            pub fn sub_emitter_states(
                &self,
            ) -> &[crate::sub_emitter::SubEmitterState<$vec>] {
                &self.sub_emitters
            }

            /// Total live particles across every sub-emitter (the parent's own
            /// [`particle_count`](Self::particle_count) excluded).
            pub fn sub_emitter_particle_count(&self) -> u32 {
                self.sub_emitters
                    .iter()
                    .map(|sub| sub.particles().count())
                    .fold(0u32, |acc, count| acc.saturating_add(count))
            }

            /// Particles born during the most recent simulate step, as
            /// sub-emitter trigger points (empty unless the effect authors a
            /// `Birth` sub-emitter).
            pub fn birth_points(&self) -> &[crate::sub_emitter::TriggerPoint<$vec>] {
                &self.births
            }

            /// Release and advance this emitter's sub-emitters for one step.
            ///
            /// Call once per frame straight after the simulate step, before
            /// draining the death/collision event buffers — the release reads
            /// those buffers, and draining empties them.
            ///
            /// `children[i]` is the resolved effect for `effect.sub_emitters[i]`
            /// (`None` while it is still loading, or when its id is unknown —
            /// that entry simply releases nothing this step). A shorter slice
            /// leaves the remaining entries unresolved, so a caller that cannot
            /// resolve anything may pass `&[]`.
            ///
            /// Nothing here touches the authored effect documents: the child
            /// effect is read for its shape, ranges, and modifiers, and the
            /// released particles go into this emitter's own runtime state.
            pub fn simulate_sub_emitters(
                &mut self,
                effect: &ParticleEffect,
                children: &[Option<&ParticleEffect>],
                dt: f32,
            ) {
                if effect.sub_emitters.is_empty() && self.sub_emitters.is_empty() {
                    return;
                }
                crate::sub_emitter::sync_states(&mut self.sub_emitters, &effect.sub_emitters);
                // Children follow the parent's simulation: a paused or stopped
                // emitter neither releases nor advances them (a stopped one has
                // already had them cleared by `stop()`), and the GPU backend
                // never releases on the CPU at all.
                if self.effective_backend() != ParticleBackend::Gpu
                    && self.state == EmitterState::Playing
                {
                    let sources = crate::sub_emitter::TriggerSources {
                        births: &self.births,
                        deaths: &self.death_events,
                        collisions: &self.collision_events,
                    };
                    for (index, sub) in self.sub_emitters.iter_mut().enumerate() {
                        let Some(Some(child)) = children.get(index) else {
                            continue;
                        };
                        sub.report_nested_chain(child);
                        Self::release_sub_emitter(
                            sub,
                            child,
                            effect.sub_emitters[index].count,
                            &sources,
                            self.seed,
                            index,
                        );
                    }
                }
                for (index, sub) in self.sub_emitters.iter_mut().enumerate() {
                    let Some(Some(child)) = children.get(index) else {
                        continue;
                    };
                    let modifiers = child.$modifiers_method();
                    crate::sub_emitter::advance_sub_particles(sub, &modifiers, dt);
                    // Released particles render with the *child* effect's
                    // mode, so a ribbon child records its own history here —
                    // children advance through their own loop, not through
                    // `simulate_emitter`, which is where the parent records.
                    if child.render_mode == crate::effect::RenderMode::Trail {
                        let particles = sub.particles_mut();
                        particles.enable_trail();
                        particles.record_trail();
                    }
                }
            }

            /// Spawn `count` child particles at every firing of `sub`'s event.
            fn release_sub_emitter(
                sub: &mut crate::sub_emitter::SubEmitterState<$vec>,
                child: &ParticleEffect,
                count: u32,
                sources: &crate::sub_emitter::TriggerSources<'_, $vec>,
                seed: u64,
                index: usize,
            ) {
                let event = sub.event();
                let firings = sources.len(event);
                if firings == 0 || count == 0 {
                    return;
                }
                // Size the child buffer the same lazy way the parent's is: only
                // while empty, so no live child particle is ever discarded.
                let cap = child.max_particles;
                if cap > 0
                    && sub.particles().is_empty()
                    && sub.particles().capacity() < cap
                {
                    *sub.particles_mut() = ParticleBuffer::with_capacity(cap);
                }
                let shape = child.shape.$shape_method();
                let modifiers = child.$modifiers_method();
                // One sampler for every firing: the shape is not `Copy`, and
                // `&mut S` is itself `FnMut`, so each firing borrows it.
                let mut sample = $sampler(shape, None::<&$mesh>);
                let mut rng = crate::rng::Rng::new(
                    seed.wrapping_add(crate::simulate::elapsed_to_stream(sub.elapsed()))
                        .wrapping_add(index as u64),
                );
                for firing in 0..firings {
                    let Some(point) = sources.get(event, firing) else {
                        break;
                    };
                    // A child spawns from a transient particle, not a placed
                    // node: the firing particle's position is the origin and
                    // its direction is the basis. No mesh sampling data is
                    // resolved for a child, so a `MeshSurface` child takes the
                    // point fallback.
                    let transform = crate::spawn::SpawnTransform {
                        world_pos: point.position,
                        world_vel: point.velocity,
                        rotate: $rotate_from_dir(point.velocity),
                    };
                    let mut params = crate::spawn::SpawnParams {
                        speed_range: child.speed_range,
                        lifetime_range: child.lifetime_range,
                        sample: &mut sample,
                        modifiers: &modifiers,
                    };
                    crate::spawn::spawn_pending(
                        sub.particles_mut(),
                        count,
                        cap,
                        &mut params,
                        &transform,
                        &mut rng,
                    );
                }
            }
        }
    };
}
