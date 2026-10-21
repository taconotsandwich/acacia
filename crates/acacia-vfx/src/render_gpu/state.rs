// ---------------------------------------------------------------------------
// Device state kept across frames
// ---------------------------------------------------------------------------

/// Indices of one trail ribbon: `TRAIL_SAMPLES - 1` segments of two
/// triangles over the ribbon's `2 * TRAIL_SAMPLES` vertices (`vs_trail`).
const TRAIL_INDEX_COUNT: u32 = (crate::buffer::TRAIL_SAMPLES as u32 - 1) * 6;

/// The trail ribbon's index list: segment `j` joins samples `j` and `j + 1`.
fn trail_indices() -> Vec<u16> {
    (0..crate::buffer::TRAIL_SAMPLES as u16 - 1)
        .flat_map(|j| {
            let inner = 2 * j;
            [inner, inner + 1, inner + 2, inner + 1, inner + 3, inner + 2]
        })
        .collect()
}

/// A `MeshSurface` shape's triangles, uploaded once per mesh.
#[cfg_attr(not(feature = "particles3d"), allow(dead_code))]
struct SpawnMesh {
    buffer: acacia_gpu::api::Buffer,
    triangles: u32,
}

/// A `Mesh` render mode's geometry, uploaded once per mesh.
#[cfg(feature = "particles3d")]
pub(crate) struct DrawMesh {
    pub vertices: acacia_gpu::api::Buffer,
    pub indices: acacia_gpu::api::Buffer,
    pub index_count: u32,
}

/// How a GPU pool draws: the shape its draw pipeline expands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GpuDrawShape {
    /// The unit quad, as a camera-facing or stretched billboard.
    Billboard,
    /// A ribbon through each particle's trail history.
    Trail,
    /// The named mesh, once per particle. Meshes exist only in builds with
    /// 3D particles; elsewhere a `Mesh` effect draws billboards, as on the
    /// CPU backend.
    #[cfg(feature = "particles3d")]
    Mesh(AssetId),
}

impl GpuDrawShape {
    /// The shape `effect` draws with.
    pub(crate) fn of(effect: &CompiledEffect) -> Self {
        match effect.render.mode {
            RenderMode::Trail => Self::Trail,
            #[cfg(feature = "particles3d")]
            RenderMode::Mesh if !effect.render.mesh.is_nil() => Self::Mesh(effect.render.mesh.id()),
            _ => Self::Billboard,
        }
    }
}

/// One GPU pool the particle render pass draws this frame.
pub(crate) struct GpuDrawItem {
    pub id: GpuEmitterId,
    /// `None` for the emitter's own particles, `Some(i)` for its `i`-th
    /// sub-emitter's.
    pub sub: Option<u32>,
    /// The effect the pool runs (its render settings decide the draw).
    pub effect: Arc<CompiledEffect>,
    pub shape: GpuDrawShape,
    /// The emitter's world position (emitter draw order).
    pub position: Vec3,
    pub sorting_order: i32,
}

/// The GPU pools the particle render pass draws this frame, written by
/// [`prepare_gpu_particles_system`] before the instance prep merges them into
/// the frame's draw order.
#[derive(Default)]
pub(crate) struct GpuDrawList {
    pub items: Vec<GpuDrawItem>,
}

impl Resource for GpuDrawList {}

/// What the render pass binds to draw one GPU pool.
pub(crate) struct GpuDrawBinding<'a> {
    /// The draw's `@group(3)`.
    pub bind_group: &'a acacia_gpu::api::BindGroup,
    /// The pool's `DrawIndexedIndirect` arguments.
    pub indirect: &'a acacia_gpu::api::Buffer,
}

/// Every GPU emitter's device state, the kernels that run it, and the shared
/// buffers they bind. Created once a device and the baked kernels exist.
pub(crate) struct GpuParticleState {
    pipelines: VfxGpuPipelines,
    slots: HashMap<GpuEmitterId, GpuEmitterSlot>,
    pool: BufferPool,
    ring: UniformRing,
    /// Bound as the events of a pool that records none.
    no_events: acacia_gpu::api::Buffer,
    /// Bound as the mesh of a pool that samples none.
    no_mesh: acacia_gpu::api::Buffer,
    spawn_meshes: HashMap<AssetId, SpawnMesh>,
    #[cfg(feature = "particles3d")]
    draw_meshes: HashMap<AssetId, DrawMesh>,
    trail_indices: acacia_gpu::api::Buffer,
    readback: AliveReadback,
    /// Frames executed, for the readback cadence.
    frame: u64,
    /// Emitters already warned about not fitting the memory budget.
    rejected: HashSet<GpuEmitterId>,
}

#[cfg(target_arch = "wasm32")]
unsafe impl Send for GpuParticleState {}
#[cfg(target_arch = "wasm32")]
unsafe impl Sync for GpuParticleState {}

impl Resource for GpuParticleState {}

/// Marks a device the GPU particle kernels failed to build on, so the
/// failure is reported once rather than every frame.
struct GpuParticlesUnavailable;

impl Resource for GpuParticlesUnavailable {}

impl GpuParticleState {
    fn new(gpu: &GpuDevice, shaders: &ShaderLibrary) -> Result<Self, ShaderError> {
        let pipelines = VfxGpuPipelines::new(gpu, shaders)?;
        let mut header = [0u32; EVENT_BASE as usize];
        header[EVENT_CAPACITY as usize] = 0;
        let no_events = gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
            label: Some("acacia.particles.gpu.no_events"),
            contents: bytemuck::cast_slice(&header),
            usage: acacia_gpu::api::BufferUsages::STORAGE,
        })?;
        // One zeroed `MeshTriangle` (96 bytes).
        let no_mesh = gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
            label: Some("acacia.particles.gpu.no_mesh"),
            contents: &[0u8; 96],
            usage: acacia_gpu::api::BufferUsages::STORAGE,
        })?;
        let trail_indices = gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
            label: Some("acacia.particles.gpu.trail_indices"),
            contents: bytemuck::cast_slice(&trail_indices()),
            usage: acacia_gpu::api::BufferUsages::INDEX,
        })?;
        Ok(Self {
            pipelines,
            slots: HashMap::new(),
            pool: BufferPool::default(),
            ring: UniformRing::new(gpu)?,
            no_events,
            no_mesh,
            spawn_meshes: HashMap::new(),
            #[cfg(feature = "particles3d")]
            draw_meshes: HashMap::new(),
            trail_indices,
            readback: AliveReadback::default(),
            frame: 0,
            rejected: HashSet::new(),
        })
    }

    /// Device bytes committed to live emitters (the warm pool excluded).
    fn used_bytes(&self) -> u64 {
        self.slots.values().map(GpuEmitterSlot::bytes).sum()
    }

    fn budget_state(&self, budget_bytes: u64) -> BudgetState {
        BudgetState {
            budget_bytes,
            used_bytes: self.used_bytes(),
            reclaimable_bytes: self.pool.warm_bytes(),
        }
    }

    /// Return `id`'s pools to the warm pool.
    fn release(&mut self, id: GpuEmitterId) {
        if let Some(slot) = self.slots.remove(&id) {
            slot.release(&mut self.pool);
        }
    }

    /// The `MeshSurface` triangles of `mesh`, uploaded on first use.
    #[cfg(feature = "particles3d")]
    fn spawn_mesh(
        &mut self,
        gpu: &GpuDevice,
        mesh: AssetId,
        samples: &crate::shape::MeshSampleData,
    ) -> Option<&SpawnMesh> {
        if let std::collections::hash_map::Entry::Vacant(entry) = self.spawn_meshes.entry(mesh) {
            let triangles = samples.gpu_triangles();
            if triangles.is_empty() {
                return None;
            }
            let buffer = gpu
                .create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
                    label: Some("acacia.particles.gpu.mesh_triangles"),
                    contents: bytemuck::cast_slice(&triangles),
                    usage: acacia_gpu::api::BufferUsages::STORAGE,
                })
                .map_err(|error| tracing::warn!(%error, "failed to upload particle mesh triangles"))
                .ok()?;
            entry.insert(SpawnMesh {
                buffer,
                triangles: triangles.len() as u32,
            });
        }
        self.spawn_meshes.get(&mesh)
    }

    /// The `Mesh` draw geometry of `mesh`, uploaded on first use once it
    /// loaded.
    #[cfg(feature = "particles3d")]
    fn draw_mesh(&mut self, gpu: &GpuDevice, world: &World, mesh: AssetId) -> Option<&DrawMesh> {
        if let std::collections::hash_map::Entry::Vacant(entry) = self.draw_meshes.entry(mesh) {
            let mut vertices: Vec<VfxGeometryVertex> = Vec::new();
            let mut indices: Vec<u32> = Vec::new();
            if !resolve_mesh_geometry(world, mesh, &mut vertices, &mut indices) {
                return None;
            }
            let upload = |label, contents: &[u8], usage| {
                gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
                    label: Some(label),
                    contents,
                    usage,
                })
            };
            let built = upload(
                "acacia.particles.gpu.mesh_vertices",
                bytemuck::cast_slice(&vertices),
                acacia_gpu::api::BufferUsages::VERTEX,
            )
            .and_then(|vertex_buffer| {
                upload(
                    "acacia.particles.gpu.mesh_indices",
                    bytemuck::cast_slice(&indices),
                    acacia_gpu::api::BufferUsages::INDEX,
                )
                .map(|index_buffer| (vertex_buffer, index_buffer))
            });
            match built {
                Ok((vertex_buffer, index_buffer)) => {
                    entry.insert(DrawMesh {
                        vertices: vertex_buffer,
                        indices: index_buffer,
                        index_count: indices.len() as u32,
                    });
                }
                Err(error) => {
                    tracing::warn!(%error, "failed to upload a particle mesh");
                    return None;
                }
            }
        }
        self.draw_meshes.get(&mesh)
    }

    /// Indices one particle of `effect` draws (`indirect_args[0]`); `0`
    /// while a `Mesh` draw's mesh loads.
    fn index_count(&mut self, gpu: &GpuDevice, world: &World, effect: &CompiledEffect) -> u32 {
        #[cfg(not(feature = "particles3d"))]
        let _ = (gpu, world);
        match GpuDrawShape::of(effect) {
            GpuDrawShape::Billboard => 6,
            GpuDrawShape::Trail => TRAIL_INDEX_COUNT,
            #[cfg(feature = "particles3d")]
            GpuDrawShape::Mesh(mesh) => self
                .draw_mesh(gpu, world, mesh)
                .map_or(0, |mesh| mesh.index_count),
        }
    }

    /// The `@group(3)` layout every pool's draw bind group is created from,
    /// which the draw pipelines are built against.
    pub(crate) fn draw_layout(&self) -> &acacia_gpu::api::BindGroupLayout {
        &self.pipelines.layouts.draw
    }

    /// What the render pass binds to draw `id`'s pool (`sub`: one of its
    /// sub-emitters').
    pub(crate) fn draw_layout(&self) -> &acacia_gpu::api::BindGroupLayout {
        &self.pipelines.layouts.draw
    }

    pub(crate) fn draw_binding(
        &self,
        id: GpuEmitterId,
        sub: Option<u32>,
    ) -> Option<GpuDrawBinding<'_>> {
        let slot = self.slots.get(&id)?;
        let pool = match sub {
            None => &slot.main,
            Some(index) => &slot.children.get(index as usize)?.as_ref()?.slot,
        };
        Some(GpuDrawBinding {
            bind_group: &pool.groups()?.draw,
            indirect: &pool.pool.indirect,
        })
    }

    /// The uploaded geometry of a `Mesh` draw.
    #[cfg(feature = "particles3d")]
    pub(crate) fn mesh_geometry(&self, mesh: AssetId) -> Option<&DrawMesh> {
        self.draw_meshes.get(&mesh)
    }

    /// The trail ribbon's `u16` index buffer.
    pub(crate) fn trail_index_buffer(&self) -> &acacia_gpu::api::Buffer {
        &self.trail_indices
    }
}
