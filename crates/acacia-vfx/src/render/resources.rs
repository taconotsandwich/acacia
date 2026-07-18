// ---------------------------------------------------------------------------
// Cached GPU resources
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
enum VfxEmitterView {
    ThreeD,
    #[cfg(feature = "particles2d")]
    TwoD,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
struct EmitterKey {
    entity: Entity,
    view: VfxEmitterView,
}

impl EmitterKey {
    fn three_d(entity: Entity) -> Self {
        Self {
            entity,
            view: VfxEmitterView::ThreeD,
        }
    }

    #[cfg(feature = "particles2d")]
    fn two_d(entity: Entity) -> Self {
        Self {
            entity,
            view: VfxEmitterView::TwoD,
        }
    }
}

/// Per-emitter GPU instance buffer, sized to the emitter's max particles and
/// reused across frames via `queue.write_buffer`.
struct EmitterInstances {
    /// GPU vertex buffer holding `ParticleInstance3D`s at slot 1.
    buffer: wgpu::Buffer,
    /// Capacity in instances (= the emitter's `max_particles` at creation).
    capacity: u32,
    /// Live instance count uploaded this frame (the draw range).
    count: u32,
}

/// Cached GPU resources shared across all particle draws. Created once at
/// startup (or the first frame the GPU is available) and reused every frame.
pub struct VfxRenderResources {
    /// Compiled billboard shader module (kept alive for the pipeline).
    pub shader: wgpu::ShaderModule,
    /// Group-0 (view uniform) bind group layout. Reused by [`VfxViewBuffer`].
    pub view_bgl: wgpu::BindGroupLayout,
    /// Group-1 (texture + sampler) bind group layout. Reused when per-emitter
    /// texture bind groups land (texture resolution is a follow-up).
    pub texture_bgl: wgpu::BindGroupLayout,
    /// The billboard render pipeline.
    pub pipeline: wgpu::RenderPipeline,
    /// Unit quad vertex buffer (slot 0).
    pub quad_vertex_buffer: wgpu::Buffer,
    /// Unit quad index buffer (6 u16).
    pub quad_index_buffer: wgpu::Buffer,
    /// Shared sampler bound at group 1 binding 1.
    pub sampler: wgpu::Sampler,
    /// Default 1x1 white texture view used when an emitter has no resolved
    /// texture. Kept inline (not in a `TextureStore`) so the bind group can be
    /// built without threading the store through the render feature. Owned here
    /// to keep the view alive for `default_texture_bind_group`.
    pub default_texture_view: wgpu::TextureView,
    /// Bind group for the default white texture + sampler (group 1).
    pub default_texture_bind_group: wgpu::BindGroup,
    /// Per-emitter instance buffers, keyed by entity and view dimension. Grown on demand.
    emitter_instances: HashMap<EmitterKey, EmitterInstances>,
    /// Color format the pipeline was built against.
    color_format: wgpu::TextureFormat,
    /// Depth format the pipeline was built against.
    depth_format: wgpu::TextureFormat,
    /// MSAA sample count the pipeline was built against.
    sample_count: u32,
}

#[cfg(target_arch = "wasm32")]
unsafe impl Send for VfxRenderResources {}
#[cfg(target_arch = "wasm32")]
unsafe impl Sync for VfxRenderResources {}

impl Resource for VfxRenderResources {}

impl VfxRenderResources {
    /// Build the cached resources against the given formats / sample count.
    pub fn new(
        gpu: &GpuDevice,
        color_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
        sample_count: u32,
    ) -> Self {
        let device = gpu.device();
        let shader = compile_billboard_shader(device);
        let view_bgl = view_bind_group_layout(device);
        let texture_bgl = texture_bind_group_layout(device);
        let pipeline = create_billboard_pipeline(
            device,
            &shader,
            &view_bgl,
            &texture_bgl,
            color_format,
            depth_format,
            sample_count,
        );

        let quad_vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("acacia.particles.unit_quad_vb"),
            contents: bytemuck::cast_slice(&UNIT_QUAD_VERTICES),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let quad_index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("acacia.particles.unit_quad_ib"),
            contents: bytemuck::cast_slice(&UNIT_QUAD_INDICES),
            usage: wgpu::BufferUsages::INDEX,
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("acacia.particles.sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        let (default_texture_view, default_texture_bind_group) =
            create_default_white_texture(device, gpu.queue(), &texture_bgl, &sampler);

        Self {
            shader,
            view_bgl,
            texture_bgl,
            pipeline,
            quad_vertex_buffer,
            quad_index_buffer,
            sampler,
            default_texture_view,
            default_texture_bind_group,
            emitter_instances: HashMap::new(),
            color_format,
            depth_format,
            sample_count,
        }
    }

    /// True if the cached pipeline still matches the requested formats /
    /// sample count. The lazy-init system rebuilds when this is false.
    pub fn matches(
        &self,
        color_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
        sample_count: u32,
    ) -> bool {
        self.color_format == color_format
            && self.depth_format == depth_format
            && self.sample_count == sample_count
    }

    /// Ensure a per-emitter instance buffer of at least `capacity` exists for
    /// `key`, (re)allocating if absent or too small. Returns a mutable
    /// reference to the entry.
    fn ensure_emitter_buffer(
        &mut self,
        device: &wgpu::Device,
        key: EmitterKey,
        capacity: u32,
    ) -> &mut EmitterInstances {
        let cap = capacity.max(1);
        let needs_new = match self.emitter_instances.get(&key) {
            Some(existing) => existing.capacity < cap,
            None => true,
        };
        if needs_new {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("acacia.particles.instance_buffer"),
                size: cap as u64 * std::mem::size_of::<ParticleInstance3D>() as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.emitter_instances.insert(
                key,
                EmitterInstances {
                    buffer,
                    capacity: cap,
                    count: 0,
                },
            );
        }
        self.emitter_instances
            .get_mut(&key)
            .expect("entry just inserted/confirmed")
    }

    /// Reconcile cached per-emitter draw counts at the end of a prep frame so
    /// the draw loop never replays a stale instance buffer (ghost particles).
    ///
    /// * `live` — emitters that uploaded instances this frame (playing/paused,
    ///   with particles). Their `count` was just written and is kept as-is.
    /// * `existing` — emitters whose `ParticleEmitter` still exists in the
    ///   world this frame (any state).
    ///
    /// A cached entry **not** in `live` has its draw count zeroed: the emitter
    /// stopped or drained to zero particles, so nothing should be drawn for it,
    /// but its buffer is retained for cheap reuse if it plays again. A cached
    /// entry **not** in `existing` is dropped entirely: its entity despawned or
    /// lost its emitter component, so the buffer would otherwise leak forever.
    fn reconcile_draw_counts(
        &mut self,
        live: &HashSet<EmitterKey>,
        existing: &HashSet<EmitterKey>,
    ) {
        // Drop buffers for emitters that no longer exist (despawned / removed).
        self.emitter_instances
            .retain(|key, _| keep_cache_entry(*key, existing));
        // Zero the draw count for surviving emitters that produced no instances
        // this frame (stopped or drained) so the draw loop skips them.
        for (key, entry) in self.emitter_instances.iter_mut() {
            entry.count = reconciled_draw_count(*key, entry.count, live);
        }
    }
}

/// Whether a cached emitter entry should be retained: keep it iff its emitter
/// still exists in the world. Despawned / component-removed emitters are
/// dropped so their GPU buffers do not leak. Factored out (pure, no GPU) so the
/// reconcile decision is unit-testable without a device.
fn keep_cache_entry(key: EmitterKey, existing: &HashSet<EmitterKey>) -> bool {
    existing.contains(&key)
}

/// The draw count a surviving cached entry should carry after reconcile: its
/// freshly-uploaded `current` count if the emitter produced instances this
/// frame (`live`), otherwise `0` so the draw loop skips its stale buffer.
/// Factored out (pure, no GPU) so the reconcile decision is unit-testable.
fn reconciled_draw_count(key: EmitterKey, current: u32, live: &HashSet<EmitterKey>) -> u32 {
    if live.contains(&key) {
        current
    } else {
        0
    }
}

struct VfxInstanceUpload {
    key: EmitterKey,
    max_particles: u32,
    instances: Vec<ParticleInstance3D>,
}

impl Default for VfxInstanceUpload {
    fn default() -> Self {
        Self {
            key: EmitterKey::three_d(Entity::new(0, 0)),
            max_particles: 0,
            instances: Vec::new(),
        }
    }
}

#[derive(Default)]
struct VfxInstancePrepScratch {
    uploads: Vec<VfxInstanceUpload>,
    upload_count: usize,
    existing: HashSet<EmitterKey>,
    live: HashSet<EmitterKey>,
}

impl Resource for VfxInstancePrepScratch {}

impl VfxInstancePrepScratch {
    fn begin_frame(&mut self) {
        self.upload_count = 0;
        self.existing.clear();
        self.live.clear();
        for upload in &mut self.uploads {
            upload.instances.clear();
            upload.max_particles = 0;
        }
    }

    fn next_upload(&mut self, key: EmitterKey) -> &mut VfxInstanceUpload {
        let index = self.upload_count;
        self.upload_count += 1;
        if index == self.uploads.len() {
            self.uploads.push(VfxInstanceUpload::default());
        }
        let upload = &mut self.uploads[index];
        upload.key = key;
        upload.max_particles = 0;
        upload.instances.clear();
        upload
    }

    fn active_uploads(&self) -> &[VfxInstanceUpload] {
        &self.uploads[..self.upload_count]
    }

    fn active_uploads_empty(&self) -> bool {
        self.upload_count == 0
    }
}
