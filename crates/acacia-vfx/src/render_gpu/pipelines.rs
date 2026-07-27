// ---------------------------------------------------------------------------
// Cached compute pipelines (one per stage; sim is variant-keyed)
// ---------------------------------------------------------------------------

/// Cached GPU compute pipelines for the particle pipeline. Created lazily once a
/// `GpuDevice` exists; the simulate pipeline is keyed by
/// [`ParticleVariantKey`](crate::gpu::ParticleVariantKey) so each active-modifier
/// set gets its own cached variant (spec §10).
///
/// COMPILE-VERIFIED ONLY (pipeline creation needs a device).
pub struct VfxGpuPipelines {
    shaders: Arc<ShaderLibrary>,
    /// Shared compute bind-group layout (uniform + storage buffers).
    pub spawn_pipeline: acacia_gpu::api::ComputePipeline,
    /// Simulate pipelines, one per modifier-variant key.
    pub sim_pipelines: HashMap<ParticleVariantKey, acacia_gpu::api::ComputePipeline>,
    /// Compaction pipeline (`cs_main`).
    pub compact_pipeline: acacia_gpu::api::ComputePipeline,
    /// Compaction reset pipeline (`cs_reset`): zeroes the indirect args'
    /// `instance_count` (the atomic alive counter) + sets the fixed draw fields
    /// before the per-slot append.
    pub compact_reset_pipeline: acacia_gpu::api::ComputePipeline,
    /// Spawn bind-group layout (uniform, particles, dead_indices, mesh_triangles)
    /// — 3 storage buffers, within the downlevel
    /// `maxStorageBuffersPerShaderStage = 4` cap.
    pub spawn_layout: acacia_gpu::api::BindGroupLayout,
    /// Simulate bind-group layout (uniform, particles).
    pub sim_layout: acacia_gpu::api::BindGroupLayout,
    /// Compact bind-group layout (uniform, particles, alive_indices,
    /// dead_indices, indirect_args) — 4 storage buffers, within the downlevel
    /// `maxStorageBuffersPerShaderStage = 4` limit.
    pub compact_layout: acacia_gpu::api::BindGroupLayout,
}

impl Resource for VfxGpuPipelines {}

impl VfxGpuPipelines {
    /// Build (or rebuild) the compute pipelines for the given device.
    ///
    /// Preprocesses each kernel via [`acacia_shader::preprocess`] (resolving the
    /// shared `#import` and any `MOD_*` defines), compiles a shader module, and
    /// creates the pipelines. Only the base simulate variant is built up front;
    /// extra variants are added on demand by
    /// [`ensure_sim_variant`](Self::ensure_sim_variant).
    ///
    /// COMPILE-VERIFIED ONLY.
    pub fn new(
        gpu: &GpuDevice,
        shaders: Arc<ShaderLibrary>,
    ) -> Result<Self, ShaderError> {
        let spawn_layout = spawn_bind_group_layout(gpu)?;
        let sim_layout = sim_bind_group_layout(gpu)?;
        let compact_layout = compact_bind_group_layout(gpu)?;

        let spawn_module = compile_kernel(
            gpu,
            &shaders,
            "vfx_particle_spawn",
            BTreeSet::new(),
            "vfx/particle_spawn.wgsl",
        )?;
        let spawn_pipeline = create_compute_pipeline(
            gpu,
            "acacia.particles.gpu.spawn",
            &spawn_layout,
            &spawn_module,
            "cs_main",
        )?;

        let compact_module = compile_kernel(
            gpu,
            &shaders,
            "vfx_particle_compact",
            BTreeSet::new(),
            "vfx/particle_compact.wgsl",
        )?;
        let compact_pipeline = create_compute_pipeline(
            gpu,
            "acacia.particles.gpu.compact",
            &compact_layout,
            &compact_module,
            "cs_main",
        )?;
        let compact_reset_pipeline = create_compute_pipeline(
            gpu,
            "acacia.particles.gpu.compact_reset",
            &compact_layout,
            &compact_module,
            "cs_reset",
        )?;

        let mut this = Self {
            shaders,
            spawn_pipeline,
            sim_pipelines: HashMap::new(),
            compact_pipeline,
            compact_reset_pipeline,
            spawn_layout,
            sim_layout,
            compact_layout,
        };
        // Build the base (no-modifier) variant eagerly.
        this.ensure_sim_variant(gpu, &ParticleVariantKey::default())?;
        Ok(this)
    }

    /// Ensure a simulate pipeline exists for `key`, compiling + caching it on
    /// first use. COMPILE-VERIFIED ONLY.
    pub fn ensure_sim_variant(
        &mut self,
        gpu: &GpuDevice,
        key: &ParticleVariantKey,
    ) -> Result<(), ShaderError> {
        if self.sim_pipelines.contains_key(key) {
            return Ok(());
        }
        let defines = key.defines().iter().cloned().collect::<BTreeSet<_>>();
        let module = compile_kernel(
            gpu,
            &self.shaders,
            "vfx_particle_sim",
            defines,
            "vfx/particle_sim.wgsl",
        )?;
        let label = format!("acacia.particles.gpu.sim.{}", key.cache_id());
        let pipeline = create_compute_pipeline(gpu, &label, &self.sim_layout, &module, "cs_main")?;
        self.sim_pipelines.insert(key.clone(), pipeline);
        Ok(())
    }

    /// The cached simulate pipeline for `key`, if it has been built (via
    /// [`ensure_sim_variant`](Self::ensure_sim_variant) or the eager base variant
    /// in [`new`](Self::new)). Used by the orchestrator and the multi-frame GPU
    /// test to pick the variant for [`record_emitter_frame`](Self::record_emitter_frame).
    pub fn sim_pipeline(&self, key: &ParticleVariantKey) -> Option<&acacia_gpu::api::ComputePipeline> {
        self.sim_pipelines.get(key)
    }

    /// Record one emitter's per-frame **spawn -> simulate -> reset -> compact**
    /// dispatch sequence into `encoder`, binding `buffers` and the already-filled
    /// `params_buffer`.
    ///
    /// This is the single source of truth for the production per-frame compute
    /// dispatch. The current downlevel hardware contract builds the registered
    /// shader variants and entry points, but does not execute this orchestration
    /// path or claim a multi-frame result.
    ///
    /// ## Single-buffered, in-place, persistent (W4/G1 + W1/W3)
    ///
    /// The spawn/sim/compact kernels each bind ONE `read_write` `particles` array
    /// and update it in place (the ping-pong `_read` buffer is never bound), so
    /// the live particle state and the `dead_indices` free list MUST persist
    /// unchanged across frames: this frame's spawn reclaims the slots last frame's
    /// compact pushed. Accordingly the buffers are **not** ping-ponged — there is
    /// no swap here or in the caller. (The spec §10 describes an A<->B ping-pong,
    /// but that assumes sim reads A and writes B via two bindings; these kernels
    /// are in-place, so a true ping-pong would need an extra per-frame read->write
    /// copy with no behavioral gain. The `ParticleGpuBuffers` A/B pair +
    /// `swap()`/`read_write()` are retained, still unit-tested, for a future
    /// ping-pong port, but this always operates on the same `write` buffer.)
    ///
    /// The reset is dispatched as one thread BETWEEN sim and compact: it zeroes
    /// `indirect_args.instance_count` (the atomic alive counter) AND the
    /// `dead_indices[0]` free-list count, so compact rebuilds a fresh, bounded
    /// free list each frame (W1). Same-pass dispatch order makes the reset's
    /// writes visible to the compact append.
    ///
    /// COMPILE-VERIFIED ONLY in production (needs a device to execute);
    /// HARDWARE-VERIFIED by the multi-frame test on a real adapter.
    /// `mesh_triangles` is the read-only mesh-surface triangle buffer bound at
    /// `@group(0) @binding(3)` of the spawn kernel. For a `MeshSurface` emitter it
    /// is the cached packed [`MeshTriangleGpu`](crate::shape::MeshTriangleGpu)
    /// buffer for that mesh; for every other shape it is a 1-element dummy (the
    /// kernel never reads it when `params.mesh_triangle_count == 0`). Binding it
    /// unconditionally keeps the spawn bind-group LAYOUT uniform across shapes.
    #[allow(clippy::too_many_arguments)]
    pub fn record_emitter_frame(
        &self,
        gpu: &GpuDevice,
        encoder: &mut acacia_gpu::api::CommandEncoder,
        buffers: &crate::gpu::ParticleGpuBuffers,
        params_buffer: &acacia_gpu::api::Buffer,
        mesh_triangles: &acacia_gpu::api::Buffer,
        luts_buffer: &acacia_gpu::api::Buffer,
        sim_pipeline: &acacia_gpu::api::ComputePipeline,
        spawn_count: u32,
        capacity: u32,
    ) -> Result<(), GpuError> {
        // Always the same in-place particle buffer (no ping-pong; see above).
        let (_read, write) = buffers.read_write();
        let particle_buffer = write.clone();

        let spawn_groups = dispatch_size(spawn_count, WORKGROUP_SIZE);
        let sim_groups = dispatch_size(capacity, WORKGROUP_SIZE);
        let compact_groups = dispatch_size(capacity, WORKGROUP_SIZE);

        let spawn_bg = gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("acacia.particles.gpu.spawn_bg"),
            layout: &self.spawn_layout,
            entries: &[
                bind(0, params_buffer),
                bind(1, &particle_buffer),
                bind(2, &buffers.dead_indices),
                bind(3, mesh_triangles),
            ],
        })?;
        let sim_bg = gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("acacia.particles.gpu.sim_bg"),
            layout: &self.sim_layout,
            entries: &[
                bind(0, params_buffer),
                bind(1, &particle_buffer),
                bind(2, luts_buffer),
            ],
        })?;
        let compact_bg = gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("acacia.particles.gpu.compact_bg"),
            layout: &self.compact_layout,
            entries: &[
                bind(0, params_buffer),
                bind(1, &particle_buffer),
                bind(2, &buffers.alive_indices),
                bind(3, &buffers.dead_indices),
                bind(4, &buffers.indirect_args),
            ],
        })?;

        let mut pass = encoder.begin_compute_pass(&acacia_gpu::api::ComputePassDescriptor {
            label: Some("acacia.particles.gpu.spawn_sim_compact"),
            timestamp_writes: None,
        });
        if spawn_groups > 0 {
            // spawn: pop free slots built by LAST frame's compact, init particles.
            pass.set_pipeline(&self.spawn_pipeline);
            pass.set_bind_group(0, &spawn_bg, &[]);
            pass.dispatch_workgroups(spawn_groups, 1, 1);
        }
        if sim_groups > 0 {
            // simulate: age + integrate in place, mark expired slots dead.
            pass.set_pipeline(sim_pipeline);
            pass.set_bind_group(0, &sim_bg, &[]);
            pass.dispatch_workgroups(sim_groups, 1, 1);
        }
        // reset (1 thread): zero instance_count AND dead_indices[0] BEFORE the
        // per-slot append, so compact rebuilds a fresh, bounded free list (W1).
        pass.set_pipeline(&self.compact_reset_pipeline);
        pass.set_bind_group(0, &compact_bg, &[]);
        pass.dispatch_workgroups(1, 1, 1);
        if compact_groups > 0 {
            // compact: append alive slots to alive_indices (++instance_count),
            // push dead slots onto the rebuilt free list for next frame's spawn.
            pass.set_pipeline(&self.compact_pipeline);
            pass.set_bind_group(0, &compact_bg, &[]);
            pass.dispatch_workgroups(compact_groups, 1, 1);
        }
        Ok(())
    }
}
