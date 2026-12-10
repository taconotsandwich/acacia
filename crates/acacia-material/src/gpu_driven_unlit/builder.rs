use super::*;

#[cfg(test)]
#[path = "../tests/gpu_driven_unlit/builder/mod.rs"]
mod tests;

/// Production toggle for routing the live unlit forward pass through the
/// GPU-driven batch path. Standing in for a render-wide config flag (the engine
/// has no `RenderConfig` resource yet), this is the `gpu_driven_unlit: bool`
/// the slice-1 design calls for. It defaults to **on**: when present-and-enabled
/// (or absent, which the caller may treat as the default) the unlit batch
/// builder runs and the GPU-driven branch fires for eligible draws; when
/// disabled, the legacy per-entity unlit draw loop runs unchanged.
#[derive(Clone, Copy, Debug)]
pub struct GpuDrivenUnlitConfig {
    /// Whether eligible unlit opaque draws route through the GPU-driven batch
    /// path. `true` by default.
    pub enabled: bool,
}

impl Default for GpuDrivenUnlitConfig {
    fn default() -> Self {
        Self { enabled: true }
    }
}

impl Resource for GpuDrivenUnlitConfig {}

/// One eligible unlit draw the batch builder can fold into the GPU-driven path.
///
/// Mirrors the fields the legacy unlit draw loop consumes per command, reduced
/// to exactly what the GPU-driven path needs: where the mesh geometry lives
/// (`mesh_id` keys the unified-buffer dedup; `gpu_mesh` sources the bytes), the
/// world placement + bounds (for the per-instance record the cull tests), and
/// the material identity (`material_key` keys the bindless-slot dedup;
/// `albedo_texture` is the texture registered at that slot; `params` is the
/// per-material record uploaded at that slot). The bindless fragment derives
/// the colour from `params` per-instance, exactly as the legacy shader does
/// from the group-3 uniform -- so any opaque base_color / tiling / offset /
/// alpha-cutoff is reproduced without the per-batch neutral-uniform constraint.
#[derive(Clone, Debug)]
pub struct UnlitBatchInput {
    /// Stable key identifying the mesh asset (its `AssetId` bits in production).
    /// Two inputs sharing this key share a batch.
    pub mesh_key: u64,
    /// The mesh's GPU buffers + counts, used to source geometry for the unified
    /// vertex/index buffers.
    pub gpu_mesh: GpuMesh,
    /// World-space bounding sphere centre (for the cull's frustum test).
    pub bounds_center: [f32; 3],
    /// World-space bounding sphere radius (for the cull's frustum test).
    pub bounds_radius: f32,
    /// Per-instance model matrix (column-major), as the legacy draw would use.
    pub model_matrix: [[f32; 4]; 4],
    /// Previous rendered model matrix from the shared object history.
    pub previous_model_matrix: [[f32; 4]; 4],
    /// Stable key identifying the material. Two inputs sharing this key share a
    /// bindless slot (and thus an albedo texture + params record).
    pub material_key: u64,
    /// The material's albedo texture handle, registered into the bindless array
    /// at this material's slot. `None` for a no-texture material
    /// (`params.has_texture == 0`): the slot is left to the white fallback in
    /// the texture array and the fragment never samples it (the `has_texture`
    /// gate skips the sample), exactly like the legacy non-bindless path.
    pub albedo_texture: Option<GpuTextureId>,
    /// The material's per-slot params (base_color / tiling / offset /
    /// alpha_cutoff / has_texture), uploaded into the bindless params storage
    /// buffer at this material's slot and read per-instance by the fragment.
    pub params: MaterialParams,
}

/// The GPU-driven batch resources produced from a set of eligible unlit draws.
///
/// Insert [`gpu_driven_draw`], [`multi_batch_args`], [`instances`], and
/// [`bindless_textures`] into the world, schedule a frustum-only
/// `GpuCullFeature` configured from [`cull`], and the existing
/// `OpaqueUnlitFeature` GPU-driven branch will draw every batched instance in a
/// single `multi_draw_indexed_indirect`, sampling per-instance albedo from the
/// bindless array.
pub struct UnlitBatches {
    /// Opt-in gate carrying the unified vertex/index buffers + batch count.
    pub gpu_driven_draw: GpuDrivenDraw,
    /// Per-batch indirect-args template (index_count / first_index /
    /// base_vertex / first_instance). `instance_count` is zeroed by the cull.
    pub multi_batch_args: MultiBatchArgs,
    /// Per-instance records, `mesh_id = batch index`, `material_id = bindless
    /// slot`, partitioned by the batch builder's push order.
    pub instances: InstanceBuffer,
    /// Bindless albedo registry with each distinct material at its slot and a
    /// built bind group (rebuilt against a white fallback).
    pub bindless_textures: BindlessTextures,
    /// Cull configuration (`batch_count`, `max_per_batch`) for the frustum-only
    /// `GpuCullFeature` the caller schedules.
    pub cull: MultiBatchCull,
    /// Number of distinct `(mesh, material)` batches.
    pub batch_count: u32,
    /// Indices (into the caller's input list) of draws that were NOT eligible
    /// for the GPU-driven path and must stay in the legacy unlit list.
    pub ineligible: Vec<usize>,
}

/// True when `mesh` uses the vertex layout the unlit pipeline's vertex buffer
/// expects. The GPU-driven path binds the unified buffer to the canonical
/// `PositionNormalUv` layout, so a mesh in any other format cannot be batched
/// (it stays on the legacy path, which sets its own per-draw vertex buffer).
fn is_eligible_format(mesh: &GpuMesh) -> bool {
    mesh.vertex_format == MeshVertexAttributes::PositionNormalUv
}

/// Dense first-appearance index for batch/material keys.
///
/// The ordered `keys` vec is the deterministic contract: first appearance gets
/// 0, then 1, and repeats return the prior index. The hash map avoids the old
/// linear `Vec::position` scan for every eligible draw.
pub(super) struct DedupIndex<T> {
    keys: Vec<T>,
    indices: HashMap<T, u32>,
}

impl<T> DedupIndex<T>
where
    T: Copy + Eq + Hash,
{
    pub(super) fn with_capacity(capacity: usize) -> Self {
        Self {
            keys: Vec::with_capacity(capacity),
            indices: HashMap::with_capacity(capacity),
        }
    }

    pub(super) fn index(&mut self, key: T) -> (u32, bool) {
        if let Some(&index) = self.indices.get(&key) {
            return (index, false);
        }

        let index = self.keys.len() as u32;
        self.keys.push(key);
        self.indices.insert(key, index);
        (index, true)
    }
}

/// The material-kind-agnostic GPU-driven batch resources produced from a set of
/// eligible [`UnlitBatchInput`]s: the concatenated geometry, the per-instance /
/// bindless / indirect-args resources, and the cull parameters. Both the unlit
/// ([`build_unlit_batches`]) and lit
/// ([`crate::gpu_driven_lit::build_lit_batches`]) builders are thin wrappers that
/// run [`build_batch_resources`] and package these pieces into their own gate
/// type ([`GpuDrivenDraw`] vs `LitGpuDrivenDraw`) -- the grouping, geometry
/// concatenation, bindless registry, and per-batch `visible_indices` segmenting
/// are identical for both (an instance's albedo + per-material params, including
/// `shininess`, come from the same [`BindlessTextures`] regardless of the
/// fragment shader that reads them).
pub(crate) struct BatchResources {
    pub unified_vertex: GpuBufferId,
    pub unified_index: GpuBufferId,
    pub batch_count: u32,
    pub instances: InstanceBuffer,
    pub bindless_textures: BindlessTextures,
    pub args: Vec<DrawIndexedIndirectArgs>,
    pub cull: MultiBatchCull,
    pub ineligible: Vec<usize>,
}

/// Build the material-kind-agnostic GPU-driven batch resources from `inputs`.
///
/// Groups eligible inputs by `(mesh_key, material_key)`; each distinct pair is
/// one batch (one `multi_draw_indexed_indirect` sub-draw) and each distinct
/// `material_key` is one bindless slot. Returns `None` when no input is
/// eligible. `fallback_view` fills every unregistered bindless slot. The unified
/// vertex/index buffers are created in `buffers` and seeded from each batch
/// mesh's existing GPU buffers via `copy_buffer_to_buffer` (no CPU round-trip),
/// so the geometry is byte-identical to the legacy per-mesh geometry.
pub(crate) fn build_batch_resources(
    inputs: &[UnlitBatchInput],
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
    textures: &TextureStore,
    fallback_view: &acacia_gpu::api::TextureView,
    bindless_layout: &acacia_gpu::api::BindGroupLayout,
) -> Option<BatchResources> {
    // Partition into eligible / ineligible, preserving caller order.
    let mut eligible: Vec<(usize, &UnlitBatchInput)> = Vec::new();
    let mut ineligible: Vec<usize> = Vec::new();
    for (idx, input) in inputs.iter().enumerate() {
        if is_eligible_format(&input.gpu_mesh) {
            eligible.push((idx, input));
        } else {
            ineligible.push(idx);
        }
    }
    if eligible.is_empty() {
        return None;
    }

    // Assign a batch index per distinct (mesh_key, material_key) and a bindless
    // slot per distinct material_key. Order of first appearance is the assigned
    // index, so the layout is deterministic for a given input order.
    let mut batch_keys = DedupIndex::with_capacity(eligible.len());
    let mut material_keys = DedupIndex::with_capacity(eligible.len());

    // Per-batch geometry source (the GpuMesh whose bytes seed the unified
    // buffers) plus the running per-instance records.
    struct BatchGeom {
        gpu_mesh: GpuMesh,
    }
    let mut batch_geom: Vec<BatchGeom> = Vec::new();
    let mut instances = InstanceBuffer::with_capacity(eligible.len() as u32);
    // Bindless registry: one slot per distinct material.
    let mut bindless = BindlessTextures::new(gpu, bindless_layout).ok()?;

    for (_idx, input) in &eligible {
        let (batch, new_batch) = batch_keys.index((input.mesh_key, input.material_key));
        let (slot, _) = material_keys.index(input.material_key);
        // Register this material's albedo + params at its slot (idempotent on
        // repeat: same material_key => same slot => same texture + params).
        if new_batch {
            batch_geom.push(BatchGeom {
                gpu_mesh: input.gpu_mesh.clone(),
            });
        }
        if let Some(albedo) = input.albedo_texture {
            bindless.register(slot, albedo, textures);
        }
        bindless.register_params(slot, input.params);

        instances.push(InstanceData {
            model_matrix: input.model_matrix,
            previous_model_matrix: input.previous_model_matrix,
            bounds_center: input.bounds_center,
            bounds_radius: input.bounds_radius,
            mesh_id: batch,
            material_id: slot,
            entity_index: 0,
            lod_level: 0,
            crossfade_factor: 0.0,
            gi_index: 0,
            layer_mask: 0,
            _padding: 0.0,
        });
    }

    let batch_count = batch_geom.len() as u32;
    bindless.rebuild_bind_group(gpu, fallback_view).ok()?;

    // Per-batch `visible_indices` segment size. The cull writes a surviving
    // instance to `visible_indices[batch * max_per_batch + local]`, so each
    // batch must own a segment large enough for its worst case. Since every
    // eligible instance could (in the degenerate case) land in a single batch,
    // sizing the segment to the eligible-instance count guarantees no batch
    // overflows into the next. Rounding it up keeps every segment at a
    // storage offset the draw can bind it at.
    let max_per_batch = (eligible.len() as u32)
        .max(1)
        .next_multiple_of(acacia_render3d::CULL_SEGMENT_INSTANCES);

    // Concatenate the batch meshes into one unified vertex buffer and one
    // unified index buffer. Bytes are copied from each batch mesh's existing
    // GPU buffers, so the unified geometry is byte-identical to the legacy
    // per-mesh geometry. Record each batch's base_vertex / first_index /
    // index_count for its DrawIndexedIndirectArgs template.
    let vertex_stride = SURFACE_VERTEX_STRIDE;
    let index_stride: u64 = 4; // u32 indices
    let total_vertex_bytes: u64 = batch_geom
        .iter()
        .map(|b| u64::from(b.gpu_mesh.vertex_count) * vertex_stride)
        .sum();
    let total_index_bytes: u64 = batch_geom
        .iter()
        .map(|b| u64::from(b.gpu_mesh.index_count) * index_stride)
        .sum();

    let unified_vertex = buffers.create(
        gpu,
        &acacia_rhi::BufferDescriptor::labeled(
            "gpu_driven_unified_vertex",
            total_vertex_bytes.max(vertex_stride),
            acacia_rhi::BufferUsages::VERTEX | acacia_rhi::BufferUsages::COPY_DST,
        ),
    );
    let unified_index = buffers.create(
        gpu,
        &acacia_rhi::BufferDescriptor::labeled(
            "gpu_driven_unified_index",
            total_index_bytes.max(index_stride),
            acacia_rhi::BufferUsages::INDEX | acacia_rhi::BufferUsages::COPY_DST,
        ),
    );

    let mut args: Vec<DrawIndexedIndirectArgs> = Vec::with_capacity(batch_geom.len());
    {
        let Ok(dst_vertex) = buffers.get(unified_vertex) else {
            return None;
        };
        let dst_vertex = dst_vertex.clone();
        let Ok(dst_index) = buffers.get(unified_index) else {
            return None;
        };
        let dst_index = dst_index.clone();

        let mut encoder = gpu.create_command_encoder(&acacia_gpu::api::CommandEncoderDescriptor {
            label: Some("gpu_driven_unify"),
        });
        let mut base_vertex: i32 = 0;
        let mut first_index: u32 = 0;
        let mut vertex_offset: u64 = 0;
        let mut index_offset: u64 = 0;
        for geom in &batch_geom {
            let vbytes = u64::from(geom.gpu_mesh.vertex_count) * vertex_stride;
            let ibytes = u64::from(geom.gpu_mesh.index_count) * index_stride;
            if vbytes > 0 {
                let Ok(src_v) = buffers.get(geom.gpu_mesh.vertex_buffer) else {
                    return None;
                };
                encoder.copy_buffer_to_buffer(src_v, 0, &dst_vertex, vertex_offset, vbytes);
            }
            if ibytes > 0 {
                let Ok(src_i) = buffers.get(geom.gpu_mesh.index_buffer) else {
                    return None;
                };
                encoder.copy_buffer_to_buffer(src_i, 0, &dst_index, index_offset, ibytes);
            }
            args.push(DrawIndexedIndirectArgs {
                index_count: geom.gpu_mesh.index_count,
                instance_count: 0,
                first_index,
                base_vertex,
                // The cull pass starts each batch at its segment.
                first_instance: 0,
            });
            base_vertex += geom.gpu_mesh.vertex_count as i32;
            first_index += geom.gpu_mesh.index_count;
            vertex_offset += vbytes;
            index_offset += ibytes;
        }
        gpu.submit(encoder.finish()).ok()?;
    }

    Some(BatchResources {
        unified_vertex,
        unified_index,
        batch_count,
        instances,
        bindless_textures: bindless,
        args,
        cull: MultiBatchCull {
            batch_count,
            max_per_batch,
        },
        ineligible,
    })
}

/// Build the GPU-driven unlit batch resources from `inputs`.
///
/// Groups eligible inputs by `(mesh_key, material_key)`; each distinct pair is
/// one batch (one `multi_draw_indexed_indirect` sub-draw) and each distinct
/// `material_key` is one bindless slot. Returns `None` when no input is
/// eligible (the caller then runs the pure legacy path). `fallback_view` fills
/// every unregistered bindless slot (typically a 1x1 white texture's view).
///
/// The unified vertex/index buffers are created in `buffers`; their bytes are
/// copied from each batch mesh's existing GPU buffers via `copy_buffer_to_buffer`
/// (no CPU round-trip), so the geometry is exactly what the legacy draw uses.
impl BatchResources {
    pub(crate) fn multi_batch_draw(&self) -> MultiBatchDraw {
        MultiBatchDraw {
            vertex_buffer: self.unified_vertex,
            index_buffer: self.unified_index,
            cull: self.cull,
        }
    }
}

pub fn build_unlit_batches(
    inputs: &[UnlitBatchInput],
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
    textures: &TextureStore,
    fallback_view: &acacia_gpu::api::TextureView,
    bindless_layout: &acacia_gpu::api::BindGroupLayout,
) -> Option<UnlitBatches> {
    let res = build_batch_resources(inputs, gpu, buffers, textures, fallback_view, bindless_layout)?;
    let batches = Some(res.multi_batch_draw());
    Some(UnlitBatches {
        gpu_driven_draw: GpuDrivenDraw { enabled: true, batches },
        multi_batch_args: MultiBatchArgs { args: res.args },
        instances: res.instances,
        bindless_textures: res.bindless_textures,
        cull: res.cull,
        batch_count: res.batch_count,
        ineligible: res.ineligible,
    })
}

impl UnlitBatches {
    /// The unified vertex buffer handle (or `None` if somehow homogeneous).
    pub fn vertex_buffer(&self) -> Option<GpuBufferId> {
        self.gpu_driven_draw.batches.as_ref().map(|b| b.vertex_buffer)
    }

    /// The unified index buffer handle.
    pub fn index_buffer(&self) -> Option<GpuBufferId> {
        self.gpu_driven_draw.batches.as_ref().map(|b| b.index_buffer)
    }

    /// The minimum `GpuCullFeature::max_instances` the caller must use so every
    /// batch's `visible_indices` segment (`batch * max_per_batch + local`) fits
    /// in the cull's output buffer. Equals `batch_count * max_per_batch`. The
    /// caller should also ensure this is `>= instances.len()` for the
    /// instance_data buffer; with `max_per_batch >= instance count` and
    /// `batch_count >= 1`, that always holds.
    pub fn required_cull_capacity(&self) -> u32 {
        self.cull.batch_count.saturating_mul(self.cull.max_per_batch).max(1)
    }
}
