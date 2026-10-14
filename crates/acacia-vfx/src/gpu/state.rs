// ---------------------------------------------------------------------------
// Per-emitter GPU state registry (resource)
// ---------------------------------------------------------------------------

/// A cached, uploaded mesh-surface triangle buffer (packed
/// [`MeshTriangleGpu`](crate::shape::MeshTriangleGpu) records) plus its triangle
/// count, keyed by mesh [`AssetId`] in [`GpuParticleState::mesh_cache`]. Built
/// once per unique mesh and reused every frame; the `Arc` keeps the same handle
/// alive across the cache and the per-frame bind group.
#[derive(Clone)]
pub struct MeshGpuBuffer {
    /// The storage buffer of packed triangle records.
    pub buffer: Arc<acacia_gpu::api::Buffer>,
    /// Number of triangles (== `SimParams::mesh_triangle_count` for this mesh).
    pub triangle_count: u32,
}

/// Owns every GPU emitter's persistent buffers, the shared [`BufferPool`], the
/// running GPU memory budget, and the per-mesh sampling-buffer cache. Inserted
/// lazily once a `GpuDevice` exists, the same way
/// [`VfxRenderResources`](crate::render::VfxRenderResources) is.
///
/// COMPILE-VERIFIED ONLY for anything that allocates / dispatches.
pub struct GpuParticleState {
    /// Persistent buffer set per GPU emitter entity.
    emitters: HashMap<Entity, ParticleGpuBuffers>,
    /// Warm/cool buffer pool shared across emitters.
    pool: BufferPool,
    /// Hard cap on total GPU bytes across all GPU emitters and the warm pool.
    budget_bytes: u64,
    /// Bytes currently committed to live emitter buffers (excludes the pool).
    used_bytes: u64,
    /// Cache of uploaded mesh-surface triangle buffers, keyed by mesh asset id.
    /// Built on first use per mesh and reused across frames (rebuilt only when a
    /// new mesh id appears), so a `MeshSurface` emitter never re-uploads its mesh
    /// every frame.
    mesh_cache: HashMap<AssetId, MeshGpuBuffer>,
    /// Shared 1-element dummy mesh-triangle buffer bound for non-`MeshSurface`
    /// emitters (and `MeshSurface` emitters whose mesh has not resolved yet), so
    /// the spawn bind-group layout stays uniform. Lazily created on first need.
    dummy_mesh: Option<Arc<acacia_gpu::api::Buffer>>,
}

#[cfg(target_arch = "wasm32")]
unsafe impl Send for GpuParticleState {}
#[cfg(target_arch = "wasm32")]
unsafe impl Sync for GpuParticleState {}

impl Resource for GpuParticleState {}

impl Default for GpuParticleState {
    fn default() -> Self {
        Self::new(DEFAULT_GPU_BUDGET_BYTES)
    }
}

/// Default GPU particle memory budget (256 MiB) when none is configured.
pub const DEFAULT_GPU_BUDGET_BYTES: u64 = 256 * 1024 * 1024;

impl GpuParticleState {
    /// Create state with the given GPU memory budget.
    pub fn new(budget_bytes: u64) -> Self {
        Self {
            emitters: HashMap::new(),
            pool: BufferPool::default(),
            budget_bytes,
            used_bytes: 0,
            mesh_cache: HashMap::new(),
            dummy_mesh: None,
        }
    }

    /// Current GPU memory budget in bytes.
    pub fn budget_bytes(&self) -> u64 {
        self.budget_bytes
    }

    /// Bytes committed to live emitter buffers (excludes the reclaimable pool).
    pub fn used_bytes(&self) -> u64 {
        self.used_bytes
    }

    /// Number of emitters with live GPU buffers.
    pub fn emitter_count(&self) -> usize {
        self.emitters.len()
    }

    /// Whether an emitter already has GPU buffers allocated.
    pub fn has_emitter(&self, entity: Entity) -> bool {
        self.emitters.contains_key(&entity)
    }

    /// Snapshot the budget state for an admission decision.
    pub fn budget_state(&self) -> BudgetState {
        BudgetState {
            budget_bytes: self.budget_bytes,
            used_bytes: self.used_bytes,
            reclaimable_bytes: self.pool.warm_bytes(),
        }
    }

    /// Free a GPU emitter's buffers back to the pool (when it stops, leaves the
    /// GPU backend, or despawns). Returns `true` if the emitter had buffers.
    /// COMPILE-VERIFIED ONLY for the pool side effects.
    pub fn release_emitter(&mut self, entity: Entity) -> bool {
        if let Some(buffers) = self.emitters.remove(&entity) {
            self.used_bytes = self.used_bytes.saturating_sub(buffers.byte_size());
            buffers.release(&mut self.pool);
            true
        } else {
            false
        }
    }

    /// Age the warm pool by a frame, dropping buffers idle past the cool
    /// threshold. Call once per frame in the orchestrator.
    pub fn tick_pool(&mut self) -> u64 {
        self.pool.tick_idle()
    }

    /// Reclaim (drop) the entire warm pool, returning the bytes freed. Used by
    /// the budget's first degradation step.
    pub fn reclaim_pool(&mut self) -> u64 {
        self.pool.drain_warm()
    }

    /// Decide how (or whether) to admit a GPU emitter at `requested_max`
    /// particles, then perform the staged side effects and allocate.
    ///
    /// Returns:
    /// - `Some(granted_max)` when the emitter was admitted (possibly with a
    ///   reduced capacity), with buffers now allocated and the `dead_indices`
    ///   free list seeded full (so frame 1 spawn has slots — W3).
    /// - `None` when nothing fits even after reclaiming the pool (no buffers
    ///   allocated); the caller routes the emitter to the CPU.
    ///
    /// COMPILE-VERIFIED ONLY (allocates GPU buffers).
    pub fn admit_emitter(
        &mut self,
        gpu: &GpuDevice,
        entity: Entity,
        requested_max: u32,
    ) -> Result<Option<u32>, GpuError> {
        let decision = decide_admission(self.budget_state(), requested_max);
        let granted = match decision {
            AdmissionDecision::Admit { max_particles } => max_particles,
            AdmissionDecision::ReclaimThenAdmit { max_particles } => {
                self.reclaim_pool();
                max_particles
            }
            AdmissionDecision::ReclaimAndReduce { max_particles } => {
                self.reclaim_pool();
                max_particles
            }
            AdmissionDecision::FallBackToCpu => return Ok(None),
        };
        let buffers = ParticleGpuBuffers::acquire(gpu, &mut self.pool, granted)?;
        self.used_bytes = self.used_bytes.saturating_add(buffers.byte_size());
        self.emitters.insert(entity, buffers);
        Ok(Some(granted))
    }

    /// Mutable access to an emitter's buffers (for binding/dispatch).
    pub fn emitter_buffers_mut(&mut self, entity: Entity) -> Option<&mut ParticleGpuBuffers> {
        self.emitters.get_mut(&entity)
    }

    /// Immutable access to an emitter's buffers.
    pub fn emitter_buffers(&self, entity: Entity) -> Option<&ParticleGpuBuffers> {
        self.emitters.get(&entity)
    }

    /// Iterate every GPU emitter's `(entity, buffers)`. Used by the indirect
    /// render feature to issue one `draw_indexed_indirect` per emitter from its
    /// GPU-written `indirect_args` + compacted `alive_indices`.
    pub fn iter_emitters(&self) -> impl Iterator<Item = (Entity, &ParticleGpuBuffers)> {
        self.emitters.iter().map(|(&e, b)| (e, b))
    }

    /// Every GPU emitter's `(entity, buffers)` ordered by entity, so the draw
    /// loop issues emitters in the same order every frame (hash-map order
    /// would reshuffle overlapping alpha-blended emitters between runs).
    pub(crate) fn iter_emitters_sorted(&self) -> Vec<(Entity, &ParticleGpuBuffers)> {
        let mut emitters: Vec<_> = self.iter_emitters().collect();
        emitters.sort_unstable_by_key(|(entity, _)| *entity);
        emitters
    }

    /// The shared 1-element dummy mesh-triangle buffer, creating it on first use.
    ///
    /// Bound at the spawn kernel's mesh-triangle slot for non-`MeshSurface`
    /// emitters so the bind-group layout is uniform; the kernel never reads it
    /// (`mesh_triangle_count == 0`). One element (not zero) so the storage binding
    /// has a non-zero size. COMPILE-VERIFIED ONLY (needs a device).
    pub fn dummy_mesh_buffer(
        &mut self,
        gpu: &GpuDevice,
    ) -> Result<Arc<acacia_gpu::api::Buffer>, GpuError> {
        if self.dummy_mesh.is_none() {
            self.dummy_mesh = Some(Arc::new(gpu.create_buffer_init(
                &acacia_gpu::api::BufferInitDescriptor {
                    label: Some("acacia.particles.gpu.mesh_triangles.dummy"),
                    contents: bytemuck::bytes_of(&crate::shape::MeshTriangleGpu::default()),
                    usage: acacia_gpu::api::BufferUsages::STORAGE,
                },
            )?));
        }
        Ok(self.dummy_mesh.as_ref().expect("inserted above").clone())
    }

    /// Get the cached mesh-surface triangle buffer for `mesh_id`, building +
    /// uploading it from `data` on a cache miss.
    ///
    /// The packed [`MeshTriangleGpu`](crate::shape::MeshTriangleGpu) records (three
    /// vertex positions, three vertex normals, and the cumulative-area prefix sum
    /// per triangle) are uploaded ONCE per unique mesh id and reused every frame;
    /// the cache is keyed by [`AssetId`] so a `MeshSurface` emitter never rebuilds
    /// its buffer unless the referenced mesh changes. Returns the buffer handle +
    /// triangle count to bind and to write into `SimParams::mesh_triangle_count`.
    ///
    /// COMPILE-VERIFIED ONLY (needs a device); the packing + cache-key behavior is
    /// unit-tested via [`MeshSampleData::gpu_triangles`](crate::shape::MeshSampleData::gpu_triangles)
    /// and `mesh_cache_*` below.
    pub fn mesh_buffer(
        &mut self,
        gpu: &GpuDevice,
        mesh_id: AssetId,
        data: &crate::shape::MeshSampleData,
    ) -> Result<MeshGpuBuffer, GpuError> {
        if let Some(entry) = self.mesh_cache.get(&mesh_id) {
            return Ok(entry.clone());
        }
        let triangles = data.gpu_triangles();
        let buffer = Arc::new(
            gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
                label: Some("acacia.particles.gpu.mesh_triangles"),
                contents: bytemuck::cast_slice(&triangles),
                usage: acacia_gpu::api::BufferUsages::STORAGE | acacia_gpu::api::BufferUsages::COPY_SRC,
            })?,
        );
        let entry = MeshGpuBuffer {
            buffer,
            triangle_count: triangles.len() as u32,
        };
        self.mesh_cache.insert(mesh_id, entry.clone());
        Ok(entry)
    }

    /// Number of distinct meshes with a cached, uploaded sampling buffer.
    pub fn mesh_cache_len(&self) -> usize {
        self.mesh_cache.len()
    }

    /// Whether a mesh id already has a cached sampling buffer.
    pub fn has_mesh(&self, mesh_id: AssetId) -> bool {
        self.mesh_cache.contains_key(&mesh_id)
    }
}
