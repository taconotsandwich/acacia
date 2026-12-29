//! Two-phase HiZ occlusion compute passes integrated with [`super::OpaqueBatches`] compaction.

use std::sync::{Arc, Mutex, PoisonError};

use acacia_ecs::World;
use acacia_gpu::StreamedBuffer;
use acacia_gpu::api::{BindGroupDescriptor, BindGroupEntry, Buffer};
use acacia_render::engine::RhiRenderGraph;
use acacia_rhi::BufferUsages;
use bytemuck::{Pod, Zeroable};
use glam::Mat4;

use super::compact::{
    CachedCompactPipeline, CompactParamsGpu, compact_buffer_sizes, compact_params_for_phase2, compact_workgroup_count,
    dispatch_compaction_pass,
};
use super::hiz_history::{
    DEFAULT_HIZ_MAX_MIPS, HiZPyramidLayout, active_view_projection, hiz_batch_limit_for_mode, phase2_header_words,
    phase2_input_byte_size, phase2_items_word_offset, readable_view_hiz, record_hiz_history_copy,
};
use super::{
    CompactCullMode, OPAQUE_HIZ_PHASE1_INPUT_BUFFER, OPAQUE_HIZ_PHASE2_FILTERED_BUFFER, OPAQUE_HIZ_PHASE2_INPUT_BUFFER,
    OPAQUE_PHASE2_COMPACTED_INSTANCES_BUFFER, OPAQUE_PHASE2_INDIRECT_ARGS_BUFFER, OpaqueBatches,
};

const OPAQUE_HIZ_PHASE2_SCRATCH_BUFFER: &str = "opaque_hiz_phase2_scratch";

/// GPU-side `HiZCompactParams` matching `shaders/cull/opaque_compact.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct HiZCompactParamsGpu {
    pub view_proj: [f32; 16],
    pub viewport_size: [f32; 2],
    pub hiz_mip_count: u32,
    pub item_count: u32,
    pub visibility_word_count: u32,
    pub items_word_offset: u32,
    pub phase2_items_word_offset: u32,
    pub hiz_batch_limit: u32,
}

const _: () = assert!(std::mem::size_of::<HiZCompactParamsGpu>() == 96);

pub(crate) fn hiz_phase1_params(
    batches: &OpaqueBatches,
    prev_view_proj: Mat4,
    layout: HiZPyramidLayout,
    two_phase_deferred: bool,
) -> HiZCompactParamsGpu {
    let batch_count = batches.indirect_templates().len() as u32;
    HiZCompactParamsGpu {
        view_proj: prev_view_proj.to_cols_array(),
        viewport_size: [layout.width as f32, layout.height as f32],
        hiz_mip_count: layout.mip_count,
        item_count: batches.item_count(),
        visibility_word_count: batches.visibility_word_count(),
        items_word_offset: batches.items_word_offset(),
        phase2_items_word_offset: if two_phase_deferred {
            phase2_items_word_offset(batch_count)
        } else {
            0
        },
        hiz_batch_limit: hiz_batch_limit_for_mode(batches, two_phase_deferred),
    }
}

pub(crate) fn hiz_phase2_params(
    batches: &OpaqueBatches,
    current_view_proj: Mat4,
    layout: HiZPyramidLayout,
) -> HiZCompactParamsGpu {
    let batch_count = batches.indirect_templates().len() as u32;
    HiZCompactParamsGpu {
        view_proj: current_view_proj.to_cols_array(),
        viewport_size: [layout.width as f32, layout.height as f32],
        hiz_mip_count: layout.mip_count,
        item_count: batches.item_count(),
        visibility_word_count: 1,
        items_word_offset: phase2_items_word_offset(batch_count),
        phase2_items_word_offset: phase2_items_word_offset(batch_count),
        hiz_batch_limit: hiz_batch_limit_for_mode(batches, true),
    }
}

/// Add the phase-1 HiZ occlusion test pass ahead of `opaque_compact` when the
/// active main view has a valid prior-frame HiZ history.
///
/// Returns `true` when `opaque_hiz_phase1` was added and `opaque_compact`
/// should consume [`OPAQUE_HIZ_PHASE1_INPUT_BUFFER`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn maybe_add_hiz_phase1_pass(
    graph: &mut RhiRenderGraph,
    world: &World,
    batches: &OpaqueBatches,
    input_stream: &StreamedBuffer,
    hiz_params_stream: &StreamedBuffer,
    phase2_header_stream: &StreamedBuffer,
    cached_pipeline: &Arc<Mutex<Option<Arc<CachedCompactPipeline>>>>,
) -> bool {
    if graph.sample_count() > 1 || batches.cull_mode() != CompactCullMode::VisibilityBitset {
        return false;
    }
    let two_phase_deferred = graph.schedules_feature("acacia::gbuffer_phase2");
    let hiz_batch_limit = hiz_batch_limit_for_mode(batches, two_phase_deferred);
    if hiz_batch_limit == 0 {
        return false;
    }
    let Some((prev_hiz_buf, prev_view_proj, layout)) =
        readable_view_hiz(world, graph.viewport_width(), graph.viewport_height())
    else {
        return false;
    };

    let phase1_bytes = (batches.compact_input_words().len() as u64).max(1) * 4;
    let batch_count = batches.indirect_templates().len() as u32;
    let phase2_buf_name = if two_phase_deferred {
        OPAQUE_HIZ_PHASE2_INPUT_BUFFER
    } else {
        OPAQUE_HIZ_PHASE2_SCRATCH_BUFFER
    };
    let phase2_bytes = if two_phase_deferred {
        phase2_input_byte_size(batch_count, batches.item_count())
    } else {
        4
    };
    let hiz_params = hiz_phase1_params(batches, prev_view_proj, layout, two_phase_deferred);
    let input_stream = input_stream.clone();
    let hiz_params_stream = hiz_params_stream.clone();
    let phase2_header_stream = phase2_header_stream.clone();
    let cached_pipeline = Arc::clone(cached_pipeline);

    graph.add_compute_pass("opaque_hiz_phase1", move |b| {
        let phase1_id = b.write_buffer(
            OPAQUE_HIZ_PHASE1_INPUT_BUFFER,
            BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
            phase1_bytes,
        );
        let phase2_id = b.write_buffer(
            phase2_buf_name,
            BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
            phase2_bytes,
        );
        b.set_compute_execute_with_world(move |ctx, world, res| {
            let Some(batches) = world.get_resource::<OpaqueBatches>() else {
                return;
            };
            if batches.is_empty() {
                return;
            }
            let Some(phase1_buf) = super::draw::graph_buffer(res, phase1_id) else {
                return;
            };
            let Some(phase2_buf) = super::draw::graph_buffer(res, phase2_id) else {
                return;
            };
            let Some(table_buf) = world
                .get_resource::<acacia_render3d::InstanceTable>()
                .and_then(|table| table.buffer())
                .and_then(|handle| res.buffers.get(handle).ok())
            else {
                return;
            };
            let Some(cached) = resolve_pipeline(&cached_pipeline, world, res.gpu) else {
                return;
            };

            let input_bytes = bytemuck::cast_slice(batches.compact_input_words());
            let Ok(input_src) = input_stream.write(res.gpu, input_bytes, |buf, bytes| {
                ctx.write_buffer(buf, 0, bytes);
            }) else {
                return;
            };
            ctx.copy_buffer(&input_src, 0, phase1_buf, 0, input_bytes.len() as u64);

            let header_words = if two_phase_deferred {
                phase2_header_words(&batches)
            } else {
                vec![0u32]
            };
            let header_bytes: &[u8] = bytemuck::cast_slice(&header_words);
            let Ok(header_src) = phase2_header_stream.write(res.gpu, header_bytes, |buf, bytes| {
                ctx.write_buffer(buf, 0, bytes);
            }) else {
                return;
            };
            ctx.copy_buffer(&header_src, 0, phase2_buf, 0, header_bytes.len() as u64);

            let Ok(params_buf) = hiz_params_stream.write(res.gpu, bytemuck::bytes_of(&hiz_params), |buf, bytes| {
                ctx.write_buffer(buf, 0, bytes);
            }) else {
                return;
            };
            let Ok(bind_group) = res.gpu.create_bind_group(&BindGroupDescriptor {
                lifetime: acacia_rhi::BindGroupLifetime::Transient,
                label: Some("opaque_hiz_phase1_bg"),
                layout: &cached.hiz_phase1_bgl,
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
                        resource: prev_hiz_buf.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 3,
                        resource: phase1_buf.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 4,
                        resource: phase2_buf.as_entire_binding(),
                    },
                ],
            }) else {
                return;
            };
            let workgroups = compact_workgroup_count(batches.item_count());
            let pass = ctx.pass();
            pass.set_pipeline(&cached.hiz_phase1_pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(workgroups, 1, 1);
        });
    });

    true
}

/// Add the mid-frame HiZ history save plus phase-2 re-test and compaction passes
/// after `hiz_build` on the Deferred path.
///
/// Returns `true` when phase-2 draw buffers were produced and `gbuffer_phase2`
/// should draw disoccluded G-buffer instances.
#[allow(clippy::too_many_arguments)]
pub(crate) fn add_hiz_phase2_compaction_passes(
    graph: &mut RhiRenderGraph,
    world: &World,
    hiz_params_stream: &StreamedBuffer,
    compact_params_stream: &StreamedBuffer,
    templates_stream: &StreamedBuffer,
    cached_pipeline: &Arc<Mutex<Option<Arc<CachedCompactPipeline>>>>,
) -> bool {
    if graph.sample_count() > 1 || !graph.has_resource("hiz_pyramid") {
        return false;
    }

    let vp_width = graph.viewport_width();
    let vp_height = graph.viewport_height();
    let has_phase2_input = graph.has_resource(OPAQUE_HIZ_PHASE2_INPUT_BUFFER);
    let phase2_sizes = if has_phase2_input {
        world.get_resource::<OpaqueBatches>().and_then(|batches| {
            if batches.is_empty() {
                None
            } else {
                let batch_count = batches.indirect_templates().len() as u32;
                let filtered_bytes = phase2_input_byte_size(batch_count, batches.item_count());
                let (indirect_bytes, compacted_bytes) = compact_buffer_sizes(&batches);
                Some((filtered_bytes, indirect_bytes, compacted_bytes))
            }
        })
    } else {
        None
    };

    let hiz_params_stream = hiz_params_stream.clone();
    let cached_phase2 = Arc::clone(cached_pipeline);

    graph.add_compute_pass("opaque_hiz_phase2", move |b| {
        let hiz_id = b.read_buffer("hiz_pyramid");
        b.set_side_effect();
        let phase2_ids = phase2_sizes.map(|(filtered_bytes, _, _)| {
            let input_id = b.read_buffer(OPAQUE_HIZ_PHASE2_INPUT_BUFFER);
            let filtered_id = b.write_buffer(
                OPAQUE_HIZ_PHASE2_FILTERED_BUFFER,
                BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
                filtered_bytes,
            );
            (input_id, filtered_id)
        });
        b.set_compute_execute_with_world(move |ctx, world, res| {
            record_hiz_history_copy(ctx, world, res, hiz_id, vp_width, vp_height);

            let Some((phase2_in_id, phase2_filtered_id)) = phase2_ids else {
                return;
            };
            let Some(batches) = world.get_resource::<OpaqueBatches>() else {
                return;
            };
            if batches.is_empty() {
                return;
            }
            let Some(hiz_buf) = super::draw::graph_buffer(res, hiz_id) else {
                return;
            };
            let Some(phase2_in_buf) = super::draw::graph_buffer(res, phase2_in_id) else {
                return;
            };
            let Some(phase2_filtered_buf) = super::draw::graph_buffer(res, phase2_filtered_id) else {
                return;
            };
            let Some(table_buf) = world
                .get_resource::<acacia_render3d::InstanceTable>()
                .and_then(|table| table.buffer())
                .and_then(|handle| res.buffers.get(handle).ok())
            else {
                return;
            };
            let Some(cached) = resolve_pipeline(&cached_phase2, world, res.gpu) else {
                return;
            };

            let copy_bytes = phase2_in_buf.size().min(phase2_filtered_buf.size());
            ctx.copy_buffer(phase2_in_buf, 0, phase2_filtered_buf, 0, copy_bytes);

            let layout = HiZPyramidLayout::new(vp_width, vp_height, DEFAULT_HIZ_MAX_MIPS);
            let current_vp = active_view_projection(world);
            let params = hiz_phase2_params(&batches, current_vp, layout);
            let Ok(params_buf) = hiz_params_stream.write(res.gpu, bytemuck::bytes_of(&params), |buf, bytes| {
                ctx.write_buffer(buf, 0, bytes);
            }) else {
                return;
            };
            let Ok(bind_group) = res.gpu.create_bind_group(&BindGroupDescriptor {
                lifetime: acacia_rhi::BindGroupLifetime::Transient,
                label: Some("opaque_hiz_phase2_bg"),
                layout: &cached.hiz_phase2_bgl,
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
                        resource: hiz_buf.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 3,
                        resource: phase2_filtered_buf.as_entire_binding(),
                    },
                ],
            }) else {
                return;
            };
            let workgroups = compact_workgroup_count(batches.item_count());
            let pass = ctx.pass();
            pass.set_pipeline(&cached.hiz_phase2_pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(workgroups, 1, 1);
        });
    });

    let Some((_, indirect_bytes, compacted_bytes)) = phase2_sizes else {
        return false;
    };

    let compact_params_stream = compact_params_stream.clone();
    let templates_stream = templates_stream.clone();
    let cached_compact = Arc::clone(cached_pipeline);

    graph.add_compute_pass("opaque_compact_phase2", move |b| {
        let input_id = b.read_buffer(OPAQUE_HIZ_PHASE2_FILTERED_BUFFER);
        let indirect_id = b.write_buffer(
            OPAQUE_PHASE2_INDIRECT_ARGS_BUFFER,
            BufferUsages::INDIRECT | BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
            indirect_bytes,
        );
        let compacted_id = b.write_buffer(
            OPAQUE_PHASE2_COMPACTED_INSTANCES_BUFFER,
            BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
            compacted_bytes,
        );
        b.set_compute_execute_with_world(move |ctx, world, res| {
            let Some(batches) = world.get_resource::<OpaqueBatches>() else {
                return;
            };
            let params: CompactParamsGpu = compact_params_for_phase2(&batches);
            let Some(input_buf): Option<&Buffer> = super::draw::graph_buffer(res, input_id) else {
                return;
            };
            dispatch_compaction_pass(
                ctx,
                world,
                res,
                &batches,
                &params,
                indirect_id,
                compacted_id,
                &compact_params_stream,
                None,
                Some(input_buf),
                Some(&templates_stream),
                &cached_compact,
            );
        });
    });

    true
}

fn resolve_pipeline(
    cached_pipeline: &Arc<Mutex<Option<Arc<CachedCompactPipeline>>>>,
    world: &World,
    gpu: &acacia_gpu::GpuDevice,
) -> Option<Arc<CachedCompactPipeline>> {
    let mut guard = cached_pipeline.lock().unwrap_or_else(PoisonError::into_inner);
    if guard.as_ref().is_none_or(|c| c.device != gpu.id()) {
        *guard = CachedCompactPipeline::get_or_build(world, gpu).map(Arc::new);
    }
    guard.as_ref().map(Arc::clone)
}
