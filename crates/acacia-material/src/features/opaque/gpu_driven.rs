use acacia_gpu::api::{BindGroup, RenderPass};
use acacia_render::{RenderPassContext, RenderResources};

use super::*;

// GPU-driven instanced draw: when enabled and the GPU culling
// buffers resolve, draw on the GPU-driven path. The compacted
// `visible_instances` list is consumed via a two-binding group-2
// bind group built inline from graph buffers. Two variants:
//   * homogeneous (#4): one shared mesh, ONE draw_indexed_indirect.
//   * multi-batch (#5): K distinct meshes concatenated into one
//     vertex+index buffer, ONE multi_draw_indexed_indirect.
pub(super) fn draw_gpu_driven_unlit(
    ctx: &mut RenderPassContext<'_>,
    world: &World,
    res: &RenderResources<'_>,
    pipeline_res: &UnlitPipelineRes,
    draw_lists: &DrawLists,
    camera_bg: &BindGroup,
) -> Result<bool, acacia_gpu::GpuError> {
    let mut gpu_encoded = false;
    let resolve = |name: &str| {
        res.resource_names
            .get(name)
            .and_then(|&id| res.allocations.buffer_handle(id))
            .and_then(|handle| res.buffers.get(handle).ok())
    };
    let shared = draw_lists.unlit.iter().find(|cmd| {
        cmd.instances.is_none() && !cmd.material_passes.contains(MaterialPassMask::TRANSPARENT)
    });
    // Multi-batch parameters, if the opt-in resource carries them.
    let batches = world
        .get_resource::<GpuDrivenDraw>()
        .and_then(|g| g.batches.clone());
    let representative_mbg =
        shared.and_then(|cmd| cmd.material_bind_group_for(MaterialPassMask::FORWARD));
    let homogeneous_index_count = shared.map(|cmd| cmd.gpu_mesh.index_count);
    let bindless_registry = world.get_resource::<crate::bindless::BindlessTextures>();
    let bindless = world
        .get_resource::<crate::draw::BindlessDraw>()
        .map(|b| b.enabled)
        .unwrap_or(false)
        .then(|| {
            let registry = bindless_registry.as_deref()?;
            let bind_group = registry.bind_group()?;
            let pipeline = pipeline_res.bindless_pipeline().ok()??;
            Some((pipeline, bind_group))
        })
        .flatten();
    if let (Some(instance_data), Some(visible_instances), Some(indirect_buffer)) = (
        resolve("instance_data"),
        resolve("visible_instances"),
        resolve("indirect_args"),
    ) {
        let material_ok = bindless.as_ref().map(|(_, group)| *group).or_else(|| {
            representative_mbg.and_then(|handle| res.bind_groups.get_group(handle).ok())
        });
        let (vb, ib) = match &batches {
            Some(mb) => (
                res.buffers.get(mb.vertex_buffer).ok(),
                res.buffers.get(mb.index_buffer).ok(),
            ),
            None => shared
                .map(|cmd| {
                    (
                        res.buffers.get(cmd.vertex_buffer()).ok(),
                        res.buffers.get(cmd.gpu_mesh.index_buffer).ok(),
                    )
                })
                .unwrap_or((None, None)),
        };
        if let (Some(mat_bg), Some(vb), Some(ib)) = (material_ok, vb, ib) {
            // Only homogeneous culling needs its index count patched.
            if let (None, Some(index_count)) = (&batches, homogeneous_index_count) {
                ctx.write_buffer(indirect_buffer, 0, &index_count.to_le_bytes());
            }
            let draw_group = res
                .gpu
                .create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                    label: Some("unlit_gpu_driven_instances"),
                    layout: &pipeline_res.gpu_driven_instance_bgl,
                    entries: &[
                        acacia_gpu::api::BindGroupEntry {
                            binding: 1,
                            resource: instance_data.as_entire_binding(),
                        },
                        acacia_gpu::api::BindGroupEntry {
                            binding: 2,
                            resource: visible_instances.as_entire_binding(),
                        },
                    ],
                })
                .inspect_err(|_| {
                    tracing::warn!("unlit_forward: GPU-driven bind group failed");
                })?;
            let supports_multi_draw = res.gpu.supports_multi_draw_indirect();
            let pass = ctx.pass();
            match bindless {
                Some((bindless_pipeline, _)) => pass.set_pipeline(&bindless_pipeline),
                None => {
                    let pipeline = pipeline_res.gpu_driven_pipeline()?;
                    pass.set_pipeline(&pipeline);
                }
            }
            pass.set_bind_group(0, camera_bg, &[]);
            // Unlit shaders reserve the empty scene group.
            pass.set_bind_group(1, &pipeline_res.empty_bg, &[]);
            pass.set_bind_group(3, mat_bg, &[]);
            pass.set_bind_group(2, &draw_group, &[]);
            pass.set_vertex_buffer(0, vb.slice(..));
            pass.set_index_buffer(ib.slice(..), acacia_gpu::api::IndexFormat::Uint32);
            match &batches {
                Some(mb) => {
                    // ONE multi_draw_indexed_indirect over the K
                    // per-batch args. `dispatch_indirect_draws`
                    // collapses to a single GPU call when
                    // MULTI_DRAW_INDIRECT is present and falls back
                    // to K draw_indexed_indirect calls otherwise --
                    // both reference the same per-batch args range.
                    let mut dispatcher = RenderPassDispatcher::new(pass, indirect_buffer);
                    dispatch_indirect_draws(
                        &mut dispatcher,
                        supports_multi_draw,
                        0,
                        mb.batch_count,
                    );
                }
                None => {
                    pass.draw_indexed_indirect(indirect_buffer, 0);
                }
            }
            gpu_encoded = true;
        }
    }
    Ok(gpu_encoded)
}

pub(super) fn draw_gpu_driven_lit(
    pass: &mut RenderPass<'_>,
    world: &World,
    res: &RenderResources<'_>,
    lit_pipeline: &LitPipelineRes,
    camera_bg: &BindGroup,
    light_bg: &BindGroup,
) -> Result<bool, acacia_gpu::GpuError> {
    let mut lit_gpu_encoded = false;
    let resolve = |name: &str| {
        res.resource_names
            .get(name)
            .and_then(|&id| res.allocations.buffer_handle(id))
            .and_then(|handle| res.buffers.get(handle).ok())
    };
    let lit_batches = world
        .get_resource::<crate::gpu_driven_lit::LitGpuDrivenDraw>()
        .filter(|g| g.enabled)
        .and_then(|g| g.batches.clone());
    let bindless_registry = world.get_resource::<crate::bindless::BindlessTextures>();
    let bindless = bindless_registry
        .as_deref()
        .and_then(|registry| registry.bind_group());
    if let (
        Some(bindless_pipeline),
        Some(bindless_bg),
        Some(mb),
        Some(instance_data),
        Some(visible_instances),
        Some(indirect_buffer),
    ) = (
        lit_pipeline.bindless_pipeline().ok().flatten(),
        bindless,
        lit_batches,
        resolve("instance_data"),
        resolve("visible_instances"),
        resolve("indirect_args"),
    ) && let (Some(vb), Some(ib)) = (
        res.buffers.get(mb.vertex_buffer).ok(),
        res.buffers.get(mb.index_buffer).ok(),
    ) {
        let draw_group = res
            .gpu
            .create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                label: Some("lit_gpu_driven_instances"),
                layout: &lit_pipeline.gpu_driven_instance_bgl,
                entries: &[
                    acacia_gpu::api::BindGroupEntry {
                        binding: 1,
                        resource: instance_data.as_entire_binding(),
                    },
                    acacia_gpu::api::BindGroupEntry {
                        binding: 2,
                        resource: visible_instances.as_entire_binding(),
                    },
                ],
            })
            .inspect_err(|_| {
                tracing::warn!("unlit_forward: lit GPU-driven bind group failed");
            })?;
        let supports_multi_draw = res.gpu.supports_multi_draw_indirect();
        pass.set_pipeline(&bindless_pipeline);
        pass.set_bind_group(0, camera_bg, &[]);
        pass.set_bind_group(1, light_bg, &[]);
        pass.set_bind_group(2, &draw_group, &[]);
        pass.set_bind_group(3, bindless_bg, &[]);
        pass.set_vertex_buffer(0, vb.slice(..));
        pass.set_index_buffer(ib.slice(..), acacia_gpu::api::IndexFormat::Uint32);
        let mut dispatcher = RenderPassDispatcher::new(pass, indirect_buffer);
        dispatch_indirect_draws(&mut dispatcher, supports_multi_draw, 0, mb.batch_count);
        lit_gpu_encoded = true;
    }
    Ok(lit_gpu_encoded)
}
