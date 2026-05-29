//! Production "unlit batch builder" for the GPU-driven unlit forward pass
//! (slice 1 of the GPU-driven rendering production wiring).
//!
//! The homogeneous (#4), multi-mesh (#5), and bindless (#15) GPU-driven draw
//! branches already live in [`crate::features::OpaqueUnlitFeature`]; they fire
//! when the opt-in resources ([`GpuDrivenDraw`], [`BindlessDraw`],
//! [`acacia_render::MultiBatchArgs`], [`BindlessTextures`]) are present and the
//! GPU culling buffers exist in the graph. What was missing was a *producer*:
//! something that takes a real scene's visible unlit draws and populates those
//! inputs. This module is that producer.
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

use acacia_ecs::Resource;
use acacia_gpu::{BufferHandle, BufferStore, GpuDevice, TextureHandle, TextureStore};
use acacia_mesh::VertexFormat;
use acacia_render::gpu_cull::MultiBatchCull;
use acacia_render::gpu_mesh::GpuMesh;
use acacia_render::{DrawIndexedIndirectArgs, InstanceBuffer, InstanceData, MultiBatchArgs};

use crate::bindless::BindlessTextures;
use crate::draw::{GpuDrivenDraw, MultiBatchDraw};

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
/// `albedo_texture` is the texture registered at that slot). `base_color` is
/// carried for completeness/debugging; the bindless shader multiplies it in
/// exactly as the legacy shader does.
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
    /// bindless slot (and thus an albedo texture).
    pub material_key: u64,
    /// The material's albedo texture handle, registered into the bindless array
    /// at this material's slot.
    pub albedo_texture: TextureHandle,
    /// The material's base colour (multiplied into the sampled albedo). Carried
    /// for parity bookkeeping; not needed to build the batches.
    pub base_color: [f32; 4],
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
/// expects. The GPU-driven path binds the unified buffer to that fixed 48-byte
/// `PositionNormalUv` layout, so a mesh in any other format cannot be batched
/// (it stays on the legacy path, which sets its own per-draw vertex buffer).
fn is_eligible_format(mesh: &GpuMesh) -> bool {
    mesh.vertex_format == VertexFormat::PositionNormalUv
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
    let mut batch_keys: Vec<(u64, u64)> = Vec::new();
    let mut material_keys: Vec<u64> = Vec::new();
    let batch_index_of = |batch_keys: &mut Vec<(u64, u64)>, key: (u64, u64)| -> u32 {
        if let Some(pos) = batch_keys.iter().position(|k| *k == key) {
            pos as u32
        } else {
            batch_keys.push(key);
            (batch_keys.len() - 1) as u32
        }
    };
    let material_slot_of = |material_keys: &mut Vec<u64>, key: u64| -> u32 {
        if let Some(pos) = material_keys.iter().position(|k| *k == key) {
            pos as u32
        } else {
            material_keys.push(key);
            (material_keys.len() - 1) as u32
        }
    };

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
        let batch = batch_index_of(&mut batch_keys, (input.mesh_key, input.material_key));
        let slot = material_slot_of(&mut material_keys, input.material_key);
        // Register this material's albedo at its slot (idempotent on repeat).
        if (batch as usize) >= batch_geom.len() {
            batch_geom.push(BatchGeom {
                gpu_mesh: input.gpu_mesh.clone(),
            });
        }
        bindless.register(slot, input.albedo_texture, textures);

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
    // allows. The caller sizes the cull's `max_instances` to
    // `required_cull_capacity()` (= batch_count * max_per_batch) to match.
    let max_per_batch = (eligible.len() as u32).max(1);

    // Concatenate the batch meshes into one unified vertex buffer and one
    // unified index buffer. Bytes are copied from each batch mesh's existing
    // GPU buffers, so the unified geometry is byte-identical to the legacy
    // per-mesh geometry. Record each batch's base_vertex / first_index /
    // index_count for its DrawIndexedIndirectArgs template.
    let vertex_stride: u64 = 48; // PositionNormalUv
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
            label: "unlit_gpu_driven_unified_vertex",
            size: total_vertex_bytes.max(vertex_stride),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        },
    );
    let unified_index = buffers.create(
        gpu,
        &acacia_gpu::BufferDescriptor {
            label: "unlit_gpu_driven_unified_index",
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
                label: Some("unlit_gpu_driven_unify"),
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

    Some(UnlitBatches {
        gpu_driven_draw: GpuDrivenDraw {
            enabled: true,
            batches: Some(MultiBatchDraw {
                vertex_buffer: unified_vertex,
                index_buffer: unified_index,
                batch_count,
            }),
        },
        multi_batch_args: MultiBatchArgs { args },
        instances,
        bindless_textures: bindless,
        cull: MultiBatchCull {
            batch_count,
            max_per_batch,
        },
        batch_count,
        ineligible,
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

#[cfg(test)]
mod tests {
    use super::*;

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
