// ---------------------------------------------------------------------------
// The GPU backend half (per dimension)
// ---------------------------------------------------------------------------

/// Generate what only a GPU particle system has: the step and sub-emitter
/// release recorded for the GPU executor, and the plan exchange with it.
macro_rules! define_emitter_gpu {
    ($name:ident, $vec:ty) => {
        impl $name {
            /// Run this frame's timeline and record its steps for the GPU executor
            /// (see [`crate::gpu::GpuFramePlan`]).
            fn step_backend(
                &mut self,
                effect: &CompiledEffect,
                dt: f32,
                inputs: StepInputs<'_, $vec>,
            ) {
                // Any plan still here was never consumed by the executor.
                self.core.gpu.discard_plan();
                let mut plan = std::mem::take(&mut self.core.gpu.plan);
                self.core.gpu.planned += 1;
                plan.frame = self.core.gpu.planned;
                plan.position = crate::buffer::ParticleVec::to_vec3(inputs.transform.position);
                plan.rotation = <$vec as SimVec>::rotation_quat(inputs.transform.rotation);
                plan.seed = fold_seed(inputs.seed);
                let mut runner = GpuRunner {
                    plan: &mut plan,
                    released: false,
                };
                drive_emitter(
                    &mut self.core,
                    effect,
                    inputs,
                    &self.parameters,
                    dt,
                    &mut runner,
                );
                let released = runner.released;
                let core = &mut self.core;
                if !plan.steps.is_empty() {
                    plan.parameters.extend_from_slice(&core.parameters);
                    if released {
                        core.gpu.last_spawn = core.gpu.planned;
                    }
                    if released || !core.is_spent() {
                        core.gpu.idle = 0.0;
                    }
                }
                core.gpu.plan = plan;
            }

            /// Record each sub-emitter's release and step, which the executor runs
            /// after the parent's steps. Children follow the parent: a paused or
            /// stopped emitter neither releases nor advances them.
            fn release_children(
                &mut self,
                effect: &CompiledEffect,
                children: &[Option<Arc<CompiledEffect>>],
                dt: f32,
                mut budget: Option<&mut crate::budget::VfxBudget>,
            ) {
                let seed = fold_seed(self.active_seed());
                let dt = sanitize_dt(self.scaled_dt(dt));
                let core = &mut self.core;
                let running = core.playback.run == RunState::Running && dt > 0.0;
                let mut lifetime = 0.0f32;
                for (index, sub) in core.sub_emitters.iter_mut().enumerate() {
                    let child = children.get(index).and_then(Option::as_ref);
                    if let Some(child) = child {
                        // A child's program runs with its default parameters.
                        let longest = child
                            .initial
                            .lifetime
                            .max_abs_with(&child.luts, &child.default_parameters);
                        if longest.is_finite() {
                            lifetime = lifetime.max(longest);
                        }
                    }
                    let (Some(child), Some(desc)) = (child, effect.sub_emitters.get(index)) else {
                        continue;
                    };
                    sub.report_nested_chain(child);
                    if !running {
                        continue;
                    }
                    let time = sub.tick(dt);
                    let trail = child.layout.trail.then(|| {
                        TrailTick::advance(&mut sub.gpu_trail_clock, dt, child.trail_interval)
                    });
                    let events = match desc.event {
                        crate::effect::SubEmitterEventDesc::Birth => core
                            .gpu
                            .plan
                            .steps
                            .iter()
                            .filter(|step| step.capture)
                            .fold(0u32, |sum, step| sum.saturating_add(step.spawn)),
                        crate::effect::SubEmitterEventDesc::Death => {
                            core.gpu.main_admissions.count()
                        }
                        // Depth collisions are consumed a frame later, including
                        // collisions that killed their parent on the device.
                        crate::effect::SubEmitterEventDesc::Collision => MAX_PARTICLE_CAPACITY,
                    };
                    let wanted = events
                        .saturating_mul(desc.count)
                        .min(child.lifecycle.max_particles)
                        .min(MAX_PARTICLE_CAPACITY);
                    let spawn = budget
                        .as_deref_mut()
                        .map_or(wanted, |budget| budget.reserve(wanted));
                    let longest = child
                        .initial
                        .lifetime
                        .max_abs_with(&child.luts, &child.default_parameters);
                    core.gpu.child_admissions.admit(
                        core.gpu.planned,
                        spawn,
                        if longest.is_finite() {
                            longest.max(0.0)
                        } else {
                            0.0
                        },
                    );
                    core.gpu.plan.children.push(GpuChildStep {
                        index,
                        effect: Arc::clone(child),
                        event: desc.event,
                        count: desc.count,
                        spawn,
                        seed: sub_emitter_seed(seed, index),
                        dt,
                        time,
                        trail,
                    });
                }
                core.gpu.child_lifetime = core.gpu.child_lifetime.max(lifetime);
            }

            /// How many times this emitter has been cleared. The executor
            /// compares it with the generation its buffers last matched.
            pub(crate) fn clear_generation(&self) -> u32 {
                self.core.clear_generation
            }

            /// Take the plan the GPU executor runs this frame, leaving an empty one.
            pub(crate) fn take_gpu_plan(&mut self) -> GpuFramePlan {
                std::mem::take(&mut self.core.gpu.plan)
            }

            /// Hand a consumed plan back so its allocations are reused.
            pub(crate) fn return_gpu_plan(&mut self, mut plan: GpuFramePlan) {
                if plan.frame > self.core.gpu.executed {
                    self.core.gpu.cancel_plan(plan.frame);
                }
                if self.core.gpu.plan.is_empty() {
                    plan.clear();
                    self.core.gpu.plan = plan;
                }
            }

            /// Record an alive-count readback of this emitter's particles.
            #[cfg(not(target_arch = "wasm32"))]
            pub(crate) fn record_gpu_sample(&mut self, sample: AliveSample) {
                if sample.clear_generation != self.core.clear_generation {
                    return;
                }
                let newer = self
                    .core
                    .gpu
                    .sample
                    .is_none_or(|current| current.frame <= sample.frame);
                if newer {
                    self.core.gpu.main_admissions.reconcile(
                        sample.frame,
                        sample.alive,
                        self.core.gpu.lifetime_bound,
                    );
                    self.core.gpu.child_admissions.reconcile(
                        sample.frame,
                        sample.children,
                        self.core.gpu.child_lifetime,
                    );
                    self.core.gpu.sample = Some(sample);
                }
            }

            pub(crate) fn record_gpu_execution(
                &mut self,
                frame: u64,
                steps: &[f32],
                child_dt: f32,
            ) {
                self.core.gpu.executed = self.core.gpu.executed.max(frame);
                for &dt in steps {
                    self.core.gpu.main_admissions.advance(frame, dt);
                }
                self.core.gpu.child_admissions.advance(frame, child_dt);
                if self.core.is_spent() && frame > self.core.gpu.last_spawn {
                    let dt = steps.iter().sum::<f32>();
                    // Seeking can advance the parent while its children are
                    // paused. Completion must wait for both device clocks.
                    let dt = if self.core.gpu.child_lifetime > 0.0 {
                        dt.min(child_dt)
                    } else {
                        dt
                    };
                    self.core.gpu.idle += dt;
                }
            }
        }
    };
}
