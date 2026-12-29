use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};

use acacia_ecs::{Resource, World};
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, Buffer, ComputePass, ComputePipeline,
    ComputePipelineDescriptor, PipelineCompilationOptions, PipelineLayoutDescriptor, ShaderModuleDescriptor,
};
use acacia_gpu::{GpuDevice, GpuDeviceId, GpuError, StreamedBuffer};
use acacia_render::keyed_sort::KeyedSort;
use acacia_render::{ComputePassContext, RenderResources, VirtualResourceId};
use acacia_render3d::InstanceTable;
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, BufferUsages, ShaderStages,
};
use acacia_shader::{PipelineBatch, ShaderError, ShaderVariantCache};

use crate::opaque_batches::draw::graph_buffer;
use crate::opaque_batches::transparent::TransparentPlan;
use crate::opaque_batches::transparent::keys::{
    compact_copy_kind, compact_write_kind, encode_sort_passes, resolve_transparent_view_params,
};
use crate::opaque_batches::transparent::{CompactCopyKind, CompactWriteKind};

struct TransparentSortInner {
    params_stream: StreamedBuffer,
    input_stream: StreamedBuffer,
    passes_stream: StreamedBuffer,
    cached: Mutex<Option<(GpuDeviceId, Arc<CullSortGpu>)>>,
}

impl Default for TransparentSortInner {
    fn default() -> Self {
        Self {
            params_stream: StreamedBuffer::new(
                "transparent_cull_params",
                BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            ),
            input_stream: StreamedBuffer::new(
                "transparent_packed_input",
                BufferUsages::STORAGE | BufferUsages::COPY_DST,
            ),
            passes_stream: StreamedBuffer::new(
                "transparent_sort_passes",
                BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            ),
            cached: Mutex::new(None),
        }
    }
}

/// Cached GPU pipelines and streamed upload buffers for per-view transparent
/// culling, sorting, and instance compaction.
#[derive(Clone, Default)]
pub(crate) struct TransparentSortState(Arc<TransparentSortInner>);

impl Resource for TransparentSortState {}

/// Pass-local buffers shared from Pass 1 (`transparent_cull_sort`) to Pass 2
/// (`transparent_compact`) within a single submission so streamed buffers are
/// written at most once per frame.
#[derive(Clone, Default)]
pub(crate) struct PassFrameBuffers(Arc<Mutex<Option<FrameBuffers>>>);

struct FrameBuffers {
    params: Buffer,
    input: Buffer,
    gpu: Arc<CullSortGpu>,
}

struct CullSortGpu {
    sort: KeyedSort,
    cull_and_keys_bgl: BindGroupLayout,
    cull_and_keys: ComputePipeline,
    write_single_bgl: BindGroupLayout,
    write_single: ComputePipeline,
    write_multi_mesh_bgl: BindGroupLayout,
    write_multi_mesh: ComputePipeline,
    write_interleaved: ComputePipeline,
    write_multi_group_bgl: BindGroupLayout,
    write_multi_group: ComputePipeline,
    compact_bgl: BindGroupLayout,
    compact_single: ComputePipeline,
    compact_multi_group: ComputePipeline,
}

impl CullSortGpu {
    fn new(gpu: &GpuDevice, cache: &ShaderVariantCache) -> Result<Self, ShaderError> {
        let shaders = cache.library();
        let write_pkg = crate::shader_package::fixed(shaders, "transparent_cull_sort")?;
        let compact_pkg = crate::shader_package::variant(
            shaders,
            "transparent_cull_sort",
            BTreeSet::from(["COMPACT_READ".into()]),
        )?;

        let write_module = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("transparent_cull_sort.write"),
            package: &write_pkg,
        })?;
        let compact_module = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("transparent_cull_sort.compact"),
            package: &compact_pkg,
        })?;

        let bgl_entry = |binding, ty| BindGroupLayoutEntry {
            binding,
            visibility: ShaderStages::COMPUTE,
            ty,
            count: None,
        };
        let uniform = |binding| {
            bgl_entry(
                binding,
                BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
            )
        };
        let storage = |binding, read_only| {
            bgl_entry(
                binding,
                BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
            )
        };

        let cull_and_keys_bgl = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![
                uniform(0),
                storage(1, true),
                storage(2, true),
                storage(3, false),
                storage(4, false),
            ])
            .with_label("transparent.cull_and_keys.bgl"),
        )?;

        let write_single_bgl = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![uniform(0), storage(2, true), storage(4, true), storage(5, false)])
                .with_label("transparent.write_single.bgl"),
        )?;

        let write_multi_mesh_bgl = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![uniform(0), storage(2, true), storage(3, true), storage(5, false)])
                .with_label("transparent.write_multi_mesh.bgl"),
        )?;

        let write_multi_group_bgl = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![uniform(0), storage(2, true), storage(3, false), storage(5, false)])
                .with_label("transparent.write_multi_group.bgl"),
        )?;

        let compact_bgl = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![
                uniform(0),
                storage(1, true),
                storage(2, true),
                storage(3, true),
                storage(6, false),
            ])
            .with_label("transparent.compact.bgl"),
        )?;

        let make_pipeline = |label, layout: &BindGroupLayout, module, entry| -> Result<ComputePipeline, GpuError> {
            let pl = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(layout)],
                immediate_size: 0,
            })?;
            gpu.create_compute_pipeline(&ComputePipelineDescriptor {
                label: Some(label),
                layout: Some(&pl),
                module,
                entry_point: Some(entry),
                compilation_options: PipelineCompilationOptions::default(),
                cache: None,
            })
        };
        let mut batch = PipelineBatch::default();

        let sort = batch.take(KeyedSort::new(gpu, shaders));
        let cull_and_keys = batch.take(make_pipeline(
            "transparent.cs_cull_and_keys",
            &cull_and_keys_bgl,
            &write_module,
            "cs_cull_and_keys",
        ));
        let write_single = batch.take(make_pipeline(
            "transparent.cs_write_single_indirect",
            &write_single_bgl,
            &compact_module,
            "cs_write_single_indirect",
        ));
        let write_multi_mesh = batch.take(make_pipeline(
            "transparent.cs_write_indirect_multi_mesh",
            &write_multi_mesh_bgl,
            &compact_module,
            "cs_write_indirect_multi_mesh",
        ));
        let write_interleaved = batch.take(make_pipeline(
            "transparent.cs_write_indirect_interleaved",
            &write_multi_mesh_bgl,
            &compact_module,
            "cs_write_indirect_interleaved",
        ));
        let write_multi_group = batch.take(make_pipeline(
            "transparent.cs_write_indirect_multi_group",
            &write_multi_group_bgl,
            &write_module,
            "cs_write_indirect_multi_group",
        ));
        let compact_single = batch.take(make_pipeline(
            "transparent.cs_compact_single",
            &compact_bgl,
            &compact_module,
            "cs_compact_single",
        ));
        let compact_multi_group = batch.take(make_pipeline(
            "transparent.cs_compact_multi_group",
            &compact_bgl,
            &compact_module,
            "cs_compact_multi_group",
        ));
        batch.finish()?;

        Ok(Self {
            sort: sort.expect("a finished batch built every pipeline"),
            cull_and_keys: cull_and_keys.expect("a finished batch built every pipeline"),
            write_single: write_single.expect("a finished batch built every pipeline"),
            write_multi_mesh: write_multi_mesh.expect("a finished batch built every pipeline"),
            write_interleaved: write_interleaved.expect("a finished batch built every pipeline"),
            write_multi_group: write_multi_group.expect("a finished batch built every pipeline"),
            compact_single: compact_single.expect("a finished batch built every pipeline"),
            compact_multi_group: compact_multi_group.expect("a finished batch built every pipeline"),
            cull_and_keys_bgl,
            write_single_bgl,
            write_multi_mesh_bgl,
            write_multi_group_bgl,
            compact_bgl,
        })
    }
}

impl TransparentSortState {
    pub(crate) fn obtain(world: &World) -> Self {
        world
            .get_resource::<Self>()
            .map(|state| state.clone())
            .unwrap_or_default()
    }

    pub(crate) fn warm(&self, world: &World) -> Result<(), acacia_render::PipelineWarmupError> {
        let Some(gpu) = world.get_resource::<GpuDevice>() else {
            return Ok(());
        };
        let Some(cache) = world.get_resource::<ShaderVariantCache>() else {
            return Ok(());
        };
        self.get_or_init_gpu(&gpu, &cache)?;
        Ok(())
    }

    fn get_or_init_gpu(&self, gpu: &GpuDevice, cache: &ShaderVariantCache) -> Result<Arc<CullSortGpu>, ShaderError> {
        let mut guard = self.0.cached.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((device_id, cached)) = guard.as_ref()
            && *device_id == gpu.id()
        {
            return Ok(cached.clone());
        }
        let created = Arc::new(CullSortGpu::new(gpu, cache)?);
        *guard = Some((gpu.id(), created.clone()));
        Ok(created)
    }
}

#[derive(Clone, Copy)]
pub(super) struct CullSortBuffers {
    pub(super) sort_entries: VirtualResourceId,
    pub(super) sort_meta: VirtualResourceId,
}

#[derive(Clone, Copy)]
pub(super) struct CompactBuffers {
    pub(super) sort_entries: VirtualResourceId,
    pub(super) sort_meta: VirtualResourceId,
    pub(super) indirect_args: VirtualResourceId,
    pub(super) compacted_instances: VirtualResourceId,
}

pub(super) fn record_cull_sort_pass(
    ctx: &mut ComputePassContext<'_>,
    world: &World,
    res: &RenderResources<'_>,
    state: &TransparentSortState,
    plan: &TransparentPlan,
    shared: &PassFrameBuffers,
    buffers: CullSortBuffers,
) {
    let (Some(table_handle), Some(shader_cache)) = (
        world
            .get_resource::<InstanceTable>()
            .as_deref()
            .and_then(InstanceTable::buffer),
        world.get_resource::<ShaderVariantCache>(),
    ) else {
        return;
    };
    let Ok(instances_buf) = res.buffers.get(table_handle) else {
        return;
    };
    let (Some(sort_entries_buf), Some(sort_meta_buf)) = (
        graph_buffer(res, buffers.sort_entries),
        graph_buffer(res, buffers.sort_meta),
    ) else {
        return;
    };
    let cull_gpu = match state.get_or_init_gpu(res.gpu, &shader_cache) {
        Ok(cull_gpu) => cull_gpu,
        Err(error) => {
            if !error.is_pipeline_not_ready() {
                tracing::warn!(%error, "transparent_cull_sort: failed to initialize compute pipelines");
            }
            return;
        }
    };

    ctx.write_buffer(sort_meta_buf, 0, &[0u8; 4]);

    let view = resolve_transparent_view_params(world);
    let gpu_params = plan.build_params(view);
    let Ok(params_buf) = state
        .0
        .params_stream
        .write(res.gpu, bytemuck::bytes_of(&gpu_params), |buf, bytes| {
            ctx.write_buffer(buf, 0, bytes);
        })
    else {
        return;
    };
    let input_words = plan.packed_input_words();
    let Ok(input_buf) = state
        .0
        .input_stream
        .write(res.gpu, bytemuck::cast_slice(&input_words), |buf, bytes| {
            ctx.write_buffer(buf, 0, bytes);
        })
    else {
        return;
    };

    let Ok(cull_bg) = res.gpu.create_bind_group(&BindGroupDescriptor {
        lifetime: acacia_rhi::BindGroupLifetime::Transient,
        label: Some("transparent.cull_and_keys.bg"),
        layout: &cull_gpu.cull_and_keys_bgl,
        entries: &[
            BindGroupEntry {
                binding: 0,
                resource: params_buf.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 1,
                resource: instances_buf.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 2,
                resource: input_buf.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 3,
                resource: sort_entries_buf.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 4,
                resource: sort_meta_buf.as_entire_binding(),
            },
        ],
    }) else {
        return;
    };

    let sort_passes = plan.sort_layout.passes();
    let (pass_bytes, pass_offsets) =
        encode_sort_passes(&sort_passes, res.gpu.limits().min_uniform_buffer_offset_alignment);
    let sort_bg = if pass_offsets.is_empty() {
        None
    } else {
        let Ok(passes_buf) = state.0.passes_stream.write(res.gpu, &pass_bytes, |buf, bytes| {
            ctx.write_buffer(buf, 0, bytes);
        }) else {
            return;
        };
        let Ok(bg) = cull_gpu.sort.bind_group(
            res.gpu,
            &passes_buf,
            sort_entries_buf,
            acacia_rhi::BindGroupLifetime::Transient,
        ) else {
            return;
        };
        Some(bg)
    };

    *shared.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(FrameBuffers {
        params: params_buf,
        input: input_buf,
        gpu: cull_gpu.clone(),
    });

    let pass: &mut ComputePass<'_> = ctx.pass();
    pass.set_pipeline(&cull_gpu.cull_and_keys);
    pass.set_bind_group(0, &cull_bg, &[]);
    pass.dispatch_workgroups(plan.cull_workgroups(), 1, 1);

    if let Some(ref bg) = sort_bg {
        cull_gpu.sort.encode(pass, bg, plan.sort_layout, &pass_offsets);
    }
}

pub(super) fn record_compact_pass(
    ctx: &mut ComputePassContext<'_>,
    world: &World,
    res: &RenderResources<'_>,
    plan: &TransparentPlan,
    shared: &PassFrameBuffers,
    buffers: CompactBuffers,
) {
    let (Some(sort_entries_buf), Some(sort_meta_buf), Some(indirect_args_buf), Some(compacted_buf)) = (
        graph_buffer(res, buffers.sort_entries),
        graph_buffer(res, buffers.sort_meta),
        graph_buffer(res, buffers.indirect_args),
        graph_buffer(res, buffers.compacted_instances),
    ) else {
        return;
    };
    let Some(frame) = shared.0.lock().unwrap_or_else(PoisonError::into_inner).take() else {
        let zero_bytes = vec![0u8; indirect_args_buf.size() as usize];
        ctx.write_buffer(indirect_args_buf, 0, &zero_bytes);
        return;
    };
    let Some(instances_handle) = world
        .get_resource::<InstanceTable>()
        .as_deref()
        .and_then(InstanceTable::buffer)
    else {
        let zero_bytes = vec![0u8; indirect_args_buf.size() as usize];
        ctx.write_buffer(indirect_args_buf, 0, &zero_bytes);
        return;
    };
    let Ok(instances_buf) = res.buffers.get(instances_handle) else {
        let zero_bytes = vec![0u8; indirect_args_buf.size() as usize];
        ctx.write_buffer(indirect_args_buf, 0, &zero_bytes);
        return;
    };

    let gpu = &frame.gpu;
    let pass: &mut ComputePass<'_> = ctx.pass();

    match compact_write_kind(plan.mode) {
        CompactWriteKind::Single => {
            let Ok(write_bg) = res.gpu.create_bind_group(&BindGroupDescriptor {
                lifetime: acacia_rhi::BindGroupLifetime::Transient,
                label: Some("transparent.write_single.bg"),
                layout: &gpu.write_single_bgl,
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: frame.params.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: frame.input.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 4,
                        resource: sort_meta_buf.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 5,
                        resource: indirect_args_buf.as_entire_binding(),
                    },
                ],
            }) else {
                return;
            };
            pass.set_pipeline(&gpu.write_single);
            pass.set_bind_group(0, &write_bg, &[]);
            pass.dispatch_workgroups(1, 1, 1);
        }
        kind @ (CompactWriteKind::MultiMesh | CompactWriteKind::Interleaved) => {
            let Ok(write_bg) = res.gpu.create_bind_group(&BindGroupDescriptor {
                lifetime: acacia_rhi::BindGroupLifetime::Transient,
                label: Some("transparent.write_multi_mesh.bg"),
                layout: &gpu.write_multi_mesh_bgl,
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: frame.params.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: frame.input.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 3,
                        resource: sort_entries_buf.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 5,
                        resource: indirect_args_buf.as_entire_binding(),
                    },
                ],
            }) else {
                return;
            };
            let pipeline = match kind {
                CompactWriteKind::MultiMesh => &gpu.write_multi_mesh,
                CompactWriteKind::Interleaved => &gpu.write_interleaved,
                CompactWriteKind::Single | CompactWriteKind::Grouped => unreachable!(),
            };
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &write_bg, &[]);
            pass.dispatch_workgroups(plan.candidate_workgroups(), 1, 1);
        }
        CompactWriteKind::Grouped => {
            let Ok(write_bg) = res.gpu.create_bind_group(&BindGroupDescriptor {
                lifetime: acacia_rhi::BindGroupLifetime::Transient,
                label: Some("transparent.write_multi_group.bg"),
                layout: &gpu.write_multi_group_bgl,
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: frame.params.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: frame.input.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 3,
                        resource: sort_entries_buf.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 5,
                        resource: indirect_args_buf.as_entire_binding(),
                    },
                ],
            }) else {
                return;
            };
            pass.set_pipeline(&gpu.write_multi_group);
            pass.set_bind_group(0, &write_bg, &[]);
            pass.dispatch_workgroups(plan.group_workgroups(), 1, 1);
        }
    }

    let Ok(compact_bg) = res.gpu.create_bind_group(&BindGroupDescriptor {
        lifetime: acacia_rhi::BindGroupLifetime::Transient,
        label: Some("transparent.compact.bg"),
        layout: &gpu.compact_bgl,
        entries: &[
            BindGroupEntry {
                binding: 0,
                resource: frame.params.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 1,
                resource: instances_buf.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 2,
                resource: frame.input.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 3,
                resource: sort_entries_buf.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 6,
                resource: compacted_buf.as_entire_binding(),
            },
        ],
    }) else {
        return;
    };
    let compact_pipeline = match compact_copy_kind(plan.mode) {
        CompactCopyKind::MultiGroup => &gpu.compact_multi_group,
        CompactCopyKind::Single => &gpu.compact_single,
    };
    pass.set_pipeline(compact_pipeline);
    pass.set_bind_group(0, &compact_bg, &[]);
    pass.dispatch_workgroups(plan.candidate_workgroups(), 1, 1);
}
