use std::sync::Arc;

use acacia_core::AssetId;
use acacia_gpu::{GpuDevice, GpuError};
use acacia_render::keyed_sort::KeyedSort;
use bytemuck::{Pod, Zeroable};

use crate::buffer::MAX_PARTICLE_CAPACITY;
use crate::compiled::CompiledEffect;
use crate::compiled::lut::LUT_WIDTH;
use crate::gpu::program::{EVENT_BASE, EVENT_KINDS, EVENT_WORDS};
use crate::gpu::{
    BufferPool, GpuDrawEmitter, GpuProgram, GpuSortKeys, GpuStep, ParticlePool, PoolLayout, SpawnRecord, StorageCost,
    lut_texels, sort_mode,
};
use crate::render::draw_ring::draw_slot_stride;

use super::collision::CollisionSlot;
use super::pipelines::GpuLayouts;
use super::resize::events_buffer;
use super::upload::FrameUpload;

// ---------------------------------------------------------------------------
// Per-emitter device state
// ---------------------------------------------------------------------------

/// Bytes of the step uniform each kernel sees through its dynamic offset.
pub(super) const STEP_BINDING_SIZE: u64 = std::mem::size_of::<GpuStep>() as u64;
/// Bytes of the sort uniform the sort keys and write-back kernels see.
pub(super) const SORT_BINDING_SIZE: u64 = std::mem::size_of::<GpuSortKeys>() as u64;
/// Events one capture step can record per kind, at most.
const MAX_EVENTS_PER_KIND: u32 = 1 << 16;

/// This frame's step and sort uniforms, one dynamic-offset slot each, shared
/// by every GPU emitter: one upload per frame however many steps run.
///
/// Each idle copy keeps its identity so pools retain bindings per copy.
pub(crate) struct UniformRing {
    pub(super) upload: FrameUpload,
    stride: u32,
    staging: Vec<u8>,
}

impl UniformRing {
    pub(crate) fn new(gpu: &GpuDevice) -> Result<Self, GpuError> {
        let stride = draw_slot_stride(256, gpu.min_uniform_buffer_offset_alignment());
        Ok(Self {
            upload: FrameUpload::new(
                gpu,
                "acacia.particles.gpu.step_ring",
                acacia_rhi::BufferUsages::UNIFORM,
                &vec![0; stride as usize],
            )?,
            stride,
            staging: Vec::new(),
        })
    }

    /// Forget last frame's entries.
    pub(super) fn begin(&mut self) {
        self.staging.clear();
    }

    /// Append one entry, returning its dynamic offset.
    pub(super) fn push<T: Pod>(&mut self, value: &T) -> u32 {
        let offset = self.staging.len() as u32;
        let bytes = bytemuck::bytes_of(value);
        self.staging.extend_from_slice(bytes);
        self.staging.resize(offset as usize + self.stride as usize, 0);
        offset
    }

    pub(super) fn upload(&mut self, gpu: &GpuDevice) -> Result<(), GpuError> {
        if self.staging.is_empty() {
            return Ok(());
        }
        self.upload.upload(gpu, &self.staging)
    }

    fn binding(&self, size: u64) -> acacia_gpu::api::BindingResource<'_> {
        acacia_gpu::api::BindingResource::Buffer(acacia_gpu::api::BufferBinding {
            buffer: &self.upload.buffer,
            offset: 0,
            size: (size > 0).then_some(size),
        })
    }
}

/// One pool's program uniform and curve texture.
pub(super) struct ProgramBinding {
    buffer: acacia_gpu::api::Buffer,
    /// The program last uploaded, so an unchanged one is not re-sent.
    uploaded: Option<Box<GpuProgram>>,
    luts: acacia_gpu::api::Texture,
    luts_view: acacia_gpu::api::TextureView,
    /// The texels last uploaded.
    lut_texels: Vec<[f32; 4]>,
    /// The effect the texels were last built from, so an unchanged effect
    /// does not rebuild them every frame.
    luts_of: Option<Arc<CompiledEffect>>,
    /// Bumped whenever the texture (and so its view) is recreated.
    lut_generation: u32,
}

fn lut_texture(
    gpu: &GpuDevice,
    rows: u32,
) -> Result<(acacia_gpu::api::Texture, acacia_gpu::api::TextureView), GpuError> {
    let desc = acacia_rhi::TextureDescriptor::new(
        acacia_rhi::Extent3d {
            width: LUT_WIDTH as u32,
            height: rows.max(1),
            depth_or_array_layers: 1,
        },
        acacia_rhi::TextureDimension::D2,
        acacia_rhi::TextureFormat::Rgba32Float,
        acacia_rhi::TextureUsages::TEXTURE_BINDING | acacia_rhi::TextureUsages::COPY_DST,
    )
    .with_label("acacia.particles.gpu.luts");
    let texture = gpu.create_texture(&desc)?;
    let view = texture.create_view(&acacia_rhi::TextureViewDescriptor::default());
    Ok((texture, view))
}

impl ProgramBinding {
    fn new(gpu: &GpuDevice) -> Result<Self, GpuError> {
        let buffer_desc = acacia_rhi::BufferDescriptor::labeled(
            "acacia.particles.gpu.program",
            std::mem::size_of::<GpuProgram>() as u64,
            acacia_rhi::BufferUsages::UNIFORM | acacia_rhi::BufferUsages::COPY_DST,
        );
        let buffer = gpu.create_buffer(&buffer_desc)?;
        let (luts, luts_view) = lut_texture(gpu, 1)?;
        Ok(Self {
            buffer,
            uploaded: None,
            luts,
            luts_view,
            lut_texels: Vec::new(),
            luts_of: None,
            lut_generation: 0,
        })
    }

    /// Upload `program` and `effect`'s curve rows where they changed.
    pub(super) fn update(
        &mut self,
        gpu: &GpuDevice,
        program: &GpuProgram,
        effect: &Arc<CompiledEffect>,
    ) -> Result<(), GpuError> {
        if self.uploaded.as_deref() != Some(program) {
            gpu.write_buffer(&self.buffer, 0, bytemuck::bytes_of(program))?;
            self.uploaded = Some(Box::new(*program));
        }
        if self
            .luts_of
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, effect))
        {
            return Ok(());
        }
        let (texels, rows) = lut_texels(effect);
        if texels == self.lut_texels {
            self.luts_of = Some(Arc::clone(effect));
            return Ok(());
        }
        if self.luts.size().height != rows {
            let (luts, view) = lut_texture(gpu, rows)?;
            self.luts = luts;
            self.luts_view = view;
            self.lut_generation = self.lut_generation.wrapping_add(1);
        }
        gpu.write_texture(
            acacia_gpu::api::TexelCopyTextureInfo {
                texture: &self.luts,
                mip_level: 0,
                origin: acacia_rhi::Origin3d::default(),
                aspect: acacia_rhi::TextureAspect::All,
            },
            bytemuck::cast_slice(&texels),
            acacia_rhi::BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(LUT_WIDTH as u32 * 16),
                rows_per_image: Some(rows),
            },
            acacia_rhi::Extent3d {
                width: LUT_WIDTH as u32,
                height: rows,
                depth_or_array_layers: 1,
            },
        )?;
        self.lut_texels = texels;
        self.luts_of = Some(Arc::clone(effect));
        Ok(())
    }
}

/// What a pool's bind groups were built over; any change rebuilds them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct BindKey {
    pub(super) ring: (usize, u64),
    pub(super) luts: u32,
    pub(super) records: (usize, u64),
    pub(super) mesh: Option<AssetId>,
}

/// The bind groups of one pool's kernels and draw.
pub(super) struct PoolBindGroups {
    /// Spawn (an emitter's own pool only).
    pub(super) spawn: Option<acacia_gpu::api::BindGroup>,
    pub(super) sim: Option<acacia_gpu::api::BindGroup>,
    pub(super) compact: Option<acacia_gpu::api::BindGroup>,
    /// Release from the parent's events (sub-emitter pools only).
    pub(super) release: Option<acacia_gpu::api::BindGroup>,
    /// Draw-order sort (sorted pools only).
    pub(super) sort: Option<SortBindGroups>,
    /// The draw's `@group(3)`.
    pub(super) draw: acacia_gpu::api::BindGroup,
}

/// A sorted pool's keys and write-back kernels' bind group, and the keyed
/// sort's over its keys.
pub(super) struct SortBindGroups {
    pub(super) keys: acacia_gpu::api::BindGroup,
    pub(super) passes: acacia_gpu::api::BindGroup,
}

/// One particle pool with its program and bind groups.
pub(crate) struct PoolSlot {
    pub(crate) pool: ParticlePool,
    pub(super) program: ProgramBinding,
    /// The draw's [`GpuDrawEmitter`].
    draw: acacia_gpu::api::Buffer,
    pub(super) draw_uploaded: Option<GpuDrawEmitter>,
    /// Entries sorted on the next sort pass (capacity for GPU pools, live count
    /// for CPU pools).
    pub(super) sort_count: u32,
    /// The pool's contents are stale (fresh, recycled or cleared) and must
    /// be emptied before its next step.
    pub(super) needs_clear: bool,
    pub(super) groups: Vec<(BindKey, PoolBindGroups)>,
    group_copy: usize,
    /// The effect the pool last ran.
    pub(super) effect: Arc<CompiledEffect>,
}

/// Build the simulate and compact bind groups shared by main and child GPU pools.
fn build_sim_compact_groups(
    gpu: &GpuDevice,
    shared: &SlotBindings<'_>,
    pool: &ParticlePool,
    program: &ProgramBinding,
    dead: &acacia_gpu::api::Buffer,
    events: &acacia_gpu::api::Buffer,
) -> Result<(acacia_gpu::api::BindGroup, acacia_gpu::api::BindGroup), GpuError> {
    let step = acacia_gpu::api::BindGroupEntry {
        binding: 1,
        resource: shared.ring.binding(STEP_BINDING_SIZE),
    };
    let sim = bind_group(
        gpu,
        "acacia.particles.gpu.sim_bg",
        &shared.layouts.sim,
        &[
            buffer_entry(0, &program.buffer),
            step,
            view_entry(2, &program.luts_view),
            buffer_entry(3, &pool.particles),
            buffer_entry(4, &pool.trails),
            buffer_entry(5, events),
        ],
    )?;
    let compact = bind_group(
        gpu,
        "acacia.particles.gpu.compact_bg",
        &shared.layouts.compact,
        &[
            acacia_gpu::api::BindGroupEntry {
                binding: 0,
                resource: shared.ring.binding(STEP_BINDING_SIZE),
            },
            buffer_entry(1, &pool.particles),
            buffer_entry(2, &pool.alive),
            buffer_entry(3, dead),
            buffer_entry(4, &pool.indirect),
        ],
    )?;
    Ok((sim, compact))
}

impl PoolSlot {
    pub(super) fn new(
        gpu: &GpuDevice,
        pool: &mut BufferPool,
        layout: PoolLayout,
        effect: Arc<CompiledEffect>,
    ) -> Result<Self, GpuError> {
        Self::new_with(gpu, ParticlePool::acquire(gpu, pool, layout)?, layout, effect)
    }

    pub(crate) fn new_cpu(
        gpu: &GpuDevice,
        pool: &mut BufferPool,
        layout: PoolLayout,
        effect: Arc<CompiledEffect>,
    ) -> Result<Self, GpuError> {
        Self::new_with(gpu, ParticlePool::acquire_draw(gpu, pool, layout)?, layout, effect)
    }

    fn new_with(
        gpu: &GpuDevice,
        pool: ParticlePool,
        layout: PoolLayout,
        effect: Arc<CompiledEffect>,
    ) -> Result<Self, GpuError> {
        let draw_desc = acacia_rhi::BufferDescriptor::labeled(
            "acacia.particles.gpu.draw_emitter",
            std::mem::size_of::<GpuDrawEmitter>() as u64,
            acacia_rhi::BufferUsages::UNIFORM | acacia_rhi::BufferUsages::COPY_DST,
        );
        let draw = gpu.create_buffer(&draw_desc)?;
        Ok(Self {
            pool,
            program: ProgramBinding::new(gpu)?,
            draw,
            draw_uploaded: None,
            sort_count: layout.capacity,
            needs_clear: true,
            groups: Vec::new(),
            group_copy: 0,
            effect,
        })
    }

    pub(super) fn groups(&self) -> Option<&PoolBindGroups> {
        self.groups.get(self.group_copy).map(|(_, groups)| groups)
    }

    pub(super) fn layout(&self) -> PoolLayout {
        self.pool.layout
    }

    pub(super) fn capacity(&self) -> u32 {
        self.pool.layout.capacity
    }

    pub(super) fn update_draw(&mut self, gpu: &GpuDevice, draw: GpuDrawEmitter) -> Result<(), GpuError> {
        if self.draw_uploaded != Some(draw) {
            gpu.write_buffer(&self.draw, 0, bytemuck::bytes_of(&draw))?;
            self.draw_uploaded = Some(draw);
        }
        Ok(())
    }
}

/// The shared buffers every slot's bind groups may reference.
pub(crate) struct SlotBindings<'a> {
    pub layouts: &'a GpuLayouts,
    pub keyed_sort: &'a KeyedSort,
    pub ring: &'a UniformRing,
    /// Bound where a pool has no events of its own (sub-emitters).
    pub no_events: &'a acacia_gpu::api::Buffer,
    /// Bound where a pool samples no mesh.
    pub no_mesh: &'a acacia_gpu::api::Buffer,
}

pub(super) fn buffer_entry(binding: u32, buffer: &acacia_gpu::api::Buffer) -> acacia_gpu::api::BindGroupEntry<'_> {
    acacia_gpu::api::BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
    }
}

pub(super) fn view_entry(binding: u32, view: &acacia_gpu::api::TextureView) -> acacia_gpu::api::BindGroupEntry<'_> {
    acacia_gpu::api::BindGroupEntry {
        binding,
        resource: acacia_gpu::api::BindingResource::TextureView(view),
    }
}

pub(super) fn bind_group(
    gpu: &GpuDevice,
    label: &str,
    layout: &acacia_gpu::api::BindGroupLayout,
    entries: &[acacia_gpu::api::BindGroupEntry<'_>],
) -> Result<acacia_gpu::api::BindGroup, GpuError> {
    gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
        label: Some(label),
        layout,
        entries,
        lifetime: acacia_rhi::BindGroupLifetime::Persistent,
    })
}

/// A pool's sources for its spawn or release kernel.
pub(super) enum PoolRole<'a> {
    /// An emitter's own pool: spawns from `records`, samples `mesh`, records
    /// trigger events into `events`.
    Main {
        records: &'a acacia_gpu::api::Buffer,
        events: &'a acacia_gpu::api::Buffer,
        mesh: &'a acacia_gpu::api::Buffer,
    },
    /// A sub-emitter's pool: releases at the parent's `events`.
    Child { events: &'a acacia_gpu::api::Buffer },
    /// A CPU-simulated emitter or sub-emitter pool: drawn and optionally
    /// sorted on the device, with no simulation or compaction kernels.
    Cpu,
}

impl PoolSlot {
    /// (Re)build the pool's bind groups when what they reference changed.
    pub(super) fn ensure_bind_groups(
        &mut self,
        gpu: &GpuDevice,
        shared: &SlotBindings<'_>,
        role: PoolRole<'_>,
        key: BindKey,
    ) -> Result<(), GpuError> {
        let needs_ring = !matches!(role, PoolRole::Cpu) || self.pool.keys.is_some();
        let key = BindKey {
            ring: if needs_ring { shared.ring.upload.copy } else { (0, 0) },
            luts: self.program.lut_generation,
            ..key
        };
        self.groups.retain(|(bound, _)| {
            bound.luts == key.luts
                && bound.mesh == key.mesh
                && (bound.ring.0 != key.ring.0 || bound.ring.1 == key.ring.1)
                && (bound.records.0 != key.records.0 || bound.records.1 == key.records.1)
        });
        self.group_copy = self
            .groups
            .iter()
            .position(|(bound, _)| bound.ring.0 == key.ring.0 && bound.records.0 == key.records.0)
            .unwrap_or(self.groups.len());
        if self.groups.get(self.group_copy).is_some_and(|(bound, _)| *bound == key) {
            return Ok(());
        }
        let layouts = shared.layouts;
        let pool = &self.pool;
        let program = &self.program;
        let step = || acacia_gpu::api::BindGroupEntry {
            binding: 1,
            resource: shared.ring.binding(STEP_BINDING_SIZE),
        };
        let (spawn, release, sim, compact) = match role {
            PoolRole::Main { records, events, mesh } => {
                let dead = pool.dead.as_ref().expect("GPU main pool owns a dead list");
                let spawn = bind_group(
                    gpu,
                    "acacia.particles.gpu.spawn_bg",
                    &layouts.spawn,
                    &[
                        buffer_entry(0, &program.buffer),
                        step(),
                        view_entry(2, &program.luts_view),
                        buffer_entry(3, &pool.particles),
                        buffer_entry(4, dead),
                        buffer_entry(5, records),
                        buffer_entry(6, mesh),
                    ],
                )?;
                let (sim, compact) = build_sim_compact_groups(gpu, shared, pool, program, dead, events)?;
                (Some(spawn), None, Some(sim), Some(compact))
            }
            PoolRole::Child { events } => {
                let dead = pool.dead.as_ref().expect("GPU child pool owns a dead list");
                let release = bind_group(
                    gpu,
                    "acacia.particles.gpu.release_bg",
                    &layouts.release,
                    &[
                        buffer_entry(0, &program.buffer),
                        step(),
                        view_entry(2, &program.luts_view),
                        buffer_entry(3, &pool.particles),
                        buffer_entry(4, dead),
                        buffer_entry(5, events),
                        buffer_entry(6, shared.no_mesh),
                    ],
                )?;
                let (sim, compact) = build_sim_compact_groups(gpu, shared, pool, program, dead, shared.no_events)?;
                (None, Some(release), Some(sim), Some(compact))
            }
            PoolRole::Cpu => (None, None, None, None),
        };
        let sort = match pool.keys.as_ref() {
            Some(keys) => Some(SortBindGroups {
                keys: bind_group(
                    gpu,
                    "acacia.particles.gpu.sort_bg",
                    &layouts.sort,
                    &[
                        acacia_gpu::api::BindGroupEntry {
                            binding: 0,
                            resource: shared.ring.binding(SORT_BINDING_SIZE),
                        },
                        buffer_entry(1, &pool.particles),
                        buffer_entry(2, &pool.alive),
                        buffer_entry(3, keys),
                        buffer_entry(4, &pool.indirect),
                    ],
                )?,
                passes: shared.keyed_sort.bind_group(
                    gpu,
                    &shared.ring.upload.buffer,
                    keys,
                    acacia_rhi::BindGroupLifetime::Persistent,
                )?,
            }),
            None => None,
        };
        let draw = bind_group(
            gpu,
            "acacia.particles.gpu.draw_emitter_bg",
            &layouts.draw,
            &[
                buffer_entry(0, &self.draw),
                buffer_entry(1, &pool.particles),
                buffer_entry(2, &pool.alive),
                buffer_entry(3, &pool.trails),
                buffer_entry(4, &program.buffer),
                view_entry(5, &program.luts_view),
            ],
        )?;
        let groups = (
            key,
            PoolBindGroups {
                spawn,
                sim,
                compact,
                release,
                sort,
                draw,
            },
        );
        if self.group_copy == self.groups.len() {
            self.groups.push(groups);
        } else {
            self.groups[self.group_copy] = groups;
        }
        Ok(())
    }
}

/// A sub-emitter's pool, released at its parent's events.
pub(crate) struct ChildSlot {
    pub(super) slot: PoolSlot,
}

/// Everything one GPU emitter holds on the device: its own pool, its spawn
/// records and trigger events, and one pool per resolved sub-emitter.
pub(crate) struct GpuEmitterSlot {
    /// The cap the emitter last asked for. The pool may hold fewer under the
    /// memory budget, or more once the cap was lowered (it drains instead).
    pub(super) requested: u32,
    pub(super) main: PoolSlot,
    pub(super) records: FrameUpload,
    /// Trigger events for the sub-emitters: `[birth, death, collision,
    /// capacity]`, then `capacity` events per kind.
    pub(super) events: acacia_gpu::api::Buffer,
    /// Events each kind holds (`0` without sub-emitters).
    pub(super) events_capacity: u32,
    pub(super) children: Vec<Option<ChildSlot>>,
    /// The emitter clear generation the pools last matched.
    pub(super) clear_generation: u32,
    /// The plan frame last executed ([`GpuFramePlan::frame`]).
    pub(super) last_frame: u64,
    /// The mesh the spawn kernel samples (`MeshSurface`), if any.
    pub(super) mesh: Option<AssetId>,
    /// Device bytes the slot accounts against the budget.
    pub(super) bytes: u64,
    /// Depth collision state, for an effect that collides with the depth
    /// buffer.
    pub(super) collision: Option<CollisionSlot>,
}

/// Events capacity per kind for an emitter of `capacity` particles that
/// releases sub-emitters (`0` when it releases none).
pub(super) fn events_capacity(capacity: u32, effect: &CompiledEffect) -> u32 {
    if effect.sub_emitters.is_empty() {
        0
    } else {
        capacity.clamp(1, MAX_EVENTS_PER_KIND)
    }
}

pub(super) fn events_bytes(capacity: u32) -> u64 {
    (EVENT_BASE + EVENT_KINDS * u64::from(capacity) * EVENT_WORDS) * 4
}

/// The pool layout an effect's own particles need at `capacity`.
pub(crate) fn pool_layout(effect: &CompiledEffect, capacity: u32) -> PoolLayout {
    PoolLayout {
        capacity: capacity.clamp(1, MAX_PARTICLE_CAPACITY),
        trail: effect.layout.trail,
        sorted: sort_mode(effect.render.sort).is_some(),
    }
}

/// The pool a sub-emitter's particles need: its child effect's own cap.
pub(crate) fn child_layout(child: &CompiledEffect) -> PoolLayout {
    pool_layout(child, child.lifecycle.max_particles)
}

/// What an emitter of `effect` costs at a given capacity of its own pool,
/// sub-emitter pools included.
pub(crate) fn storage_cost(effect: &CompiledEffect, children: &[Option<Arc<CompiledEffect>>]) -> StorageCost {
    let layout = pool_layout(effect, 1);
    let events = if effect.sub_emitters.is_empty() {
        0
    } else {
        EVENT_KINDS * EVENT_WORDS * 4
    };
    let fixed = children
        .iter()
        .flatten()
        .map(|child| child_layout(child).bytes())
        .sum::<u64>()
        + layout.bytes()
        - layout.per_particle_bytes()
        + EVENT_BASE * 4;
    StorageCost {
        fixed,
        per_particle: layout.per_particle_bytes() + events,
    }
}

impl GpuEmitterSlot {
    pub(crate) fn new(
        gpu: &GpuDevice,
        pool: &mut BufferPool,
        effect: &Arc<CompiledEffect>,
        requested: u32,
        granted: u32,
        bytes: u64,
    ) -> Result<Self, GpuError> {
        let main = PoolSlot::new(gpu, pool, pool_layout(effect, granted), Arc::clone(effect))?;
        let events_capacity = events_capacity(main.capacity(), effect);
        let events = events_buffer(gpu, events_capacity)?;
        Ok(Self {
            requested,
            main,
            records: FrameUpload::new(
                gpu,
                "acacia.particles.gpu.spawn_records",
                acacia_rhi::BufferUsages::STORAGE,
                bytemuck::bytes_of(&SpawnRecord::zeroed()),
            )?,
            events,
            events_capacity,
            children: Vec::new(),
            clear_generation: 0,
            last_frame: 0,
            mesh: None,
            bytes,
            collision: None,
        })
    }

    pub(crate) fn bytes(&self) -> u64 {
        self.bytes
    }

    pub(crate) fn capacity(&self) -> u32 {
        self.main.capacity()
    }

    /// Return every pool to `pool`.
    pub(crate) fn release(self, pool: &mut BufferPool) {
        self.main.pool.release(pool);
        for child in self.children.into_iter().flatten() {
            child.slot.pool.release(pool);
        }
    }
}
