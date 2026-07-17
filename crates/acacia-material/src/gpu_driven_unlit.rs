//! Production "unlit batch builder" + live wiring for the GPU-driven unlit
//! forward pass.
//!
//! The homogeneous (#4), multi-mesh (#5), and bindless (#15) GPU-driven draw
//! branches already live in [`crate::features::OpaqueUnlitFeature`]; they fire
//! when the opt-in resources ([`GpuDrivenDraw`], [`BindlessDraw`],
//! [`acacia_render::MultiBatchArgs`], [`BindlessTextures`]) are present and the
//! GPU culling buffers exist in the graph. What was missing was a *producer*:
//! something that takes a real scene's visible unlit draws and populates those
//! inputs. This module is that producer, in two layers:
//!
//! * [`build_unlit_batches`] — the pure batch builder (slice 1): given a set of
//!   [`UnlitBatchInput`]s it concatenates geometry, builds the per-instance /
//!   bindless / indirect-args resources, and reports the cull parameters.
//! * [`build_gpu_driven_unlit_batches`] + [`UnlitGpuCullFeature`] — the live
//!   wiring (slices 2 + 3): a PreRender system gathers the frame's visible unlit
//!   opaque draws from the real ECS world, runs [`build_unlit_batches`] (which
//!   partitions them into eligible batches + ineligible leftovers), publishes
//!   the resources (gated default-on via [`GpuDrivenUnlitConfig`]), and removes
//!   only the eligible commands from `draw_lists.unlit` so the ineligible ones
//!   stay on the legacy path; the feature schedules the frustum-only cull when
//!   those resources exist. The eligible draws then go GPU-driven while the
//!   ineligible "leftovers" render via the legacy loop **in the same unlit
//!   forward pass** (slice 3 coexistence). When nothing is eligible (or routing
//!   is disabled) the producer publishes nothing and leaves the whole list, so
//!   the legacy unlit pipeline stays byte-for-byte identical.
//!
//! [`build_unlit_batches`] groups the eligible visible unlit opaque draws by
//! `(mesh asset id, material albedo texture)` and, for each distinct
//! `(mesh, material)` batch, builds:
//!
//! * a unified vertex buffer + unified index buffer concatenating the batch
//!   meshes' geometry (sourced from the per-mesh GPU buffers), recording each
//!   batch's `base_vertex` / `first_index` / `index_count`;
//! * a per-batch [`InstanceData`] record set where each instance's `mesh_id`
//!   is its *batch index* (so the multi-batch cull routes it to the right
//!   sub-draw) and `material_id` is its *bindless slot* (so the bindless
//!   fragment shader samples the right albedo);
//! * the [`MultiBatchArgs`] template (per-batch `index_count` / `first_index` /
//!   `base_vertex`, plus `first_instance = batch * max_per_batch` so the
//!   per-batch `visible_indices` segments never overlap);
//! * a [`BindlessTextures`] registry holding each distinct material's albedo at
//!   its bindless slot, rebuilt against a white fallback.
//!
//! The result ([`UnlitBatches`]) carries those resources plus the per-batch
//! culling parameters ([`acacia_render::MultiBatchCull`]) the caller feeds to a
//! frustum-only [`acacia_render::gpu_cull::GpuCullFeature`]. Inserting the
//! returned resources into the world and scheduling that cull feature makes the
//! existing GPU-driven draw branch fire and reproduce the legacy image.
//!
//! Eligibility is intentionally narrow for slice 1: only **opaque** unlit draws
//! whose mesh uses the [`VertexFormat::PositionNormalUv`] layout the unlit
//! pipeline's vertex buffer expects, and whose albedo texture handle is known,
//! are batched. Everything else is reported back in
//! [`UnlitBatches::ineligible`] so the caller can leave those commands in the
//! legacy unlit draw list. With nothing eligible the builder returns `None` and
//! the caller runs the pure legacy path.

use acacia_ecs::{GlobalTransform3D, Resource, World};
use acacia_gpu::{
    BindGroupHandle, BufferHandle, BufferStore, GpuDevice, TextureHandle, TextureStore,
};
use acacia_mesh::{VertexFormat, SURFACE_VERTEX_STRIDE};
use acacia_render::components::{MeshFilter, MeshRenderer};
use acacia_render::feature::RenderFeature;
use acacia_render::gpu_cull::{GpuCullFeature, MultiBatchCull};
use acacia_render::gpu_mesh::GpuMesh;
use acacia_render::graph::RenderGraph;
use acacia_render::lod::LodIndex;
use acacia_render::visibility::{bounding_sphere, VisibilityBitset};
use acacia_render::{
    DrawIndexedIndirectArgs, InstanceBuffer, InstanceData, MeshGpuStore, MultiBatchArgs,
};
use glam::Mat4;
use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use crate::bindless::{BindlessTextures, MaterialParams};
use crate::draw::{
    BindlessDraw, DefaultMaterialBindGroups, DrawLists, GpuDrivenDraw, MaterialBindGroupStore,
    MultiBatchDraw,
};
use crate::material::{
    AlphaMode, MaterialPassMask, MaterialPipelineKind, MaterialStore, TextureSampler,
};
use crate::unlit::UnlitMaterial;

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
    /// Stable key identifying the material. Two inputs sharing this key share a
    /// bindless slot (and thus an albedo texture + params record).
    pub material_key: u64,
    /// The material's albedo texture handle, registered into the bindless array
    /// at this material's slot. `None` for a no-texture material
    /// (`params.has_texture == 0`): the slot is left to the white fallback in
    /// the texture array and the fragment never samples it (the `has_texture`
    /// gate skips the sample), exactly like the legacy non-bindless path.
    pub albedo_texture: Option<TextureHandle>,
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
    mesh.vertex_format == VertexFormat::PositionNormalUv
}

/// Dense first-appearance index for batch/material keys.
///
/// The ordered `keys` vec is the deterministic contract: first appearance gets
/// 0, then 1, and repeats return the prior index. The hash map avoids the old
/// linear `Vec::position` scan for every eligible draw.
struct DedupIndex<T> {
    keys: Vec<T>,
    indices: HashMap<T, u32>,
}

impl<T> DedupIndex<T>
where
    T: Copy + Eq + Hash,
{
    fn with_capacity(capacity: usize) -> Self {
        Self {
            keys: Vec::with_capacity(capacity),
            indices: HashMap::with_capacity(capacity),
        }
    }

    fn index(&mut self, key: T) -> (u32, bool) {
        if let Some(&index) = self.indices.get(&key) {
            return (index, false);
        }

        let index = self.keys.len() as u32;
        self.keys.push(key);
        self.indices.insert(key, index);
        (index, true)
    }

    #[cfg(test)]
    fn keys(&self) -> &[T] {
        &self.keys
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
    pub unified_vertex: BufferHandle,
    pub unified_index: BufferHandle,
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
    fallback_view: &wgpu::TextureView,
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
    let mut bindless = BindlessTextures::new(gpu);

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
            bounds_center: input.bounds_center,
            bounds_radius: input.bounds_radius,
            mesh_id: batch,
            material_id: slot,
            entity_index: 0,
            lod_level: 0,
            crossfade_factor: 0.0,
            _padding: [0.0; 3],
        });
    }

    let batch_count = batch_geom.len() as u32;
    bindless.rebuild_bind_group(gpu, fallback_view);

    // Per-batch `visible_indices` segment size. The cull writes a surviving
    // instance to `visible_indices[batch * max_per_batch + local]`, so each
    // batch must own a segment large enough for its worst case. Since every
    // eligible instance could (in the degenerate case) land in a single batch,
    // sizing the segment to the eligible-instance count guarantees no batch
    // overflows into the next, while keeping the buffer as small as the scene
    // allows.
    let max_per_batch = (eligible.len() as u32).max(1);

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
        &acacia_gpu::BufferDescriptor {
            label: "gpu_driven_unified_vertex",
            size: total_vertex_bytes.max(vertex_stride),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        },
    );
    let unified_index = buffers.create(
        gpu,
        &acacia_gpu::BufferDescriptor {
            label: "gpu_driven_unified_index",
            size: total_index_bytes.max(index_stride),
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
        },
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

        let mut encoder = gpu
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("gpu_driven_unify"),
            });
        let mut base_vertex: i32 = 0;
        let mut first_index: u32 = 0;
        let mut vertex_offset: u64 = 0;
        let mut index_offset: u64 = 0;
        for (b, geom) in batch_geom.iter().enumerate() {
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
                first_instance: b as u32 * max_per_batch,
            });
            base_vertex += geom.gpu_mesh.vertex_count as i32;
            first_index += geom.gpu_mesh.index_count;
            vertex_offset += vbytes;
            index_offset += ibytes;
        }
        gpu.submit(encoder.finish());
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
pub fn build_unlit_batches(
    inputs: &[UnlitBatchInput],
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
    textures: &TextureStore,
    fallback_view: &wgpu::TextureView,
) -> Option<UnlitBatches> {
    let res = build_batch_resources(inputs, gpu, buffers, textures, fallback_view)?;
    Some(UnlitBatches {
        gpu_driven_draw: GpuDrivenDraw {
            enabled: true,
            batches: Some(MultiBatchDraw {
                vertex_buffer: res.unified_vertex,
                index_buffer: res.unified_index,
                batch_count: res.batch_count,
            }),
        },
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
    pub fn vertex_buffer(&self) -> Option<BufferHandle> {
        self.gpu_driven_draw
            .batches
            .as_ref()
            .map(|b| b.vertex_buffer)
    }

    /// The unified index buffer handle.
    pub fn index_buffer(&self) -> Option<BufferHandle> {
        self.gpu_driven_draw
            .batches
            .as_ref()
            .map(|b| b.index_buffer)
    }

    /// The minimum `GpuCullFeature::max_instances` the caller must use so every
    /// batch's `visible_indices` segment (`batch * max_per_batch + local`) fits
    /// in the cull's output buffer. Equals `batch_count * max_per_batch`. The
    /// caller should also ensure this is `>= instances.len()` for the
    /// instance_data buffer; with `max_per_batch = instance count` and
    /// `batch_count >= 1`, that always holds.
    pub fn required_cull_capacity(&self) -> u32 {
        self.cull
            .batch_count
            .saturating_mul(self.cull.max_per_batch)
            .max(1)
    }
}

/// Per-frame state published by [`build_gpu_driven_unlit_batches`] when the
/// live unlit forward pass is routed through the GPU-driven batch path this
/// frame. Carries the multi-batch cull parameters and the output-buffer
/// capacity a frustum-only `GpuCullFeature` needs.
///
/// Presence of this resource is the per-frame switch [`UnlitGpuCullFeature`]
/// reads to schedule the cull; **absent** (the default, and whenever routing
/// falls back to legacy) the cull feature adds nothing, so the live graph is
/// byte-for-byte the legacy graph.
#[derive(Clone, Copy, Debug)]
pub struct UnlitGpuDrivenState {
    /// Per-batch cull parameters (`batch_count`, `max_per_batch`).
    pub cull: MultiBatchCull,
    /// `GpuCullFeature::max_instances` sized so every batch's `visible_indices`
    /// segment fits (`required_cull_capacity()`, floored at 64 like the proof).
    pub max_instances: u32,
    /// A group-3 material bind group bound on the GPU-driven draw purely as a
    /// DUMMY to satisfy the bindless pipeline layout (which still lists the
    /// group-3 material layout for binding-index stability). The bindless
    /// fragment NO LONGER reads group 3 -- it derives `base_color` / `tiling` /
    /// `offset` / `alpha_cutoff` / `has_texture` per-instance from the group-5
    /// `MaterialParams` storage buffer -- so any valid material bind group works
    /// here and it need NOT be neutral. Captured by the producer from any
    /// eligible command (whose bind group is guaranteed to exist) before that
    /// command is removed from `draw_lists.unlit`.
    pub representative_material_bg: BindGroupHandle,
}

impl Resource for UnlitGpuDrivenState {}

/// Maps `entity_index` -> bindless material slot for the unlit draws routed
/// through the GPU-driven path this frame.
///
/// The generic instance buffer packs a content-hash discriminator into
/// `InstanceData::material_id` (see `instance_data_for_command`), but the
/// bindless unlit fragment indexes the dense `material_params` / bindless-texture
/// arrays by that field. `build_gpu_driven_unlit_batches` assigns those dense
/// slots, so it publishes this map and the camera collect rewrites the eligible
/// instances' `material_id` to their slot (via [`InstanceBuffer::remap_material_ids`])
/// before uploading `instance_data`. Absent whenever routing falls back to legacy.
#[derive(Clone, Debug, Default)]
pub struct BindlessInstanceSlots(pub std::collections::HashMap<u32, u32>);

impl Resource for BindlessInstanceSlots {}

/// Frustum-only multi-batch GPU cull for the live unlit forward pass.
///
/// A thin scheduler that, when [`UnlitGpuDrivenState`] is present this frame,
/// delegates to a frustum-only [`GpuCullFeature`] configured from it (so the
/// existing `gpu_cull` compute passes produce `instance_data` /
/// `visible_instances` / `indirect_args` for the `OpaqueUnlitFeature`
/// GPU-driven branch). When the resource is **absent** the feature adds nothing
/// to the graph, leaving the legacy pipeline byte-identical. Kept as a separate
/// feature (rather than a field on `GpuCullFeature`) so every existing
/// `GpuCullFeature` call site and its golden tests stay untouched.
pub struct UnlitGpuCullFeature;

impl RenderFeature for UnlitGpuCullFeature {
    fn id(&self) -> &'static str {
        "acacia::unlit_gpu_cull"
    }

    fn name(&self) -> &str {
        "Unlit GPU Cull"
    }

    fn description(&self) -> &str {
        "Frustum-only multi-batch GPU cull feeding the GPU-driven unlit forward pass"
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let Some(state) = world.get_resource::<UnlitGpuDrivenState>() else {
            // No GPU-driven unlit batches this frame: add nothing. The graph is
            // byte-for-byte the legacy graph.
            return;
        };
        GpuCullFeature {
            max_instances: state.max_instances,
            hiz_enabled: false,
            multi_batch: Some(state.cull),
            two_phase: None,
        }
        .build(graph, world);
    }
}

/// Collapse a 16-byte UUID into a stable 64-bit batch/material key. Hashing the
/// full bytes (rather than truncating to 64 bits) keeps distinct meshes /
/// materials in distinct batches; two inputs share a batch only when their
/// source UUIDs are identical.
fn stable_key(bytes: &[u8; 16]) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

/// True when this unlit material's alpha mode renders on a GPU-driven-compatible
/// pipeline. The GPU-driven (and bindless) pipelines are built with
/// `depth_write_enabled: true` and `blend: None` -- exactly the legacy
/// `opaque_pipeline` and `cutoff_pipeline` states (which are identical to each
/// other; the cutoff discard happens in the fragment from the per-material
/// `alpha_cutoff`). So **opaque and cutoff** unlit draws are raster-equivalent
/// on the GPU-driven path and are eligible. **Blend** is NOT: it needs the
/// alpha-blending `blend_pipeline` + the depth-sorted transparent pass, which
/// the GPU-driven path does not provide, so blend draws stay on the legacy
/// (here: transparent) path.
///
/// Per-material `base_color` / `tiling` / `offset` / `alpha_cutoff` are now
/// reproduced byte-identically via the group-5 `MaterialParams` storage buffer,
/// so they no longer constrain eligibility (the old neutral-uniform gate is
/// gone).
fn is_gpu_driven_alpha_mode(material: &UnlitMaterial) -> bool {
    matches!(
        material.alpha_mode,
        AlphaMode::Opaque | AlphaMode::Cutoff(_)
    )
}

/// True when the bindless pipeline reproduces every authored property of this
/// material. It has one repeat+linear sampler for the whole texture array, its
/// per-material params do not carry UV rotation or runtime textures, and its
/// raster state always culls back faces. Authored deviations stay on the legacy
/// path, which binds the complete material state.
fn is_bindless_material_compatible(material: &UnlitMaterial) -> bool {
    material.base_color_sampler == TextureSampler::default()
        && material.uv_rotation == 0.0
        && !material.double_sided
        && material.albedo_runtime_texture.is_none()
}

/// Read-only LOD-aware lookup of the GPU mesh `collect_draw_lists` already
/// uploaded for this entity this frame. Mirrors `resolve_lod_gpu_mesh`'s
/// selection (LOD slot, then primary fallback) without mutating the store.
fn cached_lod_gpu_mesh(
    mesh_filter: &MeshFilter,
    level: u8,
    mesh_gpu_store: &MeshGpuStore,
) -> Option<GpuMesh> {
    let selected = mesh_filter.lod_mesh(level);
    if let Some(mesh) = mesh_gpu_store.get(selected.id()) {
        return Some(mesh.clone());
    }
    mesh_gpu_store.get(mesh_filter.mesh.id()).cloned()
}

/// PreRender (exclusive) producer for the live GPU-driven unlit forward pass.
///
/// When [`GpuDrivenUnlitConfig`] is enabled, this gathers the frame's *visible
/// unlit opaque* draws, calls [`build_unlit_batches`] (which **partitions** them
/// into eligible batches + an `ineligible` leftover list), and -- when at least
/// one draw is eligible -- publishes the GPU-driven resources ([`GpuDrivenDraw`],
/// [`MultiBatchArgs`], [`BindlessTextures`], [`BindlessDraw`], the per-batch
/// [`InstanceBuffer`], and [`UnlitGpuDrivenState`]). It then **removes only the
/// eligible commands** from `draw_lists.unlit`, leaving the ineligible
/// leftovers in the list. The `OpaqueUnlitFeature` GPU-driven branch draws the
/// eligible batches in one `multi_draw_indexed_indirect` and then falls through
/// to the legacy per-entity loop, which now iterates only those leftovers, so
/// eligible (GPU-driven) and ineligible (legacy) unlit draws **coexist** in one
/// forward pass.
///
/// Falls back to the **pure legacy** path (removing any stale GPU-driven
/// resources and leaving the whole `draw_lists.unlit` intact, so the graph is
/// byte-identical) whenever:
///   * the config is absent or disabled, or
///   * there are no visible non-transparent unlit draws, or
///   * none of them is eligible (`build_unlit_batches` returns `None`), or
///   * a GPU resource needed to build the batches is unavailable, or
///   * a group-3 dummy material bind group cannot be resolved from an eligible
///     command (so the GPU-driven draw could not satisfy its pipeline layout).
///
/// Eligibility per draw: an [`UnlitMaterial`] whose alpha mode renders on the
/// GPU-driven pipeline (opaque OR cutoff -- see [`is_gpu_driven_alpha_mode`];
/// blend stays transparent), a `PositionNormalUv` mesh (enforced in
/// [`build_unlit_batches`]), a fully-uploaded albedo texture (or no texture,
/// `has_texture = 0`), and no per-entity vertex override. The per-material
/// `base_color` / `tiling` / `offset` / `alpha_cutoff` are reproduced exactly
/// via the group-5 `MaterialParams` storage buffer, so they no longer gate
/// eligibility. Because bindless uses one shared sampler and does not carry UV
/// rotation or runtime textures and always culls back faces, those settings
/// must remain at their defaults. Visible unlit draws that fail this test (e.g.
/// a blend material, an authored sampler or rotation, a runtime texture, a
/// double-sided material, a non-`PositionNormalUv` mesh, an unloaded albedo, or
/// a skinned override) are reported back in [`UnlitBatches::ineligible`] and
/// stay on the legacy path.
///
/// Runs after `collect_draw_lists` / `extract_instance_buffer` (it is exclusive,
/// so it observes their output) and before the render graph is built. It
/// overwrites the CPU [`InstanceBuffer`] with the per-batch records the cull
/// consumes; the GPU `InstanceGpuBuffer` other passes bind (and the legacy
/// leftover draws use at group 4) was already uploaded by
/// `prepare_instance_buffer` earlier in PreRender, so lit/PBR/stylized draws --
/// and the unlit leftovers -- are unaffected.
pub fn build_gpu_driven_unlit_batches(world: &mut World) {
    let enabled = world
        .get_resource::<GpuDrivenUnlitConfig>()
        .map(|c| c.enabled)
        .unwrap_or(false);
    if !enabled {
        clear_gpu_driven_unlit_resources(world);
        return;
    }

    // GPU-driven culling compacts draws into an INDIRECT args buffer and issues
    // multi-draw-indirect. Devices without the INDIRECT_EXECUTION downlevel flag
    // (e.g. the iOS Simulator) cannot allocate that buffer, so stay on the
    // legacy direct-draw path there.
    let supports_indirect = world
        .get_resource::<GpuDevice>()
        .map(|g| g.supports_multi_draw_indirect())
        .unwrap_or(false);
    if !supports_indirect {
        clear_gpu_driven_unlit_resources(world);
        return;
    }

    // Require the full GPU resource set + the populated draw list. Absent any of
    // them there is nothing to route; stay on the legacy path.
    let has_all = world.get_resource::<GpuDevice>().is_some()
        && world.get_resource::<BufferStore>().is_some()
        && world.get_resource::<TextureStore>().is_some()
        && world.get_resource::<MeshGpuStore>().is_some()
        && world.get_resource::<MaterialStore>().is_some()
        && world.get_resource::<MaterialBindGroupStore>().is_some()
        && world.get_resource::<DefaultMaterialBindGroups>().is_some()
        && world.get_resource::<VisibilityBitset>().is_some()
        && world.get_resource::<DrawLists>().is_some();
    if !has_all {
        clear_gpu_driven_unlit_resources(world);
        return;
    }

    // Gather ALL visible unlit opaque draws. `entity_indices[i]` is the
    // `DrawCommand::entity_index` of `inputs[i]`, so eligible inputs can be
    // mapped back to their commands in `draw_lists.unlit` after partitioning.
    let (inputs, entity_indices, any_unlit) = gather_live_unlit_draws(world);
    if !any_unlit || inputs.is_empty() {
        clear_gpu_driven_unlit_resources(world);
        return;
    }

    // Build the batches with the GPU stores checked out. `build_unlit_batches`
    // partitions `inputs` into eligible batches + an `ineligible` leftover list.
    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    let textures = world.remove_resource::<TextureStore>().unwrap();
    let white = world
        .get_resource::<DefaultMaterialBindGroups>()
        .map(|d| d.white_texture);
    let built = white
        .and_then(|white| textures.view(white).ok().cloned())
        .and_then(|white_view| {
            build_unlit_batches(&inputs, &gpu, &mut buffers, &textures, &white_view)
        });
    world.insert_resource(gpu);
    world.insert_resource(buffers);
    world.insert_resource(textures);

    // Nothing eligible (`None`): pure legacy, whole `draw_lists.unlit` intact.
    let Some(batches) = built else {
        clear_gpu_driven_unlit_resources(world);
        return;
    };

    // The eligible inputs are exactly those NOT reported in `ineligible`. Map
    // them to their commands' `entity_index` so we can (a) capture an eligible
    // command's group-3 material bind group as the GPU-driven draw's DUMMY (the
    // bindless path no longer reads group 3; it derives colour per-instance from
    // the group-5 `MaterialParams`) and (b) remove only the eligible commands
    // from the legacy list, leaving the ineligible leftovers for the legacy loop.
    let ineligible_set: HashSet<usize> = batches.ineligible.iter().copied().collect();
    let eligible_entity_indices: HashSet<u32> = entity_indices
        .iter()
        .enumerate()
        .filter(|(i, _)| !ineligible_set.contains(i))
        .map(|(_, &entity_index)| entity_index)
        .collect();

    // `entity_index -> bindless slot` for every eligible draw, reusing the same
    // `dedup_index` over `material_key` that `build_batch_resources` uses for the
    // slot assignment (iterated in the same caller order, skipping the
    // format-ineligible). The camera collect uses this to rewrite the generic
    // instance buffer's hash `material_id` to the slot the bindless fragment
    // indexes; without it the fragment samples an out-of-range params slot.
    let instance_slots = {
        let mut slot_keys = DedupIndex::with_capacity(inputs.len());
        let mut map = HashMap::with_capacity(eligible_entity_indices.len());
        for (i, input) in inputs.iter().enumerate() {
            if ineligible_set.contains(&i) {
                continue;
            }
            let (slot, _) = slot_keys.index(input.material_key);
            map.insert(entity_indices[i], slot);
        }
        map
    };

    // Capture a group-3 bind group from any ELIGIBLE command in
    // `draw_lists.unlit` to bind as the bindless pipeline's group-3 DUMMY. The
    // bindless fragment ignores group 3 (per-material params live on group 5),
    // so any eligible command's bind group is fine -- it need NOT be neutral. If
    // somehow none resolves, bail to pure legacy rather than leave the layout
    // slot unbound.
    let representative_material_bg = {
        let draw_lists = world.resource::<DrawLists>();
        draw_lists
            .unlit
            .iter()
            .filter(|cmd| !cmd.material_passes.contains(MaterialPassMask::TRANSPARENT))
            .filter(|cmd| eligible_entity_indices.contains(&cmd.entity_index))
            .find_map(|cmd| cmd.material_bind_group_for(MaterialPassMask::FORWARD))
    };
    let Some(representative_material_bg) = representative_material_bg else {
        clear_gpu_driven_unlit_resources(world);
        return;
    };

    // Remove only the eligible commands from the legacy unlit list, leaving the
    // ineligible leftovers for the legacy loop to draw after the GPU-driven
    // batch. Matching on `entity_index` is safe: `collect_draw_lists` emits one
    // unlit command per visible entity and the producer gathers from the same
    // entity set, so the eligible entity indices identify exactly those commands.
    {
        let draw_lists = world.resource_mut::<DrawLists>();
        draw_lists
            .unlit
            .retain(|cmd| !eligible_entity_indices.contains(&cmd.entity_index));
    }

    let state = UnlitGpuDrivenState {
        cull: batches.cull,
        max_instances: batches.required_cull_capacity().max(64),
        representative_material_bg,
    };
    world.insert_resource(batches.gpu_driven_draw);
    world.insert_resource(batches.multi_batch_args);
    world.insert_resource(batches.bindless_textures);
    world.insert_resource(BindlessDraw { enabled: true });
    // The cull reads the CPU `InstanceBuffer`; route it to the per-batch records.
    world.insert_resource(batches.instances);
    world.insert_resource(BindlessInstanceSlots(instance_slots));
    world.insert_resource(state);
}

/// Remove every resource the GPU-driven unlit path publishes, returning the
/// world to the pure-legacy unlit configuration. Called whenever routing is
/// disabled or falls back, so a frame that does not route is byte-identical to
/// the legacy pipeline (and the next frame re-decides cleanly).
fn clear_gpu_driven_unlit_resources(world: &mut World) {
    world.remove_resource::<UnlitGpuDrivenState>();
    world.remove_resource::<GpuDrivenDraw>();
    world.remove_resource::<MultiBatchArgs>();
    world.remove_resource::<BindlessTextures>();
    world.remove_resource::<BindlessDraw>();
    world.remove_resource::<BindlessInstanceSlots>();
}

/// Walk the visible non-transparent unlit draws and turn the GPU-driven
/// *eligible* ones into [`UnlitBatchInput`]s. Returns
/// `(inputs, entity_indices, any_unlit)`:
///   * `inputs` holds one entry per eligible visible unlit draw;
///   * `entity_indices[i]` is the `DrawCommand::entity_index` of `inputs[i]`
///     (so the caller can map an eligible input back to its command in
///     `draw_lists.unlit` and remove just that command, leaving ineligible
///     leftovers for the legacy loop);
///   * `any_unlit` is true if at least one visible non-transparent unlit draw
///     exists.
///
/// Considered draws are opaque OR alpha-cutoff unlit (both render on the
/// GPU-driven pipeline; see [`is_gpu_driven_alpha_mode`]). Blend draws are not
/// considered here -- they go through the transparent pass. Ineligible
/// considered draws (skinned, unloaded albedo, authored non-default sampling,
/// or a non-`PositionNormalUv` mesh) are simply not pushed; they keep their
/// command in `draw_lists.unlit` and render via the legacy loop, so eligible
/// (GPU-driven) and ineligible (legacy) unlit draws coexist this frame.
/// Per-material colour / tiling / offset / cutoff are captured into
/// [`UnlitBatchInput::params`] and reproduced exactly by the bindless fragment,
/// so they no longer gate eligibility.
fn gather_live_unlit_draws(world: &World) -> (Vec<UnlitBatchInput>, Vec<u32>, bool) {
    let visibility = world.resource::<VisibilityBitset>();
    let material_store = world.resource::<MaterialStore>();
    let mesh_gpu_store = world.resource::<MeshGpuStore>();
    let material_bind_groups = world.resource::<MaterialBindGroupStore>();

    let mut inputs: Vec<UnlitBatchInput> = Vec::new();
    let mut entity_indices: Vec<u32> = Vec::new();
    let mut any_unlit = false;

    let entities: Vec<_> = world.all_entities().collect();
    for entity in entities {
        let Some(renderer) = world.get_component::<MeshRenderer>(entity) else {
            continue;
        };
        if !renderer.enabled || !visibility.test(entity.index()) {
            continue;
        }
        // Skinned draws use an overridden vertex buffer the unified buffer can't
        // represent; treat them as opaque to the unlit batcher by skipping.
        let Some(material) = material_store.material(renderer.material) else {
            continue;
        };
        // Only unlit draws participate in the unlit routing.
        if material.pipeline_kind() != MaterialPipelineKind::Unlit {
            continue;
        }
        // Opaque + cutoff route through this (forward) unlit pass; blend goes to
        // the transparent pass and is never GPU-driven here.
        let Some(unlit) = material.as_any().downcast_ref::<UnlitMaterial>() else {
            continue;
        };
        if !is_gpu_driven_alpha_mode(unlit) {
            continue;
        }
        any_unlit = true;

        let eligible = || -> Option<UnlitBatchInput> {
            if !is_bindless_material_compatible(unlit) {
                return None;
            }
            let transform = world.get_component::<GlobalTransform3D>(entity)?;
            let mesh_filter = world.get_component::<MeshFilter>(entity)?;
            // Skinned entities draw with a per-entity vertex override; never
            // batch them.
            if world
                .get_component::<acacia_render::SkinnedMeshRenderer>(entity)
                .is_some()
            {
                return None;
            }
            // Resolve the albedo texture. A textured material must be fully
            // uploaded (matching the legacy `has_texture = texture_ready` gate);
            // if its handle is set but not yet ready, it is ineligible this
            // frame (stays on the legacy path). A no-texture material is
            // eligible with `has_texture = 0` and no registered slot texture.
            let (albedo_texture, has_texture) = match unlit.albedo_texture.as_ref() {
                Some(albedo) => {
                    let texture = material_bind_groups.cached_base_texture(albedo)?;
                    (Some(texture), 1u32)
                }
                None => (None, 0u32),
            };

            let level = world
                .get_component::<LodIndex>(entity)
                .map(|l| l.0)
                .unwrap_or(0);
            let gpu_mesh = cached_lod_gpu_mesh(mesh_filter, level, mesh_gpu_store)?;
            if gpu_mesh.vertex_format != VertexFormat::PositionNormalUv {
                return None;
            }
            let mesh = mesh_filter.mesh.get()?;
            let (center, radius) = bounding_sphere(&mesh.bounds, transform);
            let model = Mat4::from_scale_rotation_translation(
                transform.scale,
                transform.rotation,
                transform.position,
            );
            // Per-material params mirroring exactly what the legacy group-3
            // uniform would carry: `alpha_cutoff` from the alpha mode (0.0 for
            // opaque), `has_texture` from actual upload readiness above.
            let alpha_cutoff = match unlit.alpha_mode {
                AlphaMode::Cutoff(c) => c,
                _ => 0.0,
            };
            let params = MaterialParams {
                base_color: unlit.base_color,
                tiling: unlit.tiling,
                offset: unlit.offset,
                alpha_cutoff,
                has_texture,
                // Unlit has no specular response; the unlit fragment never reads
                // `shininess`. Carry the neutral default so the shared struct is
                // fully initialised.
                shininess: 32.0,
                _pad: 0.0,
            };
            Some(UnlitBatchInput {
                mesh_key: stable_key(mesh_filter.lod_mesh(level).id().uuid().as_bytes()),
                gpu_mesh,
                bounds_center: center.to_array(),
                bounds_radius: radius,
                model_matrix: model.to_cols_array_2d(),
                material_key: stable_key(renderer.material.0.uuid().as_bytes()),
                albedo_texture,
                params,
            })
        }();

        // Eligible draws are batched (and removed from the legacy list later);
        // ineligible ones stay in `draw_lists.unlit` untouched for the legacy
        // loop. Either way the entity is a visible non-transparent unlit draw.
        if let Some(input) = eligible {
            inputs.push(input);
            entity_indices.push(entity.index());
        }
    }

    (inputs, entity_indices, any_unlit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_unlit_material_is_bindless_compatible() {
        assert!(is_bindless_material_compatible(&UnlitMaterial::default()));
    }

    #[test]
    fn uv_rotation_is_not_bindless_compatible() {
        let material = UnlitMaterial {
            uv_rotation: std::f32::consts::FRAC_PI_2,
            ..Default::default()
        };

        assert!(!is_bindless_material_compatible(&material));
    }

    #[test]
    fn authored_sampler_is_not_bindless_compatible() {
        let material = UnlitMaterial {
            base_color_sampler: TextureSampler {
                wrap_v: crate::material::SamplerWrap::Clamp,
                ..Default::default()
            },
            ..Default::default()
        };

        assert!(!is_bindless_material_compatible(&material));
    }

    #[test]
    fn double_sided_material_is_not_bindless_compatible() {
        let material = UnlitMaterial {
            double_sided: true,
            ..Default::default()
        };

        assert!(!is_bindless_material_compatible(&material));
    }

    #[test]
    fn runtime_texture_is_not_bindless_compatible() {
        let material = UnlitMaterial {
            albedo_runtime_texture: Some(
                acacia_gpu::Handle::<acacia_gpu::RuntimeTexture>::PLACEHOLDER,
            ),
            ..Default::default()
        };

        assert!(!is_bindless_material_compatible(&material));
    }

    #[test]
    fn dedup_index_assigns_dense_first_appearance_indices() {
        // Distinct keys get 0,1,2..., a repeat returns the prior index, and the
        // backing `keys` vec ends up as the deduped first-appearance order. This
        // is the contract `build_batch_resources` (bindless slot per material)
        // and the `BindlessInstanceSlots` map both depend on agreeing exactly.
        let mut keys = DedupIndex::with_capacity(5);
        assert_eq!(keys.index(10), (0, true));
        assert_eq!(keys.index(20), (1, true));
        assert_eq!(keys.index(10), (0, false)); // repeat -> same slot
        assert_eq!(keys.index(30), (2, true));
        assert_eq!(keys.index(20), (1, false)); // repeat -> same slot
        assert_eq!(keys.keys(), &[10, 20, 30]);

        // Same algorithm over the `(mesh_key, material_key)` batch keys.
        let mut batch_keys = DedupIndex::with_capacity(3);
        assert_eq!(batch_keys.index((1, 5)), (0, true));
        assert_eq!(batch_keys.index((1, 6)), (1, true));
        assert_eq!(batch_keys.index((1, 5)), (0, false));
    }

    fn dummy_mesh(format: VertexFormat) -> GpuMesh {
        GpuMesh {
            vertex_buffer: BufferHandle::PLACEHOLDER,
            index_buffer: BufferHandle::PLACEHOLDER,
            vertex_count: 4,
            index_count: 6,
            vertex_format: format,
        }
    }

    #[test]
    fn eligible_format_requires_position_normal_uv() {
        assert!(is_eligible_format(&dummy_mesh(
            VertexFormat::PositionNormalUv
        )));
        assert!(!is_eligible_format(&dummy_mesh(VertexFormat::Position)));
        assert!(!is_eligible_format(&dummy_mesh(
            VertexFormat::PositionNormal
        )));
    }
}
