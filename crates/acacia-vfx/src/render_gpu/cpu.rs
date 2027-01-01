// ---------------------------------------------------------------------------
// CPU-simulated particles on the GPU draw and sort path
// ---------------------------------------------------------------------------

use acacia_core::engine::ToGlam;
use std::collections::HashSet;
use std::sync::Arc;

use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetId, Entity, Quaternion, Vector3};
use acacia_ecs::IncludeInactive;
use acacia_ecs::world::World;
use acacia_gpu::{GpuDevice, GpuError};
use acacia_render::keyed_sort::KeyedSortLayout;
use glam::{Quat, Vec3, Vec4};

use crate::buffer::{MAX_PARTICLE_CAPACITY, ParticleBuffer, ParticleVec, TRAIL_SAMPLES};
use crate::compiled::{CompiledEffect, CompiledEffectCache};
use crate::effect::RenderMode;
use crate::emitter::runtime::{ParticleSystemComponent, ParticleSystemExt};
use crate::emitter::{ParticleBackend, ParticleSystemState};
use crate::events::ParticleDimension;
use crate::gpu::{BufferPool, GpuDrawEmitter, GpuParticle, GpuProgram, PoolLayout, sort_mode};
use crate::mesh_source::VfxMeshSource;
use crate::render::view::{emitter_on_camera_layers, try_resolve_effect_ref};
use crate::space::SimVec;

use super::compute::{FrameCameras, GpuEmitterId, compiled_sheet_grid};
use super::registry::GpuExecutor;
use super::schedule::push_sort;
use super::slot::{PoolSlot, UniformRing};
use super::state::{CpuRenderState, DrawMeshCache, GpuDrawItem, GpuDrawList, GpuDrawShape};

/// `PARTICLE_ALIVE` flag in `particle_common.wgsl`.
pub(crate) const PARTICLE_ALIVE: u32 = 1;

fn default_compiled_effect() -> Arc<CompiledEffect> {
    static DEFAULT: std::sync::OnceLock<Arc<CompiledEffect>> = std::sync::OnceLock::new();
    Arc::clone(DEFAULT.get_or_init(|| Arc::new(CompiledEffect::compile(&crate::effect::ParticleEffect::default()))))
}

/// Pack CPU-simulated live particles in storage order into GPU `Particle`
/// layout for `draw_gpu.wgsl` and `particle_sort.wgsl`.
pub(crate) fn pack_particles<V: ParticleVec>(particles: &ParticleBuffer<V>, out: &mut Vec<GpuParticle>) {
    out.clear();
    let count = particles.count() as usize;
    if count == 0 {
        return;
    }
    let positions = particles.positions();
    let velocities = particles.velocities();
    let ages = particles.ages();
    let lifetimes = particles.lifetimes();
    let seeds = particles.seeds();
    let start_colors = particles.start_colors();
    let start_sizes = particles.start_sizes();
    let start_rotations = particles.start_rotations();
    let colors = particles.colors();
    let sizes = particles.sizes();
    let rotations = particles.rotations();
    let angular_velocities = particles.angular_velocities();
    let custom_data = particles.custom_data();
    let frames = particles.frames();

    out.reserve(count);
    for i in 0..count {
        out.push(GpuParticle {
            position: positions[i].to_vec3().to_array(),
            age: ages[i],
            velocity: velocities[i].to_vec3().to_array(),
            lifetime: lifetimes[i],
            color: colors.map_or(start_colors[i], |c| c[i]).to_array(),
            start_color: start_colors[i].to_array(),
            size: sizes.map_or(start_sizes[i], |s| s[i]),
            start_size: start_sizes[i],
            rotation: V::rotation_lanes(rotations.map_or(start_rotations[i], |r| r[i])),
            start_rotation: V::rotation_lanes(start_rotations[i]),
            angular_velocity: V::spin_lanes(angular_velocities.map_or(V::Spin::default(), |a| a[i])),
            custom_data: custom_data.map_or(Vec4::ZERO, |d| d[i].to_glam()).to_array(),
            frame: frames.map_or(0.0, |f| f[i]),
            seed: seeds[i],
            flags: PARTICLE_ALIVE,
        });
    }
}

/// Pack CPU-simulated trail histories (`TRAIL_SAMPLES` per particle) into
/// `vec4<f32>` samples for `draw_gpu.wgsl`. Returns `false` if the buffer has
/// no trail array allocated.
pub(crate) fn pack_trails<V: ParticleVec>(particles: &ParticleBuffer<V>, out: &mut Vec<[f32; 4]>) -> bool {
    out.clear();
    let Some(trails) = particles.trails() else {
        return false;
    };
    out.reserve(trails.len() * TRAIL_SAMPLES);
    for samples in trails {
        for &sample in samples {
            out.push(sample.to_vec3().to_glam().extend(0.0).to_array());
        }
    }
    true
}

/// Device state and scratch buffers shared with `GpuParticleState` for CPU-simulated draws.
pub(crate) struct CpuDeviceState<'a> {
    pub pool: &'a mut BufferPool,
    pub ring: &'a mut UniformRing,
    pub cpu: &'a mut CpuRenderState,
    pub meshes: &'a mut DrawMeshCache,
}

/// Packed CPU particle buffer (either an emitter's own pool or a child
/// sub-emitter's) staged for device upload.
pub(crate) struct CpuBufferSpec {
    pub effect: Arc<CompiledEffect>,
    pub effect_id: AssetId,
    pub parameters: Vec<acacia_core::Vector4>,
    pub position: Vec3,
    pub rotation: Quat,
    pub local: bool,
    /// The emitter is 2D: its particles hold an angle, not a quaternion.
    pub planar: bool,
    pub particles: Vec<GpuParticle>,
    pub trails: Vec<[f32; 4]>,
    pub has_trails: bool,
}

/// One active CPU emitter collected during `PreRender`.
pub(crate) struct CpuEmitterJob {
    pub id: GpuEmitterId,
    pub emitter_position: Vec3,
    pub sort_layer: SortLayer,
    pub sort_order: SortOrder,
    pub main: Option<CpuBufferSpec>,
    pub children: Vec<(usize, CpuBufferSpec)>,
}

/// All active CPU emitters collected this frame before device upload.
#[derive(Default)]
pub(super) struct CpuStaging {
    pub jobs: Vec<CpuEmitterJob>,
}

impl CpuStaging {
    pub(super) fn clear(&mut self) {
        self.jobs.clear();
    }

    pub(super) fn has_draws(&self) -> bool {
        self.jobs
            .iter()
            .any(|job| job.main.is_some() || !job.children.is_empty())
    }
}

/// Cache of the last sort configuration executed on a CPU pool so unchanged
/// frames (`dt == 0` with a stationary camera and emitter) issue no writes or
/// sort dispatches.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct CpuSortState {
    mode: u32,
    camera: Vec3,
    emitter_position: [f32; 4],
    emitter_rotation: [f32; 4],
    count: u32,
}

/// Cached device slot and last-uploaded snapshot for one CPU particle pool.
pub(crate) struct CpuPoolUpload {
    pub pool: PoolSlot,
    particles: Vec<GpuParticle>,
    trails: Vec<[f32; 4]>,
    indirect: [u32; 5],
    pub initialized_alive: bool,
    pub last_sort: Option<CpuSortState>,
}

impl CpuPoolUpload {
    pub(crate) fn new(pool: PoolSlot) -> Self {
        Self {
            pool,
            particles: Vec::new(),
            trails: Vec::new(),
            indirect: [0; 5],
            initialized_alive: false,
            last_sort: None,
        }
    }

    pub(crate) fn matches(&self, count: u32, trail: bool, sorted: bool) -> bool {
        let layout = self.pool.layout();
        layout.capacity >= count && layout.trail == trail && layout.sorted == sorted
    }

    pub(crate) fn release(self, pool: &mut BufferPool) {
        self.pool.pool.release(pool);
    }
}

/// Device buffers cached for one CPU emitter's main pool and sub-emitters.
#[derive(Default)]
pub(crate) struct CpuEmitterSlot {
    pub main: Option<CpuPoolUpload>,
    pub children: Vec<Option<CpuPoolUpload>>,
}

impl CpuEmitterSlot {
    pub(crate) fn pool_mut(&mut self, sub: Option<usize>) -> Option<&mut CpuPoolUpload> {
        match sub {
            None => self.main.as_mut(),
            Some(index) => self.children.get_mut(index)?.as_mut(),
        }
    }

    pub(crate) fn release(self, pool: &mut BufferPool) {
        if let Some(main) = self.main {
            main.release(pool);
        }
        for child in self.children.into_iter().flatten() {
            child.release(pool);
        }
    }
}

/// One CPU sorted pool's keyed-sort uniform offsets in the frame ring.
pub(crate) struct CpuSortScript {
    pub id: GpuEmitterId,
    pub sub: Option<usize>,
    pub offsets: Vec<u32>,
}

/// Collect every non-stopped CPU emitter of dimension `C`.
pub(super) fn collect_cpu_dimension<C: ParticleSystemComponent>(
    world: &World,
    cache: &mut CompiledEffectCache,
    executor: &GpuExecutor,
    staging: &mut CpuStaging,
) {
    let mask = (executor.camera_mask)(world);
    world.query_each::<(Entity, &C), IncludeInactive, ()>(|(activity, (entity, emitter))| {
        if crate::emitter::system::state(emitter) == ParticleSystemState::Stopped {
            return;
        }
        let core = emitter.core();
        let id = GpuEmitterId {
            entity,
            dimension: executor.dimension,
            instance: core.gpu.instance,
            backend: ParticleBackend::Cpu,
        };
        let drawn = activity.is_active() && emitter_on_camera_layers(world, entity, mask);
        let planar = C::Vec::DIMENSION == ParticleDimension::D2;
        let (position, rotation) = if drawn {
            match core.transform {
                Some(transform) => (
                    transform.position.to_vec3(),
                    <C::Vec as SimVec>::rotation_quat(transform.rotation),
                ),
                None => (executor.node_pose)(world, entity),
            }
        } else {
            (Vector3::ZERO, Quaternion::IDENTITY)
        };
        let mut job = CpuEmitterJob {
            id,
            emitter_position: position.to_glam(),
            sort_layer: emitter.sort_layer(),
            sort_order: emitter.sort_order(),
            main: None,
            children: Vec::new(),
        };
        if drawn && core.particles.count() > 0 {
            let effect_ref = emitter.effect_ref();
            let effect_id = effect_ref.id();
            let effect = try_resolve_effect_ref(world, effect_ref)
                .map_or_else(default_compiled_effect, |source| cache.get(effect_id, &source));
            let parameters = if core.parameters.is_empty() {
                effect.default_parameters.clone()
            } else {
                core.parameters.clone()
            };
            let mut particles = Vec::new();
            pack_particles(&core.particles, &mut particles);
            let mut trails = Vec::new();
            let has_trails = effect.render.mode == RenderMode::Trail && pack_trails(&core.particles, &mut trails);
            job.main = Some(CpuBufferSpec {
                effect,
                effect_id,
                parameters,
                position: position.to_glam(),
                rotation: rotation.to_glam(),
                local: core.local,
                planar,
                particles,
                trails,
                has_trails,
            });
        }
        if drawn {
            for (index, sub) in emitter.sub_emitter_states().iter().enumerate() {
                if sub.particles().count() == 0 {
                    continue;
                }
                let effect_ref = sub.effect();
                let effect_id = effect_ref.id();
                let effect = try_resolve_effect_ref(world, effect_ref)
                    .map_or_else(default_compiled_effect, |source| cache.get(effect_id, &source));
                let mut particles = Vec::new();
                pack_particles(sub.particles(), &mut particles);
                let mut trails = Vec::new();
                let has_trails = effect.render.mode == RenderMode::Trail && pack_trails(sub.particles(), &mut trails);
                job.children.push((
                    index,
                    CpuBufferSpec {
                        parameters: effect.default_parameters.clone(),
                        effect,
                        effect_id,
                        position: Vec3::ZERO,
                        rotation: Quat::IDENTITY,
                        local: false,
                        planar,
                        particles,
                        trails,
                        has_trails,
                    },
                ));
            }
        }
        staging.jobs.push(job);
    });
}

pub(super) fn ensure_alive_scratch(scratch: &mut Vec<u32>, count: u32) -> &[u32] {
    let target = count as usize;
    let start = scratch.len() as u32;
    scratch.extend(start..count);
    &scratch[..target]
}

pub(super) fn cpu_shape_and_warn(
    cpu: &mut CpuRenderState,
    world: &World,
    effect: &CompiledEffect,
    effect_id: AssetId,
) -> GpuDrawShape {
    let shape = GpuDrawShape::of(effect, world.get_resource::<VfxMeshSource>().is_some());
    if effect.render.mode == RenderMode::Mesh
        && matches!(shape, GpuDrawShape::Billboard)
        && cpu.warned_meshless.insert(effect_id)
    {
        tracing::warn!(
            effect = %effect_id,
            "particle effect renders as Mesh but authors no mesh to instance; drawing billboards instead"
        );
    }
    shape
}

pub(crate) struct CpuFrameContext<'a> {
    pub world: &'a World,
    pub gpu: &'a GpuDevice,
    pub cameras: FrameCameras,
}

#[derive(Clone, Copy)]
pub(crate) struct CpuPoolTarget {
    pub id: GpuEmitterId,
    pub sub: Option<usize>,
    pub emitter_position: Vec3,
    pub sort_layer: SortLayer,
    pub sort_order: SortOrder,
}

pub(crate) struct CpuFrameOutputs<'a> {
    pub draws: &'a mut GpuDrawList,
    pub sorts: &'a mut Vec<CpuSortScript>,
}

pub(crate) fn prepare_cpu_pool(
    ctx: &CpuFrameContext<'_>,
    state: &mut CpuDeviceState<'_>,
    entry: &mut Option<CpuPoolUpload>,
    spec: &CpuBufferSpec,
    target: CpuPoolTarget,
    out: &mut CpuFrameOutputs<'_>,
) -> Result<(), GpuError> {
    let count = spec.particles.len() as u32;
    if count == 0 {
        return Ok(());
    }
    let shape = cpu_shape_and_warn(state.cpu, ctx.world, &spec.effect, spec.effect_id);
    if matches!(shape, GpuDrawShape::Trail) && !spec.has_trails {
        return Ok(());
    }
    let index_count = state.meshes.index_count(ctx.gpu, ctx.world, &spec.effect);
    let mode = sort_mode(spec.effect.render.sort);
    let wanted_trail = matches!(shape, GpuDrawShape::Trail);
    let wanted_sorted = mode.is_some();

    let keep = entry
        .as_ref()
        .is_some_and(|existing| existing.matches(count, wanted_trail, wanted_sorted));
    if !keep {
        if let Some(old) = entry.take() {
            old.release(state.pool);
        }
        let layout = PoolLayout {
            capacity: count.next_power_of_two().clamp(1, MAX_PARTICLE_CAPACITY),
            trail: wanted_trail,
            sorted: wanted_sorted,
        };
        let slot = PoolSlot::new_cpu(ctx.gpu, state.pool, layout, Arc::clone(&spec.effect))?;
        *entry = Some(CpuPoolUpload::new(slot));
    }

    let upload = entry.as_mut().expect("pool created above");
    let pool_capacity = upload.pool.capacity();
    if !wanted_sorted && !upload.initialized_alive {
        let alive = ensure_alive_scratch(&mut state.cpu.alive_scratch, pool_capacity);
        ctx.gpu
            .write_buffer(&upload.pool.pool.alive, 0, bytemuck::cast_slice(alive))?;
        upload.initialized_alive = true;
    }

    let program = GpuProgram::encode_for_draw(&spec.effect, &spec.parameters, spec.planar);
    upload.pool.program.update(ctx.gpu, &program, &spec.effect)?;
    upload.pool.effect = Arc::clone(&spec.effect);

    let local = if spec.local { 1.0 } else { 0.0 };
    let sheet = compiled_sheet_grid(&spec.effect).map_or([0; 4], |(c, r)| [c, r, 0, 0]);
    let draw_emitter = GpuDrawEmitter {
        position: spec.position.extend(local).to_array(),
        rotation: spec.rotation.to_array(),
        sheet,
    };
    upload.pool.update_draw(ctx.gpu, draw_emitter)?;

    if upload.particles != spec.particles {
        ctx.gpu
            .write_buffer(&upload.pool.pool.particles, 0, bytemuck::cast_slice(&spec.particles))?;
        upload.particles.clear();
        upload.particles.extend_from_slice(&spec.particles);
        upload.last_sort = None;
    }
    if wanted_trail && upload.trails != spec.trails {
        ctx.gpu
            .write_buffer(&upload.pool.pool.trails, 0, bytemuck::cast_slice(&spec.trails))?;
        upload.trails.clear();
        upload.trails.extend_from_slice(&spec.trails);
    }
    let indirect = [index_count, count, 0, 0, 0];
    if upload.indirect != indirect {
        ctx.gpu
            .write_buffer(&upload.pool.pool.indirect, 0, bytemuck::cast_slice(&indirect))?;
        upload.indirect = indirect;
    }

    upload.pool.sort_count = count;
    if let Some(mode) = mode {
        let camera = ctx.cameras.sort_position(target.id.dimension);
        let sort_state = CpuSortState {
            mode,
            camera,
            emitter_position: draw_emitter.position,
            emitter_rotation: draw_emitter.rotation,
            count,
        };
        if upload.last_sort != Some(sort_state) {
            let alive = ensure_alive_scratch(&mut state.cpu.alive_scratch, count);
            ctx.gpu
                .write_buffer(&upload.pool.pool.alive, 0, bytemuck::cast_slice(alive))?;
            let layout = KeyedSortLayout::new(count, 1);
            let offsets = push_sort(state.ring, layout, mode, camera, draw_emitter.position, spec.rotation);
            upload.last_sort = Some(sort_state);
            out.sorts.push(CpuSortScript {
                id: target.id,
                sub: target.sub,
                offsets,
            });
        }
    }

    out.draws.items.push(GpuDrawItem {
        id: target.id,
        sub: target.sub.map(|index| index as u32),
        effect: Arc::clone(&spec.effect),
        shape,
        position: target.emitter_position,
        sort_layer: target.sort_layer,
        sort_order: target.sort_order,
    });
    Ok(())
}

/// Reconcile, upload and queue sorts for every collected CPU emitter.
pub(crate) fn prepare_cpu_frames(
    world: &World,
    gpu: &GpuDevice,
    state: &mut CpuDeviceState<'_>,
    jobs: &[CpuEmitterJob],
    cameras: FrameCameras,
    draws: &mut GpuDrawList,
    sorts: &mut Vec<CpuSortScript>,
) {
    let live: HashSet<GpuEmitterId> = jobs.iter().map(|job| job.id).collect();
    let gone: Vec<GpuEmitterId> = state
        .cpu
        .slots
        .keys()
        .copied()
        .filter(|id| !live.contains(id))
        .collect();
    for id in gone {
        if let Some(slot) = state.cpu.slots.remove(&id) {
            slot.release(state.pool);
        }
    }

    let ctx = CpuFrameContext { world, gpu, cameras };
    let mut out = CpuFrameOutputs { draws, sorts };
    for job in jobs {
        if job.main.is_none() && job.children.is_empty() {
            continue;
        }
        let mut slot = state.cpu.slots.remove(&job.id).unwrap_or_default();
        let mut ok = true;
        if let Some(spec) = &job.main {
            let target = CpuPoolTarget {
                id: job.id,
                sub: None,
                emitter_position: job.emitter_position,
                sort_layer: job.sort_layer,
                sort_order: job.sort_order,
            };
            if let Err(error) = prepare_cpu_pool(&ctx, state, &mut slot.main, spec, target, &mut out) {
                tracing::warn!(%error, entity = ?job.id.entity, "failed to prepare CPU particle draw");
                ok = false;
            }
        }
        if ok && !job.children.is_empty() {
            let max_sub = job.children.iter().map(|(index, _)| *index + 1).max().unwrap_or(0);
            while slot.children.len() < max_sub {
                slot.children.push(None);
            }
            for (index, spec) in &job.children {
                let target = CpuPoolTarget {
                    id: job.id,
                    sub: Some(*index),
                    emitter_position: job.emitter_position,
                    sort_layer: job.sort_layer,
                    sort_order: job.sort_order,
                };
                if let Err(error) = prepare_cpu_pool(&ctx, state, &mut slot.children[*index], spec, target, &mut out) {
                    tracing::warn!(%error, entity = ?job.id.entity, "failed to prepare CPU sub-emitter draw");
                    ok = false;
                    break;
                }
            }
        }
        if ok {
            state.cpu.slots.insert(job.id, slot);
        } else {
            slot.release(state.pool);
        }
    }
}
