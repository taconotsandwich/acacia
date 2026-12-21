use std::sync::Arc;

use acacia_gpu::GpuDevice;
use acacia_render::RenderPassEvent;
use acacia_render3d::{INDIRECT_ARGS_STRIDE, InstanceTable};
use acacia_rhi::BufferUsages;
use acacia_shader::ShaderVariantCache;

use super::*;
use crate::opaque_batches::OpaqueBatches;
use crate::opaque_batches::transparent::{
    INSTANCE_DATA_BYTES, SORT_META_BYTES, TransparentPlan, build_transparent_plan_unpooled,
};

mod draw;
mod gpu;

use draw::draw_transparent_plan;
pub(crate) use gpu::TransparentSortState;
use gpu::{PassFrameBuffers, record_compact_pass, record_cull_sort_pass};

pub(crate) const TRANSPARENT_SORT_ENTRIES_BUFFER: &str = "transparent_sort_entries";
pub(crate) const TRANSPARENT_SORT_META_BUFFER: &str = "transparent_sort_meta";
pub(crate) const TRANSPARENT_INDIRECT_ARGS_BUFFER: &str = "transparent_indirect_args";
pub(crate) const TRANSPARENT_COMPACTED_INSTANCES_BUFFER: &str = "transparent_compacted_instances";

/// Forward transparent pass for blend materials, culled per view and sorted
/// back to front on the GPU via `KeyedSort`.
pub struct AcaciaTransparentFeature;

impl AcaciaRenderFeature for AcaciaTransparentFeature {
    fn id(&self) -> &'static str {
        "acacia::transparent"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::Transparents)
    }

    fn order(&self) -> i32 {
        300
    }

    fn name(&self) -> &str {
        "Transparent"
    }

    fn description(&self) -> &str {
        "Forward transparent pass for blend materials"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let target_settings = world
                .get_resource::<RenderTargetSettings>()
                .map(|settings| *settings)
                .unwrap_or_default();
            let hdr_format = target_settings.hdr_format;
            let scene = graph.scene_color().to_owned();

            let Some(plan) = resolve_active_transparent_plan(world) else {
                graph.add_pass("transparent", |b| {
                    acacia_render3d::depend_on_skinned_deformation(b);
                    b.write_color(&scene, hdr_format);
                    b.read_depth("depth");
                    let _lighting = LightingInputs::read(b);
                    let _media_inputs = crate::vertex_media::VertexMedia::read(b);
                    b.set_execute_with_world(|_ctx, _world, _res| {});
                });
                return;
            };

            let shared = PassFrameBuffers::default();
            let sort_state = TransparentSortState::obtain(world);

            let sort_bytes = plan.sort_entries_bytes();
            let plan_pass1 = Arc::clone(&plan);
            let shared_pass1 = shared.clone();
            graph.add_compute_pass("transparent_cull_sort", move |b| {
                let sort_buffers = gpu::CullSortBuffers {
                    sort_entries: b.write_buffer(
                        TRANSPARENT_SORT_ENTRIES_BUFFER,
                        BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
                        sort_bytes,
                    ),
                    sort_meta: b.write_buffer(
                        TRANSPARENT_SORT_META_BUFFER,
                        BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
                        SORT_META_BYTES,
                    ),
                };
                b.set_compute_execute_with_world(move |ctx, world, res| {
                    record_cull_sort_pass(ctx, world, res, &sort_state, &plan_pass1, &shared_pass1, sort_buffers);
                });
            });

            let indirect_bytes = plan.indirect_args_bytes().max(INDIRECT_ARGS_STRIDE);
            let compacted_bytes = plan.compacted_instances_bytes().max(INSTANCE_DATA_BYTES as u64);
            let plan_pass2 = Arc::clone(&plan);
            let shared_pass2 = shared.clone();
            graph.add_compute_pass("transparent_compact", move |b| {
                let compact_buffers = gpu::CompactBuffers {
                    sort_entries: b.read_buffer(TRANSPARENT_SORT_ENTRIES_BUFFER),
                    sort_meta: b.read_buffer(TRANSPARENT_SORT_META_BUFFER),
                    indirect_args: b.write_buffer(
                        TRANSPARENT_INDIRECT_ARGS_BUFFER,
                        BufferUsages::INDIRECT
                            | BufferUsages::STORAGE
                            | BufferUsages::COPY_SRC
                            | BufferUsages::COPY_DST,
                        indirect_bytes,
                    ),
                    compacted_instances: b.write_buffer(
                        TRANSPARENT_COMPACTED_INSTANCES_BUFFER,
                        BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
                        compacted_bytes,
                    ),
                };
                b.set_compute_execute_with_world(move |ctx, world, res| {
                    record_compact_pass(ctx, world, res, &plan_pass2, &shared_pass2, compact_buffers);
                });
            });

            let plan_draw = Arc::clone(&plan);
            graph.add_pass("transparent", |b| {
                acacia_render3d::depend_on_skinned_deformation(b);
                b.write_color(&scene, hdr_format);
                b.read_depth("depth");
                let lighting = LightingInputs::read(b);
                let media_inputs = crate::vertex_media::VertexMedia::read(b);
                let draw_buffers = crate::opaque_batches::draw::CompactBufferIds {
                    indirect: b.read_buffer(TRANSPARENT_INDIRECT_ARGS_BUFFER),
                    compacted: b.read_buffer(TRANSPARENT_COMPACTED_INSTANCES_BUFFER),
                };
                b.set_execute_with_world(move |ctx, world, res| {
                    draw_transparent_plan(ctx, world, res, &lighting, &media_inputs, draw_buffers, &plan_draw);
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaTransparentFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into()), PipelineSlot::Depth("depth".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }

    fn warm(
        &self,
        world: &World,
        path: acacia_render::feature::RenderingPath,
    ) -> Result<(), acacia_render::PipelineWarmupError> {
        use crate::warmup::WarmPass;
        TransparentSortState::obtain(world).warm(world)?;
        crate::warmup::warm_pass(world, WarmPass::Builtin { transparent: true }, path)
    }
}

fn resolve_active_transparent_plan(world: &World) -> Option<Arc<TransparentPlan>> {
    let gpu = world.get_resource::<GpuDevice>()?;
    world
        .get_resource::<InstanceTable>()
        .as_deref()
        .and_then(InstanceTable::buffer)?;
    let _ = world.get_resource::<ShaderVariantCache>()?;
    if let Some(batches) = world.get_resource::<OpaqueBatches>()
        && batches.is_planned()
    {
        return batches.transparent_plan().cloned();
    }
    let draw_lists = world.get_resource::<DrawLists>()?;
    let gi_indices = crate::baked_indirect::gi_indices(world);
    build_transparent_plan_unpooled(
        &draw_lists,
        Some(&gi_indices),
        acacia_render3d::supports_indirect_first_instance(&gpu),
        gpu.limits().min_storage_buffer_offset_alignment,
    )
    .map(Arc::new)
}
