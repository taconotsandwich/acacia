//! GPU visibility compaction compute pass for [`OpaqueBatches`].

use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use acacia_ecs::World;
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, ComputePipeline, ComputePipelineDescriptor,
    PipelineCompilationOptions, PipelineLayoutDescriptor, ShaderModuleDescriptor,
};
use acacia_gpu::{GpuDevice, GpuDeviceId, StreamedBuffer};
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render3d::{INSTANCE_TABLE_LAYOUT_ENTRIES, InstanceData, InstanceTable};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, BufferUsages, ShaderStages,
};
use acacia_shader::ShaderVariantCache;
use bytemuck::{Pod, Zeroable};

use super::{CompactCullMode, OPAQUE_COMPACTED_INSTANCES_BUFFER, OPAQUE_INDIRECT_ARGS_BUFFER, OpaqueBatches};

const INDIRECT_ARGS_BYTES: u64 = std::mem::size_of::<acacia_render3d::DrawIndexedIndirectArgs>() as u64;
const INSTANCE_DATA_BYTES: u64 = std::mem::size_of::<InstanceData>() as u64;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct CompactParamsGpu {
    pub frustum_planes: [[f32; 4]; 6],
    pub culling_mask: u32,
    pub cull_mode: u32,
    pub item_count: u32,
    pub visibility_word_count: u32,
    pub items_word_offset: u32,
    pub _pad0: u32,
    pub _pad1: u32,
    pub _pad2: u32,
}

const _: () = assert!(std::mem::size_of::<CompactParamsGpu>() == 128);

pub(crate) fn compact_buffer_sizes(batches: &OpaqueBatches) -> (u64, u64) {
    let indirect_bytes = (batches.indirect_templates().len() as u64).max(1) * INDIRECT_ARGS_BYTES;
    let compacted_bytes = u64::from(batches.total_compacted_slots()).max(1) * INSTANCE_DATA_BYTES;
    (indirect_bytes, compacted_bytes)
}

pub(crate) fn compact_params(batches: &OpaqueBatches) -> CompactParamsGpu {
    let (frustum_planes, culling_mask, cull_mode) = match batches.cull_mode() {
        CompactCullMode::VisibilityBitset => ([[0.0; 4]; 6], 0, 0),
        CompactCullMode::FrustumAndLayer {
            frustum_planes,
            culling_mask,
        } => (frustum_planes, culling_mask, 1),
    };
    CompactParamsGpu {
        frustum_planes,
        culling_mask,
        cull_mode,
        item_count: batches.item_count(),
        visibility_word_count: batches.visibility_word_count(),
        items_word_offset: batches.items_word_offset(),
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

pub(crate) fn compact_workgroup_count(item_count: u32) -> u32 {
    item_count.div_ceil(64)
}

struct CachedCompactPipeline {
    device: GpuDeviceId,
    bind_group_layout: BindGroupLayout,
    pipeline: ComputePipeline,
}

impl CachedCompactPipeline {
    fn get_or_build(world: &World, gpu: &GpuDevice) -> Option<Self> {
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
                if batches.is_empty() {
                    return;
                }
                let Some(indirect_id) = res.resource_names.get(OPAQUE_INDIRECT_ARGS_BUFFER).copied() else {
                    return;
                };
                let Some(indirect_handle) = res.allocations.buffer_handle(indirect_id) else {
                    return;
                };
                let Ok(indirect_buf) = res.buffers.get(indirect_handle) else {
                    return;
                };

                ctx.write_buffer(indirect_buf, 0, bytemuck::cast_slice(batches.indirect_templates()));

                let Some(compacted_id) = res.resource_names.get(OPAQUE_COMPACTED_INSTANCES_BUFFER).copied() else {
                    return;
                };
                let Some(compacted_handle) = res.allocations.buffer_handle(compacted_id) else {
                    return;
                };
                let Ok(compacted_buf) = res.buffers.get(compacted_handle) else {
                    return;
                };

                let Some(table) = world.get_resource::<InstanceTable>() else {
                    return;
                };
                let Some(table_handle) = table.buffer() else {
                    return;
                };
                let Ok(table_buf) = res.buffers.get(table_handle) else {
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

                let params = compact_params(&batches);
                let Ok(params_buf) = params_stream.write(res.gpu, bytemuck::bytes_of(&params), |buf, bytes| {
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

/// Shared instance-table group layout descriptor helper for fallback bind groups.
pub(crate) fn fallback_model_layout(gpu: &acacia_gpu::GpuDevice) -> Result<BindGroupLayout, acacia_gpu::GpuError> {
    gpu.create_bind_group_layout(
        &BindGroupLayoutDescriptor::new(INSTANCE_TABLE_LAYOUT_ENTRIES.to_vec()).with_label("opaque_compact_model"),
    )
}
