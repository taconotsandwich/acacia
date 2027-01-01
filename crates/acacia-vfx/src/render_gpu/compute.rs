use acacia_core::engine::ToGlam;
use std::sync::Arc;

use acacia_app::{SortLayer, SortOrder};
use acacia_core::Entity;
use acacia_ecs::IncludeInactive;
use acacia_ecs::world::World;
use acacia_gpu::{GpuDevice, GpuError};
use acacia_shader::ShaderVariantCache;
use glam::{Mat4, Quat, Vec3};

use crate::buffer::{MAX_PARTICLE_CAPACITY, ParticleVec};
use crate::compiled::ops::Op;
use crate::compiled::{CompiledEffect, CompiledEffectCache};
use crate::emitter::runtime::{ParticleSystemComponent, ParticleSystemExt};
use crate::emitter::{ParticleBackend, ParticleSystemState};
use crate::events::ParticleDimension;
#[cfg(not(target_arch = "wasm32"))]
use crate::gpu::AliveSample;
use crate::gpu::{
    AdmissionDecision, BufferPool, GpuFramePlan, GpuProgram, GpuStep, ProgramRole, StorageCost, decide_admission,
    step_frame,
};
use crate::render::registry::vfx_view_camera;
use crate::render::resources::VfxRenderResources;
use crate::render::targets::VfxBillboardTarget;
use crate::render::view::{emitter_on_camera_layers, try_resolve_effect_ref};
use crate::space::SimVec;

use super::cpu::CpuStaging;
use super::encode::run_frames;
#[cfg(not(target_arch = "wasm32"))]
use super::readback::GpuReadbackOff;
use super::registry::{GpuExecutor, GpuExecutorRegistry, emitter_mut};
use super::slot::{ChildSlot, GpuEmitterSlot, PoolSlot, child_layout, events_bytes, storage_cost};
use super::state::{GpuDrawList, GpuParticleState, GpuParticlesUnavailable};

// ---------------------------------------------------------------------------
// The per-frame executor: collecting emitters and preparing their slots
// ---------------------------------------------------------------------------

/// A GPU emitter: its node and the GPU system (2D or 3D) it plays. A node
/// carrying both runs one slot for each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct GpuEmitterId {
    pub entity: Entity,
    pub dimension: ParticleDimension,
    pub instance: crate::gpu::GpuInstance,
    pub backend: ParticleBackend,
}

impl GpuEmitterId {
    fn sort_key(&self) -> (Entity, ParticleDimension, crate::gpu::GpuInstance, u8) {
        let backend = match self.backend {
            ParticleBackend::Cpu => 0,
            ParticleBackend::Gpu => 1,
        };
        (self.entity, self.dimension, self.instance, backend)
    }
}

impl Ord for GpuEmitterId {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.sort_key().cmp(&other.sort_key())
    }
}

impl PartialOrd for GpuEmitterId {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// The half of an emitter component the executor writes: it takes the
/// recorded plan, hands it back, and reports alive counts.
pub(super) trait GpuPlanExchange {
    fn take_plan(&mut self) -> GpuFramePlan;
    fn return_plan(&mut self, plan: GpuFramePlan);
    #[cfg(not(target_arch = "wasm32"))]
    fn record_sample(&mut self, sample: AliveSample);
    fn record_execution(&mut self, frame: u64, steps: &[f32], child_dt: f32);
}

/// One GPU emitter as this frame runs it.
pub(super) struct EmitterFrame {
    pub(super) id: GpuEmitterId,
    pub(super) plan: GpuFramePlan,
    pub(super) effect: Arc<CompiledEffect>,
    /// Each authored sub-emitter's compiled child (`None` while it loads).
    pub(super) children: Vec<Option<Arc<CompiledEffect>>>,
    /// The particle cap the emitter asks for.
    pub(super) requested: u32,
    pub(super) clear_generation: u32,
    /// The parameters the emitter's values read this frame.
    pub(super) parameters: Vec<acacia_core::Vector4>,
    /// The transform the emitter's last step ran with, in 3D (a 2D emitter
    /// sits on the z = 0 plane and turns about +Z).
    pub(super) position: Vec3,
    pub(super) rotation: Quat,
    /// Whether the emitter shows this frame (active, enabled, on a layer the
    /// particle camera renders).
    pub(super) drawn: bool,
    pub(super) sort_layer: SortLayer,
    pub(super) sort_order: SortOrder,
}

impl EmitterFrame {
    /// Whether the emitter's particles move in the z = 0 plane.
    pub(super) fn planar(&self) -> bool {
        self.id.dimension == ParticleDimension::D2
    }
}

/// A camera the frame sorts and collides against.
#[derive(Clone, Copy)]
pub(crate) struct FrameCamera {
    pub position: Vec3,
    pub view_projection: Mat4,
}

/// The camera each dimension's particles render for. 2D particles sort
/// against the 2D camera and never collide with the depth buffer, so only
/// its position matters.
#[derive(Clone, Copy, Default)]
pub(crate) struct FrameCameras {
    pub d3: Option<FrameCamera>,
    pub d2: Option<Vec3>,
}

impl FrameCameras {
    pub(crate) fn of(world: &World) -> Self {
        let d3 = vfx_view_camera(world, ParticleDimension::D3).and_then(|camera| {
            camera.depth_view_projection.map(|view_projection| FrameCamera {
                position: camera.position,
                view_projection,
            })
        });
        let d2 = vfx_view_camera(world, ParticleDimension::D2).map(|camera| camera.position);
        Self { d3, d2 }
    }

    /// The position `dimension`'s particles sort against.
    pub(super) fn sort_position(&self, dimension: ParticleDimension) -> Vec3 {
        match dimension {
            ParticleDimension::D2 => self.d2,
            ParticleDimension::D3 => self.d3.map(|camera| camera.position),
        }
        .unwrap_or(Vec3::ZERO)
    }

    /// The camera `dimension`'s depth collisions read: the 3D camera, whose
    /// depth the scene wrote; none for 2D particles.
    pub(super) fn depth(&self, dimension: ParticleDimension) -> Option<FrameCamera> {
        self.d3.filter(|_| dimension == ParticleDimension::D3)
    }
}

/// The texture-sheet grid of an effect's first texture-sheet op.
pub(super) fn compiled_sheet_grid(effect: &CompiledEffect) -> Option<(u32, u32)> {
    effect.ops.ops.iter().find_map(|op| match &op.op {
        Op::TextureSheet { grid, .. } => Some((grid.x.max(1) as u32, grid.y.max(1) as u32)),
        _ => None,
    })
}

/// Whether a render target or render resources exist to draw particles.
pub(super) fn has_vfx_render_target(world: &World) -> bool {
    world.get_resource::<VfxRenderResources>().is_some() || world.get_resource::<VfxBillboardTarget>().is_some()
}

/// Whether CPU emitters should be staged for GPU drawing this frame.
pub(super) fn should_collect_cpu(world: &World) -> bool {
    has_vfx_render_target(world) || world.get_resource::<GpuParticleState>().is_some()
}

/// Whether [`GpuParticleState`] must be initialized for this frame's emitters.
pub(super) fn needs_gpu_state(frames: &[EmitterFrame], has_render_target: bool, staging: &CpuStaging) -> bool {
    !frames.is_empty() || (has_render_target && staging.has_draws())
}

/// `PreRender`: run every GPU emitter's frame plan on the device and publish
/// the frame's GPU draws. See the [module docs](self).
pub(crate) fn prepare_gpu_particles_system(world: &mut World) {
    let mut draws = world.remove_resource::<GpuDrawList>().unwrap_or_default();
    draws.items.clear();
    if let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) {
        let mut staging = CpuStaging::default();
        let (mut frames, has_cpu_jobs) = collect_frames_and_cpu(world, &mut staging);
        let has_render_target = has_vfx_render_target(world);
        let need_state = needs_gpu_state(&frames, has_render_target, &staging);
        if let Some(mut state) = take_gpu_state(world, &gpu, need_state) {
            #[cfg(not(target_arch = "wasm32"))]
            {
                state.readback.off = world.get_resource::<GpuReadbackOff>().is_some();
                for (id, sample) in state.readback.drain() {
                    if let Some(emitter) = emitter_mut(world, id) {
                        emitter.record_sample(sample);
                    }
                }
            }
            if has_cpu_jobs || !state.cpu.slots.is_empty() || !frames.is_empty() || !state.slots.is_empty() {
                run_frames(world, &gpu, &mut state, &frames, &staging, &mut draws);
            }
            world.insert_resource(state);
        }
        for frame in frames.drain(..) {
            if let Some(emitter) = emitter_mut(world, frame.id) {
                emitter.return_plan(frame.plan);
            }
        }
    }
    world.insert_resource(draws);
}

/// The executor's state, built the first frame a GPU emitter needs it.
pub(crate) fn take_gpu_state(world: &mut World, gpu: &GpuDevice, needed: bool) -> Option<GpuParticleState> {
    if let Some(state) = world.remove_resource::<GpuParticleState>() {
        return Some(state);
    }
    if !needed || world.get_resource::<GpuParticlesUnavailable>().is_some() {
        return None;
    }
    let shaders = world
        .get_resource::<ShaderVariantCache>()
        .map(|cache| Arc::clone(cache.library()))?;
    match GpuParticleState::new(gpu, &shaders) {
        Ok(state) => Some(state),
        Err(error) if error.is_pipeline_not_ready() => None,
        Err(error) => {
            tracing::warn!(
                %error,
                "the GPU particle kernels are unavailable on this device; GPU particle emitters will not run"
            );
            world.insert_resource(GpuParticlesUnavailable);
            None
        }
    }
}

#[cfg(test)]
pub(super) fn collect_frames(world: &mut World) -> Vec<EmitterFrame> {
    let mut staging = CpuStaging::default();
    collect_frames_and_cpu(world, &mut staging).0
}

/// Every GPU system with something to run this frame and every non-stopped
/// CPU system whose particles draw on the device.
pub(super) fn collect_frames_and_cpu(world: &mut World, staging: &mut CpuStaging) -> (Vec<EmitterFrame>, bool) {
    staging.clear();
    let mut cache = world.remove_resource::<CompiledEffectCache>().unwrap_or_default();
    let mut frames = Vec::new();
    let collect_cpu = should_collect_cpu(world);
    if let Some(registry) = world.get_resource::<GpuExecutorRegistry>() {
        for entry in &registry.entries {
            (entry.collect)(world, &mut cache, entry, &mut frames);
            if collect_cpu {
                (entry.collect_cpu)(world, &mut cache, entry, staging);
            }
        }
    }
    world.insert_resource(cache);
    frames.sort_by_key(|frame| frame.id);
    for frame in &mut frames {
        if let Some(emitter) = emitter_mut(world, frame.id) {
            frame.plan = emitter.take_plan();
        }
    }
    let has_cpu = !staging.jobs.is_empty();
    (frames, has_cpu)
}

/// The frames of every `C` system with something to run.
pub(super) fn collect_dimension<C: ParticleSystemComponent>(
    world: &World,
    cache: &mut CompiledEffectCache,
    executor: &GpuExecutor,
    frames: &mut Vec<EmitterFrame>,
) {
    let mask = (executor.camera_mask)(world);
    world.query_each::<(Entity, &C), IncludeInactive, ()>(|(activity, (entity, emitter))| {
        let drawn = activity.is_active() && emitter_on_camera_layers(world, entity, mask);
        frames.extend(emitter_frame(world, cache, executor, entity, emitter, drawn));
    });
}

fn emitter_frame<C: ParticleSystemComponent>(
    world: &World,
    cache: &mut CompiledEffectCache,
    executor: &GpuExecutor,
    entity: Entity,
    emitter: &C,
    drawn: bool,
) -> Option<EmitterFrame> {
    if crate::emitter::system::state(emitter) == ParticleSystemState::Stopped {
        return None;
    }
    let effect_ref = emitter.effect_ref();
    let source = try_resolve_effect_ref(world, effect_ref)?;
    let effect = cache.get(effect_ref.id(), &source);
    let children = effect
        .sub_emitters
        .iter()
        .map(|desc| try_resolve_effect_ref(world, desc.effect).map(|child| cache.get(desc.effect.id(), &child)))
        .collect();
    let core = emitter.core();
    let (position, rotation) = match core.transform {
        Some(transform) => (
            transform.position.to_vec3(),
            <C::Vec as SimVec>::rotation_quat(transform.rotation),
        ),
        None => (executor.node_pose)(world, entity),
    };
    let parameters = if core.parameters.is_empty() {
        effect.default_parameters.clone()
    } else {
        core.parameters.clone()
    };
    Some(EmitterFrame {
        id: GpuEmitterId {
            entity,
            dimension: executor.dimension,
            instance: core.gpu.instance,
            backend: ParticleBackend::Gpu,
        },
        plan: GpuFramePlan::default(),
        requested: emitter
            .capacity_for(effect.lifecycle.max_particles)
            .clamp(1, MAX_PARTICLE_CAPACITY),
        clear_generation: emitter.clear_generation(),
        parameters,
        position: position.to_glam(),
        rotation: rotation.to_glam(),
        drawn,
        sort_layer: emitter.sort_layer(),
        sort_order: emitter.sort_order(),
        effect,
        children,
    })
}

/// The capacity the memory budget grants an emitter asking for `requested`
/// particles that cost `cost`, the `held` bytes it already occupies counted
/// as free. Reclaims the warm pool when that is what makes it fit; `None`
/// when not even one particle fits.
pub(super) fn grant(
    state: &mut GpuParticleState,
    requested: u32,
    cost: StorageCost,
    budget_bytes: u64,
    held: u64,
) -> Option<u32> {
    let mut budget = state.budget_state(budget_bytes);
    budget.used_bytes = budget.used_bytes.saturating_sub(held);
    match decide_admission(budget, requested, cost) {
        AdmissionDecision::Admit { max_particles } => Some(max_particles),
        AdmissionDecision::ReclaimThenAdmit { max_particles }
        | AdmissionDecision::ReclaimAndReduce { max_particles } => {
            state.pool.drain_warm();
            Some(max_particles)
        }
        AdmissionDecision::Reject => None,
    }
}

/// Admit a new emitter under the memory budget: reclaim the warm pool and
/// reduce the capacity when needed, or leave it inactive (warning once).
pub(super) fn admit(
    gpu: &GpuDevice,
    state: &mut GpuParticleState,
    frame: &EmitterFrame,
    budget_bytes: u64,
) -> Result<Option<GpuEmitterSlot>, GpuError> {
    let cost = storage_cost(&frame.effect, &frame.children);
    let Some(granted) = grant(state, frame.requested, cost, budget_bytes, 0) else {
        if state.rejected.insert(frame.id) {
            tracing::warn!(
                entity = ?frame.id.entity,
                budget_bytes,
                "GPU particle emitter does not fit the GPU memory budget; it stays inactive until memory frees up"
            );
        }
        return Ok(None);
    };
    if granted < frame.requested && !state.rejected.contains(&frame.id) {
        tracing::warn!(
            entity = ?frame.id.entity,
            requested = frame.requested,
            granted,
            "GPU particle emitter runs with fewer particles to fit the GPU memory budget"
        );
    }
    state.rejected.remove(&frame.id);
    let mut slot = GpuEmitterSlot::new(
        gpu,
        &mut state.pool,
        &frame.effect,
        frame.requested,
        granted,
        cost.bytes(granted),
    )?;
    slot.clear_generation = frame.clear_generation;
    Ok(Some(slot))
}

/// Match a slot's sub-emitter pools to the effect's resolved children:
/// keep the pools whose shape still fits, (re)create the others, release
/// the ones whose child went away. A child whose program does not fit the
/// kernels gets no pool.
pub(super) fn sync_children(
    gpu: &GpuDevice,
    pool: &mut BufferPool,
    slot: &mut GpuEmitterSlot,
    children: &[Option<Arc<CompiledEffect>>],
    planar: bool,
) -> Result<(), GpuError> {
    let wanted = if slot.events_capacity == 0 { 0 } else { children.len() };
    while slot.children.len() > wanted {
        if let Some(Some(child)) = slot.children.pop() {
            child.slot.pool.release(pool);
        }
    }
    slot.children.resize_with(wanted, || None);
    for (entry, child) in slot.children.iter_mut().zip(children) {
        let keep = match (entry.as_ref(), child) {
            (Some(existing), Some(child)) => existing.slot.layout() == child_layout(child),
            _ => false,
        };
        if keep {
            continue;
        }
        if let Some(old) = entry.take() {
            old.slot.pool.release(pool);
        }
        let Some(child) = child else {
            continue;
        };
        let role = ProgramRole { child: true, planar };
        let Ok(program) = GpuProgram::encode(child, &child.default_parameters, 0, role) else {
            continue;
        };
        let mut slot = PoolSlot::new(gpu, pool, child_layout(child), Arc::clone(child))?;
        slot.program.update(gpu, &program, child)?;
        *entry = Some(ChildSlot { slot });
    }
    slot.bytes = slot.main.layout().bytes()
        + events_bytes(slot.events_capacity)
        + slot
            .children
            .iter()
            .flatten()
            .map(|child| child.slot.layout().bytes())
            .sum::<u64>();
    Ok(())
}

/// Bring a sub-emitter pool's program up to date with its child effect
/// (a reloaded effect of the same shape keeps its pool).
pub(super) fn refresh_child(
    gpu: &GpuDevice,
    child: &mut ChildSlot,
    effect: &Arc<CompiledEffect>,
    planar: bool,
) -> Result<bool, GpuError> {
    if Arc::ptr_eq(&child.slot.effect, effect) {
        return Ok(true);
    }
    let role = ProgramRole { child: true, planar };
    let Ok(program) = GpuProgram::encode(effect, &effect.default_parameters, 0, role) else {
        return Ok(false);
    };
    child.slot.program.update(gpu, &program, effect)?;
    child.slot.effect = Arc::clone(effect);
    Ok(true)
}

/// The step uniform that empties a pool (`cs_clear`).
pub(super) fn clear_step(capacity: u32, index_count: u32) -> GpuStep {
    let mut step = GpuStep {
        spawn: [capacity, 0, 0, 0],
        misc: [0, 0, 0, index_count],
        ..GpuStep::default()
    };
    step_frame(&mut step, Vec3::ZERO, Quat::IDENTITY, Vec3::ZERO);
    step
}
