//! GPU frame plans: the CPU timeline's steps, recorded for the GPU executor.
//!
//! A GPU emitter runs the same lifecycle as a CPU one: the simulate system
//! drives it through [`drive_emitter`](crate::simulate::core::drive_emitter) with a
//! [`GpuRunner`], which plans each step's spawns exactly as the CPU step does
//! and records the step instead of running it. The GPU executor
//! (`render_gpu`) replays the recorded steps on the device in the same frame:
//! spawn, simulate, compact for every step, then the sub-emitters. Particle
//! seeds come from a device-side spawn counter, so the GPU backend releases
//! the same particles with the same values as the CPU backend.

use acacia_core::Vector4;
use acacia_core::engine::ToGlam;
use std::sync::Arc;

use glam::{Quat, Vec3};

use crate::budget::VfxBudget;
use crate::buffer::TrailTick;
use crate::compiled::CompiledEffect;
use crate::effect::SubEmitterEventDesc;
use crate::emitter::control::EmitParamsOf;
use crate::emitter::core::EmitterCore;
use crate::emitter::playback::PlanInputs;
use crate::events::kit::ParticleEvents;
use crate::simulate::core::{StepContext, StepRunner, finite_custom_data};
use crate::space::SimVec;

use super::program::{
    SPAWN_HAS_ANGULAR_VELOCITY, SPAWN_HAS_COLOR, SPAWN_HAS_CUSTOM_DATA, SPAWN_HAS_LIFETIME, SPAWN_HAS_POSITION,
    SPAWN_HAS_ROTATION, SPAWN_HAS_SIZE, SPAWN_HAS_VELOCITY, SPAWN_SHAPE_OFFSET, SpawnRecord,
};

/// One recorded step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct GpuStepPlan {
    pub dt: f32,
    /// Playback time after the step's plan (scrolls noise).
    pub time: f32,
    /// The step's spawn records, `records[first_record..][..record_count]`.
    pub first_record: u32,
    pub record_count: u32,
    /// Particles the step releases, before the device clamps the count to
    /// its free slots.
    pub spawn: u32,
    pub trail: Option<TrailTick>,
    /// Record sub-emitter trigger events (the frame's own step).
    pub capture: bool,
    /// World-space emitter velocity.
    pub emitter_velocity: Vec3,
}

/// One sub-emitter's release and step after the parent's steps.
#[derive(Debug, Clone)]
pub(crate) struct GpuChildStep {
    /// The entry's place in the parent effect's `sub_emitters`.
    pub index: usize,
    pub effect: Arc<CompiledEffect>,
    pub event: SubEmitterEventDesc,
    /// Children released per event.
    pub count: u32,
    /// Maximum total release admitted by the global budget this frame.
    pub spawn: u32,
    /// The entry's seed (`sub_emitter_seed`).
    pub seed: u32,
    pub dt: f32,
    /// The sub-emitter's clock after this step.
    pub time: f32,
    pub trail: Option<TrailTick>,
}

/// What the GPU executor runs for one emitter this frame.
#[derive(Debug, Clone, Default)]
pub(crate) struct GpuFramePlan {
    pub steps: Vec<GpuStepPlan>,
    pub records: Vec<SpawnRecord>,
    pub children: Vec<GpuChildStep>,
    pub position: Vec3,
    pub rotation: Quat,
    /// The 32-bit seed this play runs with.
    pub seed: u32,
    pub capacity: u32,
    /// The frame number the plan belongs to ([`GpuTracking::planned`]).
    pub frame: u64,
    /// The emitter's resolved parameters for the frame.
    pub parameters: Vec<Vector4>,
}

impl GpuFramePlan {
    /// Empty the plan, keeping its allocations.
    pub(crate) fn clear(&mut self) {
        self.steps.clear();
        self.records.clear();
        self.children.clear();
        self.parameters.clear();
    }

    /// Whether the executor has anything to run.
    pub(crate) fn is_empty(&self) -> bool {
        self.steps.is_empty() && self.children.is_empty()
    }
}

/// An alive-count readback: the device's live particles after a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AliveSample {
    pub clear_generation: u32,
    /// The plan frame whose work the counts include.
    pub frame: u64,
    /// The emitter's own particles.
    pub alive: u32,
    /// Every sub-emitter's particles.
    pub children: u32,
}

/// What the CPU knows about a GPU emitter's particles.
#[derive(Debug, Default)]
pub(crate) struct GpuTracking {
    pub instance: GpuInstance,
    pub main_admissions: super::admissions::Admissions,
    pub child_admissions: super::admissions::Admissions,
    /// Frames planned so far.
    pub planned: u64,
    /// Last plan successfully submitted to the device.
    pub executed: u64,
    /// The last frame whose plan could release particles.
    pub last_spawn: u64,
    /// The newest alive-count readback.
    pub sample: Option<AliveSample>,
    /// Seconds simulated since the trail history last shifted.
    pub trail_clock: f32,
    /// Seconds since the emitter last released particles.
    pub idle: f32,
    /// The longest any particle released since the last clear can live:
    /// the effect's lifetime with the parameters it was released with, or
    /// an `emit_with` lifetime.
    pub lifetime_bound: f32,
    /// The longest a sub-emitter particle released since the last clear can
    /// live (`0` without sub-emitters; a child still loading releases none).
    pub child_lifetime: f32,
    /// The plan the executor runs next.
    pub plan: GpuFramePlan,
}

/// Unique even when a component is replaced on the same living entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct GpuInstance(u64);

impl Default for GpuInstance {
    fn default() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(
            NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
                .expect("GPU particle instance IDs exhausted"),
        )
    }
}

impl Clone for GpuTracking {
    fn clone(&self) -> Self {
        // Device buffers and asynchronous results belong only to the original.
        Self::default()
    }
}

impl GpuTracking {
    pub(crate) fn discard_plan(&mut self) {
        if !self.plan.is_empty() {
            self.cancel_plan(self.plan.frame);
            self.plan.clear();
        }
    }

    pub(crate) fn cancel_plan(&mut self, frame: u64) {
        self.main_admissions.cancel(frame);
        self.child_admissions.cancel(frame);
    }

    /// Forget everything about the device's particles (they were cleared).
    pub(crate) fn clear(&mut self) {
        self.plan.clear();
        self.main_admissions.clear();
        self.child_admissions.clear();
        self.sample = None;
        self.trail_clock = 0.0;
        self.idle = 0.0;
        self.lifetime_bound = 0.0;
        self.child_lifetime = 0.0;
        self.last_spawn = self.planned;
    }

    /// Live particles as of the newest readback (sub-emitters' excluded).
    pub(crate) fn alive(&self) -> u32 {
        self.sample.map_or(0, |sample| sample.alive)
    }

    /// Whether every particle is known to have died: a readback taken after
    /// the last release counted none, or the longest any released particle
    /// and then its sub-emitters' particles can live has passed since the
    /// last release. Never early; without a readback (the web) it can be
    /// late by the difference between that bound and the real lifetimes.
    pub(crate) fn all_dead(&self) -> bool {
        if let Some(sample) = self.sample
            && sample.frame >= self.last_spawn
            && sample.alive == 0
            && sample.children == 0
        {
            return true;
        }
        self.idle > self.lifetime_bound + self.child_lifetime
    }
}

/// A lifetime as the spawn kernel stores it: non-finite becomes `0`, and it
/// is never negative.
fn device_lifetime(lifetime: f32) -> f32 {
    if lifetime.is_finite() { lifetime.max(0.0) } else { 0.0 }
}

/// Records steps for the GPU executor (either dimension; a 2D emitter's
/// vectors are recorded with `z = 0`).
pub(crate) struct GpuRunner<'a> {
    pub plan: &'a mut GpuFramePlan,
    /// Whether any step this frame could release particles.
    pub released: bool,
}

fn emit_record<V: SimVec>(first: u32, count: u32, x: f32, params: Option<&EmitParamsOf<V>>) -> SpawnRecord {
    let mut record = SpawnRecord {
        head: [first, count, 0, 0],
        values: [x, 0.0, 0.0, 0.0],
        ..SpawnRecord::default()
    };
    let Some(params) = params else {
        return record;
    };
    let mut flags = 0;
    if let Some(position) = params.position {
        flags |= SPAWN_HAS_POSITION;
        if params.apply_shape_to_position {
            flags |= SPAWN_SHAPE_OFFSET;
        }
        record.position = position.to_vec3().to_glam().extend(0.0).to_array();
    }
    if let Some(velocity) = params.velocity {
        flags |= SPAWN_HAS_VELOCITY;
        record.velocity = velocity.to_vec3().to_glam().extend(0.0).to_array();
    }
    if let Some(lifetime) = params.lifetime {
        flags |= SPAWN_HAS_LIFETIME;
        record.values[1] = lifetime;
    }
    if let Some(size) = params.size {
        flags |= SPAWN_HAS_SIZE;
        record.values[2] = size;
    }
    if let Some(rotation) = params.rotation {
        flags |= SPAWN_HAS_ROTATION;
        record.rotation = V::rotation_lanes(V::finite_rotation(rotation));
    }
    if let Some(angular_velocity) = params.angular_velocity {
        flags |= SPAWN_HAS_ANGULAR_VELOCITY;
        let [x, y, z] = V::spin_lanes(V::finite_spin(angular_velocity));
        record.angular_velocity = [x, y, z, 0.0];
    }
    if let Some(color) = params.color {
        flags |= SPAWN_HAS_COLOR;
        record.color = color.to_array();
    }
    if let Some(custom_data) = params.custom_data {
        flags |= SPAWN_HAS_CUSTOM_DATA;
        record.custom_data = finite_custom_data(custom_data).to_array();
    }
    record.head[2] = flags;
    record
}

impl<V: SimVec, E: ParticleEvents> StepRunner<V, E> for GpuRunner<'_> {
    fn all_dead(&self, core: &EmitterCore<V, E>, _effect: &CompiledEffect) -> bool {
        core.gpu.all_dead()
    }

    fn prepare(&mut self, _core: &mut EmitterCore<V, E>, _effect: &CompiledEffect, capacity: u32) {
        self.plan.capacity = capacity;
    }

    fn step(
        &mut self,
        core: &mut EmitterCore<V, E>,
        ctx: StepContext<'_, V>,
        capacity: u32,
        budget: Option<&mut VfxBudget>,
    ) {
        let effect = ctx.effect;
        let pending = std::mem::take(&mut core.pending_emit);
        let mut batches = std::mem::take(&mut core.batches);
        core.playback.plan(
            effect,
            PlanInputs {
                seed: ctx.seed,
                parameters: &core.parameters,
                dt: ctx.dt,
                lod_scale: ctx.lod_scale,
                moved: ctx.moved,
                pending,
            },
            &mut batches,
        );
        let first_record = self.plan.records.len() as u32;
        let mut total = 0u32;
        for batch in batches.iter().filter(|batch| batch.count > 0) {
            self.plan
                .records
                .push(emit_record::<V>(total, batch.count, batch.x, None));
            total = total.saturating_add(batch.count);
        }
        core.batches = batches;
        // The effect's own lifetime, as the kernel draws it with this step's
        // parameters, bounds every particle without a lifetime override.
        let mut longest = device_lifetime(effect.initial.lifetime.max_abs_with(&effect.luts, &core.parameters));
        if !core.emit_requests.is_empty() {
            let x = core.playback.progress(effect);
            for request in core.emit_requests.drain(..).filter(|r| r.count > 0) {
                self.plan
                    .records
                    .push(emit_record(total, request.count, x, Some(&request.params)));
                total = total.saturating_add(request.count);
                if let Some(lifetime) = request.params.lifetime {
                    longest = longest.max(device_lifetime(lifetime));
                }
            }
        }
        let mut spawn = total.min(capacity);
        if let Some(budget) = budget {
            spawn = spawn.min(budget.frame_remaining());
            budget.reserve(spawn);
        }
        if spawn > 0 {
            core.gpu.lifetime_bound = core.gpu.lifetime_bound.max(longest);
            core.gpu.main_admissions.admit(core.gpu.planned, spawn, longest);
        }
        // Children are only released at this emitter's own particles'
        // events, so its releases bound theirs too.
        self.released |= spawn > 0;
        let trail = effect
            .layout
            .trail
            .then(|| TrailTick::advance(&mut core.gpu.trail_clock, ctx.dt, effect.trail_interval));
        self.plan.steps.push(GpuStepPlan {
            dt: ctx.dt,
            time: core.playback.time,
            first_record,
            record_count: self.plan.records.len() as u32 - first_record,
            spawn,
            trail,
            capture: ctx.capture,
            emitter_velocity: ctx.emitter_velocity.to_vec3().to_glam(),
        });
    }
}
