//! GPU visibility compaction compute pass for [`OpaqueBatches`].

use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use acacia_core::Frustum;
use acacia_ecs::World;
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, ComputePipeline, ComputePipelineDescriptor,
    PipelineCompilationOptions, PipelineLayoutDescriptor, ShaderModuleDescriptor,
};
use acacia_gpu::{GpuDevice, GpuDeviceId, StreamedBuffer};
use acacia_render::ComputePassContext;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render3d::{INSTANCE_TABLE_LAYOUT_ENTRIES, InstanceData, InstanceTable};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, BufferUsages, ShaderStages,
};
use acacia_shader::ShaderVariantCache;
use bytemuck::{Pod, Zeroable};
use glam::Mat4;

use super::builder::frustum_planes_from_frustum;
use super::{CompactCullMode, OPAQUE_COMPACTED_INSTANCES_BUFFER, OPAQUE_INDIRECT_ARGS_BUFFER, OpaqueBatches};

const INDIRECT_ARGS_BYTES: u64 = std::mem::size_of::<acacia_render3d::DrawIndexedIndirectArgs>() as u64;
const INSTANCE_DATA_BYTES: u64 = std::mem::size_of::<InstanceData>() as u64;
pub(crate) const MAX_COMPACT_CULL_VIEWS: usize = 8;
const PLANES_PER_VIEW: usize = 6;
pub(crate) const MAX_COMPACT_CULL_PLANES: usize = MAX_COMPACT_CULL_VIEWS * PLANES_PER_VIEW;
const CULL_MODE_VISIBILITY: u32 = 0;
const CULL_MODE_FRUSTUM_LAYER: u32 = 1;
const CULL_MODE_FRUSTUM_UNION: u32 = 2;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct CompactParamsGpu {
    pub frustum_planes: [[f32; 4]; MAX_COMPACT_CULL_PLANES],
    pub culling_mask: u32,
    pub cull_mode: u32,
    pub item_count: u32,
    pub visibility_word_count: u32,
    pub items_word_offset: u32,
    pub view_count: u32,
    pub _pad1: u32,
    pub _pad2: u32,
}

const _: () = assert!(std::mem::size_of::<CompactParamsGpu>() == MAX_COMPACT_CULL_PLANES * 16 + 32);

pub(crate) fn compact_buffer_sizes(batches: &OpaqueBatches) -> (u64, u64) {
    let indirect_bytes = (batches.indirect_templates().len() as u64).max(1) * INDIRECT_ARGS_BYTES;
    let compacted_bytes = u64::from(batches.total_compacted_slots()).max(1) * INSTANCE_DATA_BYTES;
    (indirect_bytes, compacted_bytes)
}

pub(crate) fn compact_params(batches: &OpaqueBatches) -> CompactParamsGpu {
    let mut frustum_planes = [[0.0; 4]; MAX_COMPACT_CULL_PLANES];
    let (culling_mask, cull_mode, view_count) = match batches.cull_mode() {
        CompactCullMode::VisibilityBitset => (0, CULL_MODE_VISIBILITY, 0),
        CompactCullMode::FrustumAndLayer {
            frustum_planes: view_planes,
            culling_mask,
        } => {
            frustum_planes[..PLANES_PER_VIEW].copy_from_slice(&view_planes);
            (culling_mask, CULL_MODE_FRUSTUM_LAYER, 1)
        }
    };
    CompactParamsGpu {
        frustum_planes,
        culling_mask,
        cull_mode,
        item_count: batches.item_count(),
        visibility_word_count: batches.visibility_word_count(),
        items_word_offset: batches.items_word_offset(),
        view_count,
        _pad1: 0,
        _pad2: 0,
    }
}

pub(crate) fn compact_params_for_views(batches: &OpaqueBatches, views: &[Mat4]) -> CompactParamsGpu {
    assert!(
        views.len() <= MAX_COMPACT_CULL_VIEWS,
        "shadow cull accepts at most {MAX_COMPACT_CULL_VIEWS} views, got {}",
        views.len()
    );
    let mut frustum_planes = [[0.0; 4]; MAX_COMPACT_CULL_PLANES];
    for (view_idx, &vp) in views.iter().enumerate() {
        let packed = frustum_planes_from_frustum(&Frustum::from_view_proj(vp));
        let base = view_idx * PLANES_PER_VIEW;
        frustum_planes[base..base + PLANES_PER_VIEW].copy_from_slice(&packed);
    }
    CompactParamsGpu {
        frustum_planes,
        culling_mask: 0,
        cull_mode: CULL_MODE_FRUSTUM_UNION,
        item_count: batches.item_count(),
        visibility_word_count: batches.visibility_word_count(),
        items_word_offset: batches.items_word_offset(),
        view_count: views.len() as u32,
        _pad1: 0,
        _pad2: 0,
    }
}

pub(crate) fn shadow_cull_buffer_names(key: &str) -> (String, String) {
    (
        format!("shadow_cull_indirect_{key}"),
        format!("shadow_cull_instances_{key}"),
    )
}

pub(crate) fn compact_workgroup_count(item_count: u32) -> u32 {
    item_count.div_ceil(64)
}

pub(crate) struct CachedCompactPipeline {
    device: GpuDeviceId,
    bind_group_layout: BindGroupLayout,
    pipeline: ComputePipeline,
}

impl CachedCompactPipeline {
    pub(crate) fn get_or_build(world: &World, gpu: &GpuDevice) -> Option<Self> {
        let cache = world.get_resource::<ShaderVariantCache>()?;
        let package = crate::shader_package::fixed(cache.library(), "opaque_compact").ok()?;
        let shader = gpu
            .create_shader_module(&ShaderModuleDescriptor {
                label: Some("opaque_compact"),
                package: &package,
            })
            .ok()?;

        let entry = |binding, ty| BindGroupLayoutEntry {
            binding,
            visibility: ShaderStages::COMPUTE,
            ty,
            count: None,
        };
        let storage = |read_only| BindingType::Buffer {
            ty: BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let bind_group_layout = gpu
            .create_bind_group_layout(
                &BindGroupLayoutDescriptor::new(vec![
                    entry(
                        0,
                        BindingType::Buffer {
                            ty: BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                    ),
                    entry(1, storage(true)),
                    entry(2, storage(true)),
                    entry(3, storage(false)),
                    entry(4, storage(false)),
                ])
                .with_label("opaque_compact_bgl"),
            )
            .ok()?;

        let pipeline_layout = gpu
            .create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some("opaque_compact_layout"),
                bind_group_layouts: &[Some(&bind_group_layout)],
                immediate_size: 0,
            })
            .ok()?;

        let pipeline = gpu
            .create_compute_pipeline(&ComputePipelineDescriptor {
                label: Some("opaque_compact_pipeline"),
                layout: Some(&pipeline_layout),
                module: &shader,
                entry_point: Some("cs_main"),
                compilation_options: PipelineCompilationOptions::default(),
                cache: None,
            })
            .ok()?;

        Some(Self {
            device: gpu.id(),
            bind_group_layout,
            pipeline,
        })
    }
}

/// Runs the opaque visibility compaction shader ahead of every main-view opaque pass.
pub struct OpaqueCompactionFeature {
    params_stream: StreamedBuffer,
    input_stream: StreamedBuffer,
    pipeline: Arc<Mutex<Option<Arc<CachedCompactPipeline>>>>,
}

impl Default for OpaqueCompactionFeature {
    fn default() -> Self {
        Self::new()
    }
}

impl OpaqueCompactionFeature {
    pub fn new() -> Self {
        Self {
            params_stream: StreamedBuffer::new("opaque_compact_params", BufferUsages::UNIFORM | BufferUsages::COPY_DST),
            input_stream: StreamedBuffer::new("opaque_compact_input", BufferUsages::STORAGE | BufferUsages::COPY_DST),
            pipeline: Arc::new(Mutex::new(None)),
        }
    }
}

impl RenderFeature for OpaqueCompactionFeature {
    fn id(&self) -> &'static str {
        "acacia::opaque_compaction"
    }

    fn name(&self) -> &str {
        "Opaque Batch Compaction"
    }

    fn description(&self) -> &str {
        "Compacts visible opaque instances and builds indirect draw arguments on the GPU"
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Buffer(OPAQUE_INDIRECT_ARGS_BUFFER.into()),
            PipelineSlot::Buffer(OPAQUE_COMPACTED_INSTANCES_BUFFER.into()),
        ]
    }

    fn warm(&self, world: &World, _path: acacia_render::feature::RenderingPath) -> Result<(), String> {
        let Some(gpu) = world.get_resource::<GpuDevice>() else {
            return Ok(());
        };
        if world.get_resource::<ShaderVariantCache>().is_none() {
            return Ok(());
        }
        let mut guard = self.pipeline.lock().unwrap_or_else(PoisonError::into_inner);
        if guard.as_ref().is_none_or(|c| c.device != gpu.id()) {
            *guard = CachedCompactPipeline::get_or_build(world, &gpu).map(Arc::new);
        }
        if guard.is_none() {
            return Err("opaque compaction pipeline preparation failed".to_owned());
        }
        Ok(())
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        if graph.has_resource(OPAQUE_INDIRECT_ARGS_BUFFER) {
            return;
        }
        let Some(batches) = world.get_resource::<OpaqueBatches>() else {
            return;
        };
        if batches.is_empty() {
            return;
        }

        let (indirect_bytes, compacted_bytes) = compact_buffer_sizes(&batches);
        let params_stream = self.params_stream.clone();
        let input_stream = self.input_stream.clone();
        let cached_pipeline = Arc::clone(&self.pipeline);

        graph.add_compute_pass("opaque_compact", move |b| {
            b.write_buffer(
                OPAQUE_INDIRECT_ARGS_BUFFER,
                BufferUsages::INDIRECT | BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
                indirect_bytes,
            );
            b.write_buffer(
                OPAQUE_COMPACTED_INSTANCES_BUFFER,
                BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
                compacted_bytes,
            );
            b.set_compute_execute_with_world(move |ctx, world, res| {
                let Some(batches) = world.get_resource::<OpaqueBatches>() else {
                    return;
                };
                let params = compact_params(&batches);
                dispatch_compaction_pass(
                    ctx,
                    world,
                    res,
                    &batches,
                    &params,
                    OPAQUE_INDIRECT_ARGS_BUFFER,
                    OPAQUE_COMPACTED_INSTANCES_BUFFER,
                    &params_stream,
                    &input_stream,
                    None,
                    &cached_pipeline,
                );
            });
        });
    }
}

/// Warm the `opaque_compact` compute pipeline in the GPU pipeline cache ahead of the first frame.
pub(crate) fn warm_opaque_compaction_pipeline(world: &World) -> Result<(), String> {
    let Some(gpu) = world.get_resource::<GpuDevice>() else {
        return Ok(());
    };
    if world.get_resource::<ShaderVariantCache>().is_none() {
        return Ok(());
    }
    CachedCompactPipeline::get_or_build(world, &gpu)
        .map(|_| ())
        .ok_or_else(|| "opaque compaction pipeline preparation failed".to_owned())
}

/// Ensure GPU frustum/layer culling runs in `graph` for extra cameras and probe
/// captures even when a custom authored renderer omitted [`OpaqueCompactionFeature`].
pub(crate) fn ensure_gpu_cull_pass(graph: &mut RenderGraph, world: &World) {
    if graph.has_resource(OPAQUE_INDIRECT_ARGS_BUFFER) {
        return;
    }
    if !world
        .get_resource::<OpaqueBatches>()
        .is_some_and(|batches| batches.is_frustum_culled() && !batches.is_empty())
    {
        return;
    }
    static SHARED_CULL: OnceLock<OpaqueCompactionFeature> = OnceLock::new();
    SHARED_CULL
        .get_or_init(OpaqueCompactionFeature::new)
        .build(graph, world);
}

/// Dispatch the shared `opaque_compact` compute shader for one view or shadow pass.
///
/// When `templates_stream` is `Some`, indirect argument templates stream through
/// a persistent GPU buffer and copy on the GPU (`ctx.copy_buffer`), avoiding
/// per-frame CPU writes on still frames.
#[allow(clippy::too_many_arguments)]
pub(crate) fn dispatch_compaction_pass(
    ctx: &mut ComputePassContext<'_>,
    world: &World,
    res: &acacia_render::RenderResources<'_>,
    batches: &OpaqueBatches,
    params: &CompactParamsGpu,
    indirect_name: &str,
    compacted_name: &str,
    params_stream: &StreamedBuffer,
    input_stream: &StreamedBuffer,
    templates_stream: Option<&StreamedBuffer>,
    cached_pipeline: &Arc<Mutex<Option<Arc<CachedCompactPipeline>>>>,
) {
    if batches.is_empty() {
        return;
    }
    let Some(indirect_buf) = super::draw::graph_buffer(res, indirect_name) else {
        return;
    };
    let Some(compacted_buf) = super::draw::graph_buffer(res, compacted_name) else {
        return;
    };
    let template_bytes = bytemuck::cast_slice(batches.indirect_templates());
    if !template_bytes.is_empty() {
        if let Some(stream) = templates_stream {
            let Ok(src) = stream.write(res.gpu, template_bytes, |buf, bytes| {
                ctx.write_buffer(buf, 0, bytes);
            }) else {
                return;
            };
            ctx.copy_buffer(&src, 0, indirect_buf, 0, template_bytes.len() as u64);
        } else {
            ctx.write_buffer(indirect_buf, 0, template_bytes);
        }
    }
    let Some(table_buf) = world
        .get_resource::<InstanceTable>()
        .and_then(|table| table.buffer())
        .and_then(|handle| res.buffers.get(handle).ok())
    else {
        return;
    };
    let cached = {
        let mut guard = cached_pipeline.lock().unwrap_or_else(PoisonError::into_inner);
        if guard.as_ref().is_none_or(|c| c.device != res.gpu.id()) {
            *guard = CachedCompactPipeline::get_or_build(world, res.gpu).map(Arc::new);
        }
        let Some(c) = guard.as_ref() else {
            return;
        };
        Arc::clone(c)
    };
    let Ok(params_buf) = params_stream.write(res.gpu, bytemuck::bytes_of(params), |buf, bytes| {
        ctx.write_buffer(buf, 0, bytes);
    }) else {
        return;
    };
    let input_bytes = bytemuck::cast_slice(batches.compact_input_words());
    let Ok(input_buf) = input_stream.write(res.gpu, input_bytes, |buf, bytes| {
        ctx.write_buffer(buf, 0, bytes);
    }) else {
        return;
    };
    let Ok(bind_group) = res.gpu.create_bind_group(&BindGroupDescriptor {
        label: Some("opaque_compact_bg"),
        layout: &cached.bind_group_layout,
        entries: &[
            BindGroupEntry {
                binding: 0,
                resource: params_buf.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 1,
                resource: table_buf.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 2,
                resource: input_buf.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 3,
                resource: indirect_buf.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 4,
                resource: compacted_buf.as_entire_binding(),
            },
        ],
    }) else {
        return;
    };
    let workgroups = compact_workgroup_count(batches.item_count());
    let pass = ctx.pass();
    pass.set_pipeline(&cached.pipeline);
    pass.set_bind_group(0, &bind_group, &[]);
    pass.dispatch_workgroups(workgroups, 1, 1);
}

/// Which stream pool owns a shadow compaction pass's view-frustum uniform slots.
#[derive(Clone, Copy)]
pub(crate) enum ShadowCullScope {
    Frame,
    Output,
}

/// Add one GPU frustum-union compaction pass for a shadow view or multiview window.
pub(crate) fn add_shadow_compaction_pass(
    graph: &mut RenderGraph,
    key: &str,
    plan: Arc<OpaqueBatches>,
    views: &[Mat4],
    scope: ShadowCullScope,
    params_slot: usize,
) -> (String, String) {
    let (indirect_name, compacted_name) = shadow_cull_buffer_names(key);
    let (indirect_bytes, compacted_bytes) = compact_buffer_sizes(&plan);
    let params = compact_params_for_views(&plan, views);
    let pass_name = format!("cull_shadow_{key}");
    let indirect_out = indirect_name.clone();
    let compacted_out = compacted_name.clone();

    graph.add_compute_pass(&pass_name, move |b| {
        b.write_buffer(
            &indirect_out,
            BufferUsages::INDIRECT | BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
            indirect_bytes,
        );
        b.write_buffer(
            &compacted_out,
            BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
            compacted_bytes,
        );
        b.set_compute_execute_with_world(move |ctx, world, res| {
            let Some(shadow_pipeline) = world.get_resource::<crate::shadow_feature::ShadowDepthPipelineRes>() else {
                return;
            };
            let params_stream = shadow_pipeline.cull_params(scope, params_slot);
            let input_stream = shadow_pipeline.cull_input(scope, params_slot);
            let templates_stream = shadow_pipeline.cull_templates(scope, params_slot);
            dispatch_compaction_pass(
                ctx,
                world,
                res,
                &plan,
                &params,
                &indirect_out,
                &compacted_out,
                &params_stream,
                &input_stream,
                Some(&templates_stream),
                &shadow_pipeline.cull_pipeline,
            );
        });
    });

    (indirect_name, compacted_name)
}

/// Shared instance-table group layout descriptor helper for fallback bind groups.
pub(crate) fn fallback_model_layout(gpu: &acacia_gpu::GpuDevice) -> Result<BindGroupLayout, acacia_gpu::GpuError> {
    gpu.create_bind_group_layout(
        &BindGroupLayoutDescriptor::new(INSTANCE_TABLE_LAYOUT_ENTRIES.to_vec()).with_label("opaque_compact_model"),
    )
}
