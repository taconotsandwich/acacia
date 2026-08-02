// ---------------------------------------------------------------------------
// Cached GPU resources
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
enum VfxEmitterView {
    #[cfg(feature = "particles3d")]
    ThreeD,
    #[cfg(feature = "particles2d")]
    TwoD,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
struct EmitterKey {
    entity: Entity,
    view: VfxEmitterView,
    /// Which of the emitter's particle buffers this key names: `None` for the
    /// emitter's own particles, `Some(i)` for the particles released by its
    /// `i`-th sub-emitter. A sub-emitter gets its own buffer because it draws
    /// with the *child* effect's texture and sheet grid, not the parent's.
    sub: Option<u32>,
}

impl EmitterKey {
    #[cfg(feature = "particles3d")]
    fn three_d(entity: Entity) -> Self {
        Self {
            entity,
            view: VfxEmitterView::ThreeD,
            sub: None,
        }
    }

    #[cfg(feature = "particles3d")]
    fn three_d_sub(entity: Entity, index: u32) -> Self {
        Self {
            sub: Some(index),
            ..Self::three_d(entity)
        }
    }

    #[cfg(feature = "particles2d")]
    fn two_d(entity: Entity) -> Self {
        Self {
            entity,
            view: VfxEmitterView::TwoD,
            sub: None,
        }
    }

    #[cfg(feature = "particles2d")]
    fn two_d_sub(entity: Entity, index: u32) -> Self {
        Self {
            sub: Some(index),
            ..Self::two_d(entity)
        }
    }
}

/// Per-emitter GPU instance buffer, sized to the emitter's max particles and
/// reused across frames via `queue.write_buffer`.
struct EmitterInstances {
    /// GPU vertex buffer holding `ParticleInstance3D`s at slot 1.
    buffer: acacia_gpu::api::Buffer,
    /// Capacity in instances (= the emitter's `max_particles` at creation).
    capacity: u32,
    /// Live instance count uploaded this frame (the draw range).
    count: u32,
    /// Asset id of the texture this emitter's effect authored, recorded during
    /// prep so the draw loop can pick the emitter's own `@group(1)` bind group.
    /// `None` = the effect authored no texture (default 1x1 white).
    texture: Option<AssetId>,
}

/// Cached GPU resources shared across all particle draws. Created once at
/// startup (or the first frame the GPU is available) and reused every frame.
pub struct VfxRenderResources {
    /// Compiled billboard shader module (kept alive for the pipeline).
    pub shader: acacia_gpu::api::ShaderModule,
    /// Group-0 (view uniform) bind group layout. Reused by [`VfxViewBuffer`].
    pub view_bgl: acacia_gpu::api::BindGroupLayout,
    /// Group-1 (texture + sampler) bind group layout. Shared with the GPU
    /// indirect billboard pipeline, which binds the same per-emitter texture
    /// bind groups at its own `@group(2)`.
    pub texture_bgl: acacia_gpu::api::BindGroupLayout,
    /// The billboard render pipeline.
    pub pipeline: acacia_gpu::api::RenderPipeline,
    /// Unit quad vertex buffer (slot 0).
    pub quad_vertex_buffer: acacia_gpu::api::Buffer,
    /// Unit quad index buffer (6 u16).
    pub quad_index_buffer: acacia_gpu::api::Buffer,
    /// Shared sampler bound at group 1 binding 1.
    pub sampler: acacia_gpu::api::Sampler,
    /// Default 1x1 white texture view used when an emitter has no resolved
    /// texture. Kept inline (not in a `TextureStore`) so the bind group can be
    /// built without threading the store through the render feature. Owned here
    /// to keep the view alive for `default_texture_bind_group`.
    pub default_texture_view: acacia_gpu::api::TextureView,
    /// Bind group for the default white texture + sampler (group 1).
    pub default_texture_bind_group: acacia_gpu::api::BindGroup,
    /// Group-1 bind groups over the authored particle textures uploaded by
    /// [`prepare_vfx_particle_textures_system`], keyed by the effect's texture
    /// asset id. Lives here (not in [`VfxParticleTextures`]) because each bind
    /// group references *this* build's `texture_bgl` + `sampler`, so a format
    /// rebuild must discard them; the uploaded textures themselves survive.
    texture_bind_groups: HashMap<AssetId, acacia_gpu::api::BindGroup>,
    /// Per-emitter instance buffers, keyed by entity and view dimension. Grown on demand.
    emitter_instances: HashMap<EmitterKey, EmitterInstances>,
    /// Color format the pipeline was built against.
    color_format: acacia_gpu::api::TextureFormat,
    /// Depth format the pipeline was built against.
    depth_format: acacia_gpu::api::TextureFormat,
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
        shaders: &ShaderLibrary,
        color_format: acacia_gpu::api::TextureFormat,
        depth_format: acacia_gpu::api::TextureFormat,
        sample_count: u32,
    ) -> Result<Self, ShaderError> {
        let shader = compile_billboard_shader(gpu, shaders)?;
        let view_bgl = view_bind_group_layout(gpu)?;
        let texture_bgl = texture_bind_group_layout(gpu)?;
        let pipeline = create_billboard_pipeline(
            gpu,
            &shader,
            &view_bgl,
            &texture_bgl,
            color_format,
            depth_format,
            sample_count,
        )?;

        let quad_vertex_buffer = gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
            label: Some("acacia.particles.unit_quad_vb"),
            contents: bytemuck::cast_slice(&UNIT_QUAD_VERTICES),
            usage: acacia_gpu::api::BufferUsages::VERTEX,
        })?;
        let quad_index_buffer = gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
            label: Some("acacia.particles.unit_quad_ib"),
            contents: bytemuck::cast_slice(&UNIT_QUAD_INDICES),
            usage: acacia_gpu::api::BufferUsages::INDEX,
        })?;

        let sampler = gpu.create_sampler(&acacia_gpu::api::SamplerDescriptor {
            label: Some("acacia.particles.sampler"),
            mag_filter: acacia_gpu::api::FilterMode::Linear,
            min_filter: acacia_gpu::api::FilterMode::Linear,
            mipmap_filter: acacia_gpu::api::MipmapFilterMode::Linear,
            ..Default::default()
        })?;

        let (default_texture_view, default_texture_bind_group) =
            create_default_white_texture(gpu, &texture_bgl, &sampler)?;

        Ok(Self {
            shader,
            view_bgl,
            texture_bgl,
            pipeline,
            quad_vertex_buffer,
            quad_index_buffer,
            sampler,
            default_texture_view,
            default_texture_bind_group,
            texture_bind_groups: HashMap::new(),
            emitter_instances: HashMap::new(),
            color_format,
            depth_format,
            sample_count,
        })
    }

    /// True if the cached pipeline still matches the requested formats /
    /// sample count. The lazy-init system rebuilds when this is false.
    pub fn matches(
        &self,
        color_format: acacia_gpu::api::TextureFormat,
        depth_format: acacia_gpu::api::TextureFormat,
        sample_count: u32,
    ) -> bool {
        self.color_format == color_format
            && self.depth_format == depth_format
            && self.sample_count == sample_count
    }

    /// The `@group(1)` bind group an emitter's draw must bind, given the
    /// `texture` its effect authored: that texture's own bind group once its
    /// image has been uploaded, otherwise the shared default 1x1 white.
    ///
    /// An effect whose texture is still loading keeps drawing (white) rather
    /// than dropping out of the frame. Shared with the GPU indirect path, whose
    /// pipeline reuses this crate's texture bind-group layout.
    pub(crate) fn texture_bind_group(
        &self,
        texture: Option<AssetId>,
    ) -> &acacia_gpu::api::BindGroup {
        select_texture_bind_group(
            texture,
            &self.texture_bind_groups,
            &self.default_texture_bind_group,
        )
    }

    /// True iff a bind group over `texture` has already been built against this
    /// build's layout + sampler.
    fn has_texture_bind_group(&self, texture: AssetId) -> bool {
        self.texture_bind_groups.contains_key(&texture)
    }

    /// Build and cache the `@group(1)` bind group over an uploaded particle
    /// texture `view`, so emitters authoring `texture` sample it from the next
    /// draw on. A failure leaves the id uncached, so the emitter keeps the
    /// default white and the build is retried next frame.
    fn insert_texture_bind_group(
        &mut self,
        gpu: &GpuDevice,
        texture: AssetId,
        view: &acacia_gpu::api::TextureView,
    ) {
        let built = gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("acacia.particles.texture_bg"),
            layout: &self.texture_bgl,
            entries: &[
                acacia_gpu::api::BindGroupEntry {
                    binding: 0,
                    resource: acacia_gpu::api::BindingResource::TextureView(view),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 1,
                    resource: acacia_gpu::api::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        match built {
            Ok(bind_group) => {
                self.texture_bind_groups.insert(texture, bind_group);
            }
            Err(error) => tracing::warn!(%error, "failed to bind a particle texture"),
        }
    }

    /// Ensure a per-emitter instance buffer of at least `capacity` exists for
    /// `key`, (re)allocating if absent or too small. Returns a mutable
    /// reference to the entry.
    fn ensure_emitter_buffer(
        &mut self,
        gpu: &GpuDevice,
        key: EmitterKey,
        capacity: u32,
    ) -> Result<&mut EmitterInstances, GpuError> {
        let cap = capacity.max(1);
        let needs_new = match self.emitter_instances.get(&key) {
            Some(existing) => existing.capacity < cap,
            None => true,
        };
        if needs_new {
            let buffer = gpu.create_buffer(&acacia_gpu::api::BufferDescriptor {
                label: Some("acacia.particles.instance_buffer"),
                size: cap as u64 * std::mem::size_of::<ParticleInstance3D>() as u64,
                usage: acacia_gpu::api::BufferUsages::VERTEX | acacia_gpu::api::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })?;
            self.emitter_instances.insert(
                key,
                EmitterInstances {
                    buffer,
                    capacity: cap,
                    count: 0,
                    texture: None,
                },
            );
        }
        Ok(self.emitter_instances
            .get_mut(&key)
            .expect("entry just inserted/confirmed"))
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

/// The cached texture binding a draw selects for an emitter: the entry built for
/// the texture its effect `authored` once that texture is on the GPU, otherwise
/// the shared `default` (1x1 white). An authored-but-not-yet-uploaded texture
/// falls back to the default rather than skipping the emitter.
///
/// Generic over the binding type and free of any GPU handle, so the selection
/// both draw loops depend on is unit-testable without a device.
fn select_texture_bind_group<'a, T>(
    authored: Option<AssetId>,
    built: &'a HashMap<AssetId, T>,
    default: &'a T,
) -> &'a T {
    authored
        .and_then(|texture| built.get(&texture))
        .unwrap_or(default)
}

struct VfxInstanceUpload {
    key: EmitterKey,
    max_particles: u32,
    instances: Vec<ParticleInstance3D>,
    /// Texture asset id authored by this emitter's effect, carried through to
    /// the cached [`EmitterInstances`] so the draw loop can bind it.
    texture: Option<AssetId>,
}

impl Default for VfxInstanceUpload {
    fn default() -> Self {
        #[cfg(feature = "particles3d")]
        let key = EmitterKey::three_d(Entity::new(0, 0));
        #[cfg(all(not(feature = "particles3d"), feature = "particles2d"))]
        let key = EmitterKey::two_d(Entity::new(0, 0));
        #[cfg(not(any(feature = "particles3d", feature = "particles2d")))]
        let key: EmitterKey =
            unreachable!("VfxInstanceUpload::default needs a particle-view feature");
        Self {
            key,
            max_particles: 0,
            instances: Vec::new(),
            texture: None,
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
            upload.texture = None;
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
        upload.texture = None;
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
