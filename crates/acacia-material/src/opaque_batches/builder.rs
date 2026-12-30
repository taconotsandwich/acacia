//! Pure host batch planning and main-view mesh pool ingestion for [`OpaqueBatches`].

use std::collections::HashMap;
use std::ops::Range;

use acacia_core::Frustum;
use acacia_ecs::World;
use acacia_gpu::{BufferStore, GpuBindGroupId, GpuBufferId, GpuDevice};
use acacia_render3d::{DrawIndexedIndirectArgs, InstanceData, MeshPool, VisibilityBitset3D};
use glam::Vec3;

use super::{
    ALWAYS_VISIBLE_SENTINEL, AlphaVariant, BatchPipelineSpec, CompactCullMode, DrawRun, KEEP_GI_SENTINEL, OpaqueBatch,
    OpaqueBatches, OpaqueBucket,
};
use crate::draw::{AuthoredDrawCommand, DrawCommand, DrawLists};
use crate::material::MaterialPassMask;

const INSTANCE_STRIDE_BYTES: u32 = std::mem::size_of::<InstanceData>() as u32;

/// Normalized draw item fed into [`build_opaque_batch_plan`].
#[derive(Clone, Debug)]
pub struct OpaqueSourceEntry {
    pub bucket: OpaqueBucket,
    pub pipeline: BatchPipelineSpec,
    pub deformed: bool,
    pub material_bind_group: GpuBindGroupId,
    pub mesh_kind: u8,
    pub vertex_buffer: GpuBufferId,
    pub index_buffer: GpuBufferId,
    pub first_index: u32,
    pub base_vertex: i32,
    pub index_count: u32,
    pub table_slot: u32,
    pub instance_count: u32,
    pub visibility_index: u32,
    pub gi_override: u32,
}

#[derive(Clone, PartialEq, Eq)]
struct BatchKey {
    bucket: OpaqueBucket,
    pipeline: BatchPipelineSpec,
    deformed: bool,
    material_bind_group: GpuBindGroupId,
    mesh_kind: u8,
    vertex_buffer: GpuBufferId,
    index_buffer: GpuBufferId,
    first_index: u32,
    base_vertex: i32,
    index_count: u32,
}

impl Ord for BatchKey {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.bucket
            .cmp(&other.bucket)
            .then_with(|| self.pipeline.cmp(&other.pipeline))
            .then_with(|| self.deformed.cmp(&other.deformed))
            .then_with(|| self.material_bind_group.value().cmp(&other.material_bind_group.value()))
            .then_with(|| self.mesh_kind.cmp(&other.mesh_kind))
            .then_with(|| self.vertex_buffer.value().cmp(&other.vertex_buffer.value()))
            .then_with(|| self.index_buffer.value().cmp(&other.index_buffer.value()))
            .then_with(|| self.first_index.cmp(&other.first_index))
            .then_with(|| self.base_vertex.cmp(&other.base_vertex))
            .then_with(|| self.index_count.cmp(&other.index_count))
    }
}

impl PartialOrd for BatchKey {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl BatchKey {
    fn from_entry(entry: &OpaqueSourceEntry) -> Self {
        Self {
            bucket: entry.bucket,
            pipeline: entry.pipeline.clone(),
            deformed: entry.deformed,
            material_bind_group: entry.material_bind_group,
            mesh_kind: entry.mesh_kind,
            vertex_buffer: entry.vertex_buffer,
            index_buffer: entry.index_buffer,
            first_index: entry.first_index,
            base_vertex: entry.base_vertex,
            index_count: entry.index_count,
        }
    }
}

fn gcd_u32(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a
}

/// Number of `InstanceData` records needed so byte offsets match `min_storage_align`.
pub fn instance_slice_alignment(min_storage_align: u32) -> u32 {
    let align = min_storage_align.max(1);
    align / gcd_u32(align, INSTANCE_STRIDE_BYTES)
}

/// Convert `VisibilityBitset3D`'s `u64` words into little-endian `u32` words for WGSL.
pub fn visibility_words_from_bitset(bits: &[u64]) -> Vec<u32> {
    let mut words = Vec::with_capacity(bits.len() * 2);
    for &word in bits {
        words.push(word as u32);
        words.push((word >> 32) as u32);
    }
    words
}

/// Resolve baked GI row override for an entity draw from lightmap UV availability.
pub fn resolved_gi_override(has_lightmap_uvs: bool, entity_index: u32, gi_indices: Option<&HashMap<u32, u32>>) -> u32 {
    if has_lightmap_uvs {
        gi_indices.and_then(|map| map.get(&entity_index).copied()).unwrap_or(0)
    } else {
        0
    }
}

/// Convert `Frustum` inward planes (`normal.dot(p) + d >= 0`) to WGSL `vec4(normal, d)`.
pub fn frustum_planes_from_frustum(frustum: &Frustum) -> [[f32; 4]; 6] {
    let mut planes = [[0.0f32; 4]; 6];
    for (dst, plane) in planes.iter_mut().zip(frustum.planes.iter()) {
        *dst = [plane.normal.x, plane.normal.y, plane.normal.z, plane.d];
    }
    planes
}

/// Inverse of [`frustum_planes_from_frustum`]: unpack WGSL `vec4(normal, d)` planes into a [`Frustum`].
pub(crate) fn frustum_from_planes(planes: &[[f32; 4]; 6]) -> Frustum {
    Frustum::new(planes.map(|p| acacia_core::Plane::new(glam::Vec3::new(p[0], p[1], p[2]), p[3])))
}

/// Group opaque draws by `(bucket, pipeline, material_bind_group, mesh)` and build compaction tables.
pub fn build_opaque_batch_plan(
    sources: Vec<OpaqueSourceEntry>,
    visibility_words: Vec<u32>,
    supports_indirect_first_instance: bool,
    min_storage_align: u32,
) -> OpaqueBatches {
    build_batch_plan_with_mode(
        sources,
        CompactCullMode::VisibilityBitset,
        visibility_words,
        supports_indirect_first_instance,
        min_storage_align,
    )
}

/// Bucket slot used inside standalone shadow caster [`OpaqueBatches`] plans.
pub(crate) const SHADOW_BATCH_BUCKET: OpaqueBucket = OpaqueBucket::GBuffer;

/// Pipeline key for front-face-culled shadow caster entries inside standalone shadow plans.
pub(crate) const SHADOW_BATCH_PIPELINE: BatchPipelineSpec = BatchPipelineSpec::Pbr {
    crossfade: false,
    double_sided: false,
};

/// Pipeline key for two-sided (uncullable) shadow caster entries inside standalone shadow plans.
pub(crate) const SHADOW_BATCH_TWO_SIDED_PIPELINE: BatchPipelineSpec = BatchPipelineSpec::Pbr {
    crossfade: false,
    double_sided: true,
};

/// Group shadow casters by mesh span through the shared opaque batch builder.
pub(crate) fn build_shadow_batch_plan(
    sources: Vec<OpaqueSourceEntry>,
    supports_indirect_first_instance: bool,
    min_storage_align: u32,
) -> OpaqueBatches {
    build_batch_plan_with_mode(
        sources,
        CompactCullMode::VisibilityBitset,
        Vec::new(),
        supports_indirect_first_instance,
        min_storage_align,
    )
}

/// Group opaque draws for GPU frustum/layer culling on an extra camera or probe capture.
pub fn build_gpu_culled_batch_plan(
    sources: Vec<OpaqueSourceEntry>,
    frustum_planes: [[f32; 4]; 6],
    culling_mask: u32,
    supports_indirect_first_instance: bool,
    min_storage_align: u32,
) -> OpaqueBatches {
    build_batch_plan_with_mode(
        sources,
        CompactCullMode::FrustumAndLayer {
            frustum_planes,
            culling_mask,
        },
        Vec::new(),
        supports_indirect_first_instance,
        min_storage_align,
    )
}

fn build_batch_plan_with_mode(
    mut sources: Vec<OpaqueSourceEntry>,
    cull_mode: CompactCullMode,
    visibility_words: Vec<u32>,
    supports_indirect_first_instance: bool,
    min_storage_align: u32,
) -> OpaqueBatches {
    sources.retain(|entry| entry.instance_count > 0 && entry.index_count > 0);
    if sources.is_empty() {
        return OpaqueBatches {
            cull_mode,
            supports_indirect_first_instance,
            ..OpaqueBatches::empty()
        };
    }

    let slice_align = if supports_indirect_first_instance {
        1
    } else {
        instance_slice_alignment(min_storage_align)
    };

    let mut ordered: Vec<(BatchKey, usize)> = sources
        .iter()
        .enumerate()
        .map(|(idx, entry)| (BatchKey::from_entry(entry), idx))
        .collect();
    ordered.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

    let mut batches: Vec<OpaqueBatch> = Vec::new();
    let total_items: u32 = sources.iter().map(|entry| entry.instance_count).sum();
    let mut indirect_templates: Vec<DrawIndexedIndirectArgs> = Vec::new();
    let mut batch_compact_offsets: Vec<u32> = Vec::new();
    let mut item_words: Vec<u32> = Vec::with_capacity(total_items as usize * 4);
    let mut total_compacted_slots: u32 = 0;

    let mut pos = 0;
    while pos < ordered.len() {
        let key = ordered[pos].0.clone();
        let batch_index = batches.len() as u32;
        let compact_offset = total_compacted_slots;
        let mut batch_instances: u32 = 0;

        while pos < ordered.len() && ordered[pos].0 == key {
            let entry = &sources[ordered[pos].1];
            batch_instances += entry.instance_count;
            for instance_offset in 0..entry.instance_count {
                item_words.push(entry.table_slot + instance_offset);
                item_words.push(batch_index);
                item_words.push(entry.visibility_index);
                item_words.push(entry.gi_override);
            }
            pos += 1;
        }

        let padded_slots = batch_instances.div_ceil(slice_align) * slice_align;
        total_compacted_slots += padded_slots;
        batch_compact_offsets.push(compact_offset);
        indirect_templates.push(DrawIndexedIndirectArgs {
            index_count: key.index_count,
            instance_count: 0,
            first_index: key.first_index,
            base_vertex: key.base_vertex,
            first_instance: if supports_indirect_first_instance {
                compact_offset
            } else {
                0
            },
        });
        batches.push(OpaqueBatch {
            bucket: key.bucket,
            pipeline: key.pipeline,
            deformed: key.deformed,
            material_bind_group: key.material_bind_group,
            vertex_buffer: key.vertex_buffer,
            index_buffer: key.index_buffer,
            first_index: key.first_index,
            base_vertex: key.base_vertex,
            index_count: key.index_count,
            compact_offset,
            max_instances: padded_slots,
        });
    }

    let (runs, bucket_runs) = build_draw_runs(&batches);
    let visibility_word_count = visibility_words.len() as u32;
    let items_word_offset = visibility_word_count + batch_compact_offsets.len() as u32;
    let mut compact_input_words =
        Vec::with_capacity(visibility_words.len() + batch_compact_offsets.len() + item_words.len());
    compact_input_words.extend_from_slice(&visibility_words);
    compact_input_words.extend_from_slice(&batch_compact_offsets);
    compact_input_words.extend_from_slice(&item_words);

    OpaqueBatches {
        batches,
        runs,
        bucket_runs,
        transparent: None,
        view_camera_position: None,
        planned_for_view: false,
        indirect_templates,
        compact_input_words,
        cull_mode,
        item_count: total_items,
        visibility_word_count,
        items_word_offset,
        total_compacted_slots,
        supports_indirect_first_instance,
    }
}

fn build_draw_runs(batches: &[OpaqueBatch]) -> (Vec<DrawRun>, [Range<usize>; OpaqueBucket::COUNT]) {
    let mut runs: Vec<DrawRun> = Vec::new();
    let mut bucket_runs: [Range<usize>; OpaqueBucket::COUNT] = std::array::from_fn(|_| 0..0);

    for (idx, batch) in batches.iter().enumerate() {
        let can_merge = runs.last().is_some_and(|last| {
            last.bucket == batch.bucket
                && last.pipeline == batch.pipeline
                && last.deformed == batch.deformed
                && last.material_bind_group == batch.material_bind_group
                && last.vertex_buffer == batch.vertex_buffer
                && last.index_buffer == batch.index_buffer
        });
        if can_merge {
            if let Some(last) = runs.last_mut() {
                last.batch_count += 1;
            }
        } else {
            let run_idx = runs.len();
            let b_idx = batch.bucket.index();
            if bucket_runs[b_idx].is_empty() {
                bucket_runs[b_idx] = run_idx..run_idx + 1;
            } else {
                bucket_runs[b_idx].end = run_idx + 1;
            }
            runs.push(DrawRun {
                bucket: batch.bucket,
                pipeline: batch.pipeline.clone(),
                deformed: batch.deformed,
                material_bind_group: batch.material_bind_group,
                vertex_buffer: batch.vertex_buffer,
                index_buffer: batch.index_buffer,
                first_batch: idx as u32,
                batch_count: 1,
            });
        }
    }

    (runs, bucket_runs)
}

pub(crate) struct MeshBinding {
    pub(crate) mesh_kind: u8,
    pub(crate) vertex_buffer: GpuBufferId,
    pub(crate) index_buffer: GpuBufferId,
    pub(crate) first_index: u32,
    pub(crate) base_vertex: i32,
}

pub(crate) fn resolve_mesh_binding(
    pool: &mut MeshPool,
    buffers: &BufferStore,
    vertex_buffer_override: Option<GpuBufferId>,
    gpu_mesh: &acacia_render3d::GpuMesh,
) -> MeshBinding {
    let (index_buffer, first_index, pooled_indices) =
        match pool.ensure_indices(gpu_mesh.index_buffer, gpu_mesh.index_count, buffers) {
            Some(first) => (pool.index_buffer().unwrap_or(gpu_mesh.index_buffer), first, true),
            None => (gpu_mesh.index_buffer, 0, false),
        };

    if let Some(override_vb) = vertex_buffer_override {
        return MeshBinding {
            mesh_kind: 1,
            vertex_buffer: override_vb,
            index_buffer,
            first_index,
            base_vertex: 0,
        };
    }

    if pooled_indices
        && let Some(base_vertex) = pool.ensure_vertices(gpu_mesh.vertex_buffer, gpu_mesh.vertex_count, buffers)
        && let Some(pool_vb) = pool.vertex_buffer()
        && let Some(pool_ib) = pool.index_buffer()
    {
        return MeshBinding {
            mesh_kind: 0,
            vertex_buffer: pool_vb,
            index_buffer: pool_ib,
            first_index,
            base_vertex: base_vertex as i32,
        };
    }

    MeshBinding {
        mesh_kind: 1,
        vertex_buffer: gpu_mesh.vertex_buffer,
        index_buffer: gpu_mesh.index_buffer,
        first_index: 0,
        base_vertex: 0,
    }
}

pub(crate) fn push_builtin_bucket(
    commands: &[DrawCommand],
    bucket: OpaqueBucket,
    pass_mask: MaterialPassMask,
    gi_indices: &HashMap<u32, u32>,
    pool: &mut MeshPool,
    buffers: &BufferStore,
    out: &mut Vec<OpaqueSourceEntry>,
) {
    for cmd in commands {
        if cmd.material_passes.contains(MaterialPassMask::TRANSPARENT) || !cmd.material_passes.contains(pass_mask) {
            continue;
        }
        let Some(material_bind_group) = cmd.material_bind_group_for(pass_mask) else {
            continue;
        };
        let mesh = resolve_mesh_binding(pool, buffers, cmd.vertex_buffer_override, &cmd.gpu_mesh);
        let crossfade = cmd.crossfade && cmd.instances.is_none();
        let pipeline = match bucket {
            OpaqueBucket::GBuffer | OpaqueBucket::ForwardPbr | OpaqueBucket::ForwardTransmissive => {
                BatchPipelineSpec::Pbr {
                    crossfade,
                    double_sided: cmd.double_sided,
                }
            }
            OpaqueBucket::Unlit => BatchPipelineSpec::Unlit {
                alpha: AlphaVariant::from(cmd.alpha_mode),
                double_sided: cmd.double_sided,
            },
            OpaqueBucket::Lit => BatchPipelineSpec::Lit {
                alpha: AlphaVariant::from(cmd.alpha_mode),
                crossfade,
            },
            OpaqueBucket::Stylized => BatchPipelineSpec::Stylized {
                alpha: AlphaVariant::from(cmd.alpha_mode),
                crossfade,
            },
            OpaqueBucket::AuthoredOpaque => continue,
        };
        let deformed = cmd.previous_vertex_buffer.is_some();
        let (table_slot, instance_count, visibility_index, gi_override) = match cmd.instances {
            Some(range) => (range.first, range.count, ALWAYS_VISIBLE_SENTINEL, KEEP_GI_SENTINEL),
            None => (
                cmd.slot,
                1,
                cmd.entity_index,
                resolved_gi_override(cmd.gpu_mesh.has_lightmap_uvs, cmd.entity_index, Some(gi_indices)),
            ),
        };
        out.push(OpaqueSourceEntry {
            bucket,
            pipeline,
            deformed,
            material_bind_group,
            mesh_kind: mesh.mesh_kind,
            vertex_buffer: mesh.vertex_buffer,
            index_buffer: mesh.index_buffer,
            first_index: mesh.first_index,
            base_vertex: mesh.base_vertex,
            index_count: cmd.gpu_mesh.index_count,
            table_slot,
            instance_count,
            visibility_index,
            gi_override,
        });
    }
}

pub(crate) fn push_authored_bucket(
    commands: &[AuthoredDrawCommand],
    pool: &mut MeshPool,
    buffers: &BufferStore,
    out: &mut Vec<OpaqueSourceEntry>,
) {
    for cmd in commands {
        if cmd.pipelines.is_empty() {
            continue;
        }
        let mesh = resolve_mesh_binding(pool, buffers, cmd.vertex_buffer_override, &cmd.gpu_mesh);
        let (table_slot, instance_count, visibility_index) = match cmd.instances {
            Some(range) => (range.first, range.count, ALWAYS_VISIBLE_SENTINEL),
            None => (cmd.slot, 1, cmd.entity.index()),
        };
        out.push(OpaqueSourceEntry {
            bucket: OpaqueBucket::AuthoredOpaque,
            pipeline: BatchPipelineSpec::Authored {
                pipelines: std::sync::Arc::clone(&cmd.pipelines),
            },
            deformed: false,
            material_bind_group: cmd.material_bind_group,
            mesh_kind: mesh.mesh_kind,
            vertex_buffer: mesh.vertex_buffer,
            index_buffer: mesh.index_buffer,
            first_index: mesh.first_index,
            base_vertex: mesh.base_vertex,
            index_count: cmd.gpu_mesh.index_count,
            table_slot,
            instance_count,
            visibility_index,
            gi_override: 0,
        });
    }
}

/// Build main-view [`OpaqueBatches`] (opaque and transparent plans) from
/// collected [`DrawLists`], pooling static geometry into [`MeshPool`].
pub(crate) fn build_opaque_batches(world: &mut World) {
    build_batches_for_view(world, CompactCullMode::VisibilityBitset, None);
}

/// Build GPU frustum/layer-culled [`OpaqueBatches`] (opaque and transparent
/// plans) for an extra camera or probe capture.
pub(crate) fn build_gpu_culled_batches(world: &mut World, frustum: &Frustum, culling_mask: u32, camera_position: Vec3) {
    build_batches_for_view(
        world,
        CompactCullMode::FrustumAndLayer {
            frustum_planes: frustum_planes_from_frustum(frustum),
            culling_mask,
        },
        Some(camera_position),
    );
}

fn build_batches_for_view(world: &mut World, cull_mode: CompactCullMode, view_camera_position: Option<Vec3>) {
    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
        if let Some(mut batches) = world.get_resource_mut::<OpaqueBatches>() {
            batches.clear();
        }
        return;
    };
    let (Some(draw_lists), Some(mut buffers)) = (
        world.remove_resource::<DrawLists>(),
        world.remove_resource::<BufferStore>(),
    ) else {
        if let Some(mut batches) = world.get_resource_mut::<OpaqueBatches>() {
            batches.clear();
        }
        return;
    };
    let mut pool = world.remove_resource::<MeshPool>().unwrap_or_default();
    pool.evict_stale(&buffers);

    let gi_indices = crate::baked_indirect::gi_indices(world);
    let vis_words = match cull_mode {
        CompactCullMode::VisibilityBitset => world
            .get_resource::<VisibilityBitset3D>()
            .map(|vis| visibility_words_from_bitset(vis.as_raw_words()))
            .unwrap_or_default(),
        CompactCullMode::FrustumAndLayer { .. } => Vec::new(),
    };

    // Pre-allocate spans first, then resolve pooled buffer handles once flushed so every
    // newly ingested mesh references the grown MeshPool vertex/index buffers cleanly.
    for cmd in draw_lists
        .gbuffer
        .iter()
        .chain(draw_lists.forward_pbr.iter())
        .chain(draw_lists.transmissive.iter())
        .chain(draw_lists.unlit.iter())
        .chain(draw_lists.lit.iter())
        .chain(draw_lists.stylized.iter())
        .chain(draw_lists.transparent.iter())
    {
        if cmd.vertex_buffer_override.is_none() {
            let _ = pool.ensure_vertices(cmd.gpu_mesh.vertex_buffer, cmd.gpu_mesh.vertex_count, &buffers);
        }
        let _ = pool.ensure_indices(cmd.gpu_mesh.index_buffer, cmd.gpu_mesh.index_count, &buffers);
    }
    for cmd in draw_lists
        .authored_opaque
        .iter()
        .chain(draw_lists.authored_transparent.iter())
    {
        if cmd.vertex_buffer_override.is_none() {
            let _ = pool.ensure_vertices(cmd.gpu_mesh.vertex_buffer, cmd.gpu_mesh.vertex_count, &buffers);
        }
        let _ = pool.ensure_indices(cmd.gpu_mesh.index_buffer, cmd.gpu_mesh.index_count, &buffers);
    }
    let shadow_casters = if matches!(cull_mode, CompactCullMode::VisibilityBitset) {
        world.remove_resource::<crate::shadow_feature::ShadowCasters>()
    } else {
        None
    };
    if let Some(casters) = shadow_casters.as_ref() {
        casters.ensure_pool_spans(&mut pool, &buffers);
    }
    pool.flush(&gpu, &mut buffers);

    let mut entries = Vec::with_capacity(
        draw_lists.gbuffer.len()
            + draw_lists.forward_pbr.len()
            + draw_lists.transmissive.len()
            + draw_lists.unlit.len()
            + draw_lists.lit.len()
            + draw_lists.stylized.len()
            + draw_lists.authored_opaque.len(),
    );
    push_builtin_bucket(
        &draw_lists.gbuffer,
        OpaqueBucket::GBuffer,
        MaterialPassMask::GBUFFER,
        &gi_indices,
        &mut pool,
        &buffers,
        &mut entries,
    );
    push_builtin_bucket(
        &draw_lists.forward_pbr,
        OpaqueBucket::ForwardPbr,
        MaterialPassMask::FORWARD_PBR,
        &gi_indices,
        &mut pool,
        &buffers,
        &mut entries,
    );
    push_builtin_bucket(
        &draw_lists.transmissive,
        OpaqueBucket::ForwardTransmissive,
        MaterialPassMask::FORWARD_TRANSMISSIVE,
        &gi_indices,
        &mut pool,
        &buffers,
        &mut entries,
    );
    push_builtin_bucket(
        &draw_lists.unlit,
        OpaqueBucket::Unlit,
        MaterialPassMask::FORWARD,
        &gi_indices,
        &mut pool,
        &buffers,
        &mut entries,
    );
    push_builtin_bucket(
        &draw_lists.lit,
        OpaqueBucket::Lit,
        MaterialPassMask::FORWARD,
        &gi_indices,
        &mut pool,
        &buffers,
        &mut entries,
    );
    push_builtin_bucket(
        &draw_lists.stylized,
        OpaqueBucket::Stylized,
        MaterialPassMask::FORWARD,
        &gi_indices,
        &mut pool,
        &buffers,
        &mut entries,
    );
    push_authored_bucket(&draw_lists.authored_opaque, &mut pool, &buffers, &mut entries);

    let first_instance = acacia_render3d::supports_indirect_first_instance(&gpu);
    let min_storage_align = gpu.limits().min_storage_buffer_offset_alignment;
    if let Some(mut casters) = shadow_casters {
        casters.finalize_with_pool(&mut pool, &buffers, first_instance, min_storage_align);
        world.insert_resource(casters);
    }
    let transparent_plan = super::transparent::build_transparent_plan_pooled(
        &draw_lists,
        &gi_indices,
        &mut pool,
        &buffers,
        first_instance,
        min_storage_align,
    );
    let plan = build_batch_plan_with_mode(entries, cull_mode, vis_words, first_instance, min_storage_align)
        .with_view_transparent(transparent_plan, view_camera_position);

    world.insert_resource(pool);
    world.insert_resource(buffers);
    world.insert_resource(draw_lists);
    world.insert_resource(plan);
}
