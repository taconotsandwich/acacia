// ---------------------------------------------------------------------------
// Per-emitter device state
// ---------------------------------------------------------------------------

/// Bytes of the step uniform each kernel sees through its dynamic offset.
const STEP_BINDING_SIZE: u64 = std::mem::size_of::<GpuStep>() as u64;
/// Bytes of the sort uniform the sort kernels see.
const SORT_BINDING_SIZE: u64 = std::mem::size_of::<GpuSortStep>() as u64;
/// Events one capture step can record per kind, at most.
const MAX_EVENTS_PER_KIND: u32 = 1 << 16;

/// This frame's step and sort uniforms, one dynamic-offset slot each, shared
/// by every GPU emitter: one upload per frame however many steps run.
///
/// The buffer only grows; each growth bumps `generation`, so the bind groups
/// built over the old buffer are rebuilt before use.
pub(crate) struct UniformRing {
    buffer: acacia_gpu::api::Buffer,
    stride: u32,
    capacity: u32,
    generation: u32,
    staging: Vec<u8>,
}

impl UniformRing {
    const INITIAL_SLOTS: u32 = 256;

    fn new(gpu: &GpuDevice, capacity: u32, generation: u32) -> Result<Self, GpuError> {
        let stride = draw_slot_stride(256, gpu.min_uniform_buffer_offset_alignment());
        let capacity = capacity.max(1);
        let buffer = gpu.create_buffer(&acacia_gpu::api::BufferDescriptor {
            label: Some("acacia.particles.gpu.step_ring"),
            size: u64::from(capacity) * u64::from(stride),
            usage: acacia_gpu::api::BufferUsages::UNIFORM | acacia_gpu::api::BufferUsages::COPY_DST,
        })?;
        Ok(Self {
            buffer,
            stride,
            capacity,
            generation,
            staging: Vec::new(),
        })
    }

    /// Forget last frame's entries.
    fn begin(&mut self) {
        self.staging.clear();
    }

    /// Append one entry, returning its dynamic offset.
    fn push<T: Pod>(&mut self, value: &T) -> u32 {
        let offset = self.staging.len() as u32;
        let bytes = bytemuck::bytes_of(value);
        self.staging.extend_from_slice(bytes);
        self.staging
            .resize(offset as usize + self.stride as usize, 0);
        offset
    }

    /// Upload this frame's entries, growing the buffer first when they do
    /// not fit.
    fn upload(&mut self, gpu: &GpuDevice) -> Result<(), GpuError> {
        let slots = (self.staging.len() / self.stride as usize) as u32;
        if slots > self.capacity {
            let grown = Self::new(gpu, slots.next_power_of_two(), self.generation + 1)?;
            *self = Self {
                staging: std::mem::take(&mut self.staging),
                ..grown
            };
        }
        if self.staging.is_empty() {
            return Ok(());
        }
        gpu.write_buffer(&self.buffer, 0, &self.staging).map(|_| ())
    }

    fn binding(&self, size: u64) -> acacia_gpu::api::BindingResource<'_> {
        acacia_gpu::api::BindingResource::Buffer(acacia_gpu::api::BufferBinding {
            buffer: &self.buffer,
            offset: 0,
            size: acacia_gpu::api::BufferSize::new(size),
        })
    }
}

/// One pool's program uniform and curve texture.
struct ProgramBinding {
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
    let texture = gpu.create_texture(&acacia_gpu::api::TextureDescriptor {
        label: Some("acacia.particles.gpu.luts"),
        size: acacia_gpu::api::Extent3d {
            width: LUT_WIDTH as u32,
            height: rows.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: acacia_gpu::api::TextureDimension::D2,
        format: acacia_gpu::api::TextureFormat::Rgba32Float,
        usage: acacia_gpu::api::TextureUsages::TEXTURE_BINDING
            | acacia_gpu::api::TextureUsages::COPY_DST,
        view_formats: &[],
    })?;
    let view = texture.create_view(&acacia_gpu::api::TextureViewDescriptor::default());
    Ok((texture, view))
}

impl ProgramBinding {
    fn new(gpu: &GpuDevice) -> Result<Self, GpuError> {
        let buffer = gpu.create_buffer(&acacia_gpu::api::BufferDescriptor {
            label: Some("acacia.particles.gpu.program"),
            size: std::mem::size_of::<GpuProgram>() as u64,
            usage: acacia_gpu::api::BufferUsages::UNIFORM | acacia_gpu::api::BufferUsages::COPY_DST,
        })?;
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
    fn update(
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
                origin: acacia_gpu::api::Origin3d::default(),
                aspect: acacia_gpu::api::TextureAspect::All,
            },
            bytemuck::cast_slice(&texels),
            acacia_gpu::api::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(LUT_WIDTH as u32 * 16),
                rows_per_image: Some(rows),
            },
            acacia_gpu::api::Extent3d {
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
struct BindKey {
    ring: u32,
    luts: u32,
    records: u32,
    mesh: Option<AssetId>,
}

/// The bind groups of one pool's kernels and draw.
struct PoolBindGroups {
    /// Spawn (an emitter's own pool only).
    spawn: Option<acacia_gpu::api::BindGroup>,
    sim: acacia_gpu::api::BindGroup,
    compact: acacia_gpu::api::BindGroup,
    /// Release from the parent's events (sub-emitter pools only).
    release: Option<acacia_gpu::api::BindGroup>,
    /// Draw-order sort (sorted pools only).
    sort: Option<acacia_gpu::api::BindGroup>,
    /// The draw's `@group(3)`.
    draw: acacia_gpu::api::BindGroup,
}

/// One particle pool with its program and bind groups.
pub(crate) struct PoolSlot {
    pool: ParticlePool,
    program: ProgramBinding,
    /// The draw's [`GpuDrawEmitter`].
    draw: acacia_gpu::api::Buffer,
    draw_uploaded: Option<GpuDrawEmitter>,
    /// The pool's contents are stale (fresh, recycled or cleared) and must
    /// be emptied before its next step.
    needs_clear: bool,
    groups: Option<PoolBindGroups>,
    bound: BindKey,
    /// The effect the pool last ran.
    effect: Arc<CompiledEffect>,
}

impl PoolSlot {
    fn new(
        gpu: &GpuDevice,
        pool: &mut BufferPool,
        layout: PoolLayout,
        effect: Arc<CompiledEffect>,
    ) -> Result<Self, GpuError> {
        let draw = gpu.create_buffer(&acacia_gpu::api::BufferDescriptor {
            label: Some("acacia.particles.gpu.draw_emitter"),
            size: std::mem::size_of::<GpuDrawEmitter>() as u64,
            usage: acacia_gpu::api::BufferUsages::UNIFORM | acacia_gpu::api::BufferUsages::COPY_DST,
        })?;
        Ok(Self {
            pool: ParticlePool::acquire(gpu, pool, layout)?,
            program: ProgramBinding::new(gpu)?,
            draw,
            draw_uploaded: None,
            needs_clear: true,
            groups: None,
            bound: BindKey::default(),
            effect,
        })
    }

    fn layout(&self) -> PoolLayout {
        self.pool.layout
    }

    fn capacity(&self) -> u32 {
        self.pool.layout.capacity
    }

    fn update_draw(&mut self, gpu: &GpuDevice, draw: GpuDrawEmitter) -> Result<(), GpuError> {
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
    pub ring: &'a UniformRing,
    /// Bound where a pool has no events of its own (sub-emitters).
    pub no_events: &'a acacia_gpu::api::Buffer,
    /// Bound where a pool samples no mesh.
    pub no_mesh: &'a acacia_gpu::api::Buffer,
}

fn buffer_entry(
    binding: u32,
    buffer: &acacia_gpu::api::Buffer,
) -> acacia_gpu::api::BindGroupEntry<'_> {
    acacia_gpu::api::BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
    }
}

fn view_entry(
    binding: u32,
    view: &acacia_gpu::api::TextureView,
) -> acacia_gpu::api::BindGroupEntry<'_> {
    acacia_gpu::api::BindGroupEntry {
        binding,
        resource: acacia_gpu::api::BindingResource::TextureView(view),
    }
}

fn bind_group(
    gpu: &GpuDevice,
    label: &str,
    layout: &acacia_gpu::api::BindGroupLayout,
    entries: &[acacia_gpu::api::BindGroupEntry<'_>],
) -> Result<acacia_gpu::api::BindGroup, GpuError> {
    gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
        label: Some(label),
        layout,
        entries,
    })
}

/// A pool's sources for its spawn or release kernel.
enum PoolRole<'a> {
    /// An emitter's own pool: spawns from `records`, samples `mesh`, records
    /// trigger events into `events`.
    Main {
        records: &'a acacia_gpu::api::Buffer,
        events: &'a acacia_gpu::api::Buffer,
        mesh: &'a acacia_gpu::api::Buffer,
    },
    /// A sub-emitter's pool: releases at the parent's `events`.
    Child { events: &'a acacia_gpu::api::Buffer },
}

impl PoolSlot {
    /// (Re)build the pool's bind groups when what they reference changed.
    fn ensure_bind_groups(
        &mut self,
        gpu: &GpuDevice,
        shared: &SlotBindings<'_>,
        role: PoolRole<'_>,
        key: BindKey,
    ) -> Result<(), GpuError> {
        let key = BindKey {
            ring: shared.ring.generation,
            luts: self.program.lut_generation,
            ..key
        };
        if self.groups.is_some() && self.bound == key {
            return Ok(());
        }
        let layouts = shared.layouts;
        let pool = &self.pool;
        let program = &self.program;
        let step = || acacia_gpu::api::BindGroupEntry {
            binding: 1,
            resource: shared.ring.binding(STEP_BINDING_SIZE),
        };
        let (spawn, release, events) = match role {
            PoolRole::Main {
                records,
                events,
                mesh,
            } => {
                let spawn = bind_group(
                    gpu,
                    "acacia.particles.gpu.spawn_bg",
                    &layouts.spawn,
                    &[
                        buffer_entry(0, &program.buffer),
                        step(),
                        view_entry(2, &program.luts_view),
                        buffer_entry(3, &pool.particles),
                        buffer_entry(4, &pool.dead),
                        buffer_entry(5, records),
                        buffer_entry(6, mesh),
                    ],
                )?;
                (Some(spawn), None, events)
            }
            PoolRole::Child { events } => {
                let release = bind_group(
                    gpu,
                    "acacia.particles.gpu.release_bg",
                    &layouts.release,
                    &[
                        buffer_entry(0, &program.buffer),
                        step(),
                        view_entry(2, &program.luts_view),
                        buffer_entry(3, &pool.particles),
                        buffer_entry(4, &pool.dead),
                        buffer_entry(5, events),
                        buffer_entry(6, shared.no_mesh),
                    ],
                )?;
                (None, Some(release), shared.no_events)
            }
        };
        let sim = bind_group(
            gpu,
            "acacia.particles.gpu.sim_bg",
            &layouts.sim,
            &[
                buffer_entry(0, &program.buffer),
                step(),
                view_entry(2, &program.luts_view),
                buffer_entry(3, &pool.particles),
                buffer_entry(4, &pool.trails),
                buffer_entry(5, events),
            ],
        )?;
        let compact = bind_group(
            gpu,
            "acacia.particles.gpu.compact_bg",
            &layouts.compact,
            &[
                acacia_gpu::api::BindGroupEntry {
                    binding: 0,
                    resource: shared.ring.binding(STEP_BINDING_SIZE),
                },
                buffer_entry(1, &pool.particles),
                buffer_entry(2, &pool.alive),
                buffer_entry(3, &pool.dead),
                buffer_entry(4, &pool.indirect),
            ],
        )?;
        let sort = match pool.keys.as_ref() {
            Some(keys) => Some(bind_group(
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
            )?),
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
        self.groups = Some(PoolBindGroups {
            spawn,
            sim,
            compact,
            release,
            sort,
            draw,
        });
        self.bound = key;
        Ok(())
    }
}

/// A sub-emitter's pool, released at its parent's events.
pub(crate) struct ChildSlot {
    slot: PoolSlot,
}

/// Everything one GPU emitter holds on the device: its own pool, its spawn
/// records and trigger events, and one pool per resolved sub-emitter.
pub(crate) struct GpuEmitterSlot {
    /// The capacity the emitter asked for when admitted (the pool may hold
    /// fewer under the memory budget).
    requested: u32,
    main: PoolSlot,
    records: acacia_gpu::api::Buffer,
    records_capacity: u32,
    records_generation: u32,
    /// Trigger events for the sub-emitters: `[birth, death, collision,
    /// capacity]`, then `capacity` events per kind.
    events: acacia_gpu::api::Buffer,
    /// Events each kind holds (`0` without sub-emitters).
    events_capacity: u32,
    children: Vec<Option<ChildSlot>>,
    /// The emitter clear generation the pools last matched.
    clear_generation: u32,
    /// The plan frame last executed ([`GpuFramePlan::frame`]).
    last_frame: u64,
    /// The mesh the spawn kernel samples (`MeshSurface`), if any.
    mesh: Option<AssetId>,
    /// Device bytes the slot accounts against the budget.
    bytes: u64,
    /// Depth collision state, for an effect that collides with the depth
    /// buffer.
    collision: Option<CollisionSlot>,
}

/// Events capacity per kind for an emitter of `capacity` particles that
/// releases sub-emitters (`0` when it releases none).
fn events_capacity(capacity: u32, effect: &CompiledEffect) -> u32 {
    if effect.sub_emitters.is_empty() {
        0
    } else {
        capacity.clamp(1, MAX_EVENTS_PER_KIND)
    }
}

fn events_bytes(capacity: u32) -> u64 {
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
pub(crate) fn storage_cost(
    effect: &CompiledEffect,
    children: &[Option<Arc<CompiledEffect>>],
) -> StorageCost {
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
        let mut header = vec![0u32; EVENT_BASE as usize];
        header[EVENT_CAPACITY as usize] = events_capacity;
        let events = gpu.create_buffer(&acacia_gpu::api::BufferDescriptor {
            label: Some("acacia.particles.gpu.events"),
            size: events_bytes(events_capacity),
            usage: acacia_gpu::api::BufferUsages::STORAGE | acacia_gpu::api::BufferUsages::COPY_DST,
        })?;
        gpu.write_buffer(&events, 0, bytemuck::cast_slice(&header))?;
        Ok(Self {
            requested,
            main,
            records: records_buffer(gpu, 1)?,
            records_capacity: 1,
            records_generation: 0,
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

    /// Whether this slot still fits an emitter asking for `requested`
    /// particles of `effect`: same request, same pool shape.
    pub(crate) fn fits(&self, effect: &CompiledEffect, requested: u32) -> bool {
        let layout = self.main.layout();
        self.requested == requested
            && layout == pool_layout(effect, layout.capacity)
            && self.events_capacity == events_capacity(layout.capacity, effect)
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

    /// Grow the records buffer to hold `count` records.
    fn ensure_records(&mut self, gpu: &GpuDevice, count: u32) -> Result<(), GpuError> {
        if count <= self.records_capacity {
            return Ok(());
        }
        let capacity = count.next_power_of_two();
        self.records = records_buffer(gpu, capacity)?;
        self.records_capacity = capacity;
        self.records_generation = self.records_generation.wrapping_add(1);
        Ok(())
    }
}

fn records_buffer(gpu: &GpuDevice, count: u32) -> Result<acacia_gpu::api::Buffer, GpuError> {
    gpu.create_buffer(&acacia_gpu::api::BufferDescriptor {
        label: Some("acacia.particles.gpu.spawn_records"),
        size: u64::from(count.max(1)) * std::mem::size_of::<SpawnRecord>() as u64,
        usage: acacia_gpu::api::BufferUsages::STORAGE | acacia_gpu::api::BufferUsages::COPY_DST,
    })
}
