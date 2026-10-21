use super::*;

/// Forward-extended opaque PBR pass. Draws opaque metallic-roughness materials
/// that declare one or more shading-extension lobes (clearcoat, sheen,
/// transmission, specular, anisotropy). Registered after `DeferredLightingFeature`
/// so its output composites over the deferred lighting result in `hdr`; it reads
/// the G-buffer `depth` (loaded, then stored) so its depth-tested, depth-writing
/// draws interleave correctly with the deferred geometry and the later skybox /
/// transparent passes.
///
/// Plain metallic-roughness PBR reaches this pass only on a rendering path
/// without the G-buffer, where it draws `DrawLists::gbuffer` too. Otherwise
/// only materials whose pass mask carries `FORWARD_PBR` are collected into
/// `DrawLists::forward_pbr` for it. Because those lists are separate from
/// `unlit`/`lit`, these draws are also excluded from the GPU-driven bindless
/// batches by construction.
pub struct ForwardOpaquePbrFeature;

impl RenderFeature for ForwardOpaquePbrFeature {
    fn id(&self) -> &'static str {
        "acacia::forward_opaque_pbr"
    }

    fn name(&self) -> &str {
        "Forward Opaque PBR"
    }

    fn description(&self) -> &str {
        "Forward-extended opaque pass for PBR materials with shading lobes"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("hdr".into()),
            PipelineSlot::Depth("depth".into()),
        ]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let target_settings = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default();
        let hdr_format = target_settings.hdr_format;

        graph.add_pass("forward_opaque_pbr", |b| {
            acacia_render3d::depend_on_skinned_deformation(b);
            // Without the G-buffer, nothing else draws the plain PBR it holds.
            let draws_gbuffer_list = !b.has_resource("albedo");
            b.write_color("hdr", hdr_format);
            // Read (not write) depth: the G-buffer already produced it and
            // `DeferredLightingFeature` still has a read edge on it, so becoming
            // a second graph-level writer would form a 1->2->1 cycle. A read
            // edge still yields a writable depth attachment (LoadOp::Load +
            // StoreOp::Store), so the forward-opaque pipeline's depth_write draws
            // depth-test against the deferred geometry and record their own depth.
            b.read_depth("depth");
            b.set_execute_with_world(move |ctx, world, res| {
                let Some(pipeline_res) = world.get_resource::<PbrPipelineRes>() else {
                    tracing::warn!("forward_opaque_pbr: PbrPipelineRes missing");
                    return;
                };
                let Some(camera_ub) = world.get_resource::<CameraUniformBuffer>() else {
                    tracing::warn!("forward_opaque_pbr: CameraUniformBuffer missing");
                    return;
                };
                let Some(draw_lists) = world.get_resource::<DrawLists>() else {
                    tracing::warn!("forward_opaque_pbr: DrawLists missing");
                    return;
                };
                let gbuffer_list: &[_] = if draws_gbuffer_list {
                    &draw_lists.gbuffer
                } else {
                    &[]
                };
                if draw_lists.forward_pbr.is_empty() && gbuffer_list.is_empty() {
                    return;
                }
                let Some(light_buffer) = world.get_resource::<LightBuffer3D>() else {
                    tracing::warn!("forward_opaque_pbr: LightBuffer3D missing");
                    return;
                };
                let indirect_args = if res.gpu.supports_multi_draw_indirect() {
                    world
                        .get_resource::<IndirectDrawBuffer>()
                        .and_then(|indirect| indirect.gpu_buffer())
                        .and_then(|handle| res.buffers.get(handle).ok())
                } else {
                    None
                };

                let Ok(camera_bg) = res.bind_groups.get_group(camera_ub.bind_group) else {
                    tracing::warn!("forward_opaque_pbr: camera bind group lookup failed");
                    return;
                };
                let Ok(light_bg) = res.bind_groups.get_group(light_buffer.bind_group) else {
                    tracing::warn!("forward_opaque_pbr: light bind group lookup failed");
                    return;
                };

                let pass = ctx.pass();
                // Forward (lit) layout: camera at 0, lights at 1, instances at 4
                // are constant across the whole list; model (2) and material (3)
                // vary per draw.
                pass.set_bind_group(0, camera_bg, &[]);
                pass.set_bind_group(1, light_bg, &[]);

                // Opaque draws render front-to-back order-independently, so no
                // reversal (unlike the transparent pass). Rebind the pipeline
                // only across a crossfade / cull-mode boundary.
                let mut current_pipeline: Option<*const acacia_gpu::api::RenderPipeline> = None;
                let draws = draw_lists
                    .forward_pbr
                    .iter()
                    .map(|cmd| (cmd, MaterialPassMask::FORWARD_PBR))
                    .chain(
                        gbuffer_list
                            .iter()
                            .map(|cmd| (cmd, MaterialPassMask::GBUFFER)),
                    );
                for (cmd, pass_mask) in draws {
                    if !cmd.material_passes.contains(pass_mask) {
                        continue;
                    }

                    let target_pipeline = if cmd.instances.is_some() {
                        let Some(pipeline) = pipeline_res.static_pipeline_for(
                            cmd.alpha_mode,
                            true,
                            cmd.double_sided,
                        ) else {
                            continue;
                        };
                        pipeline
                    } else {
                        pipeline_res.forward_opaque_pipeline(cmd.crossfade, cmd.double_sided)
                    };
                    let target_ptr = target_pipeline as *const acacia_gpu::api::RenderPipeline;
                    if current_pipeline != Some(target_ptr) {
                        pass.set_pipeline(target_pipeline);
                        current_pipeline = Some(target_ptr);
                    }

                    let Ok(model_bg) = res.bind_groups.get_group(cmd.model_bind_group) else {
                        continue;
                    };
                    pass.set_bind_group(2, model_bg, &[]);

                    let Some(material_bind_group) = cmd.material_bind_group_for(pass_mask) else {
                        continue;
                    };
                    let Ok(mat_bg) = res.bind_groups.get_group(material_bind_group) else {
                        continue;
                    };
                    pass.set_bind_group(3, mat_bg, &[]);

                    let vertex_buffer = cmd.vertex_buffer();
                    let Ok(vb) = res.buffers.get(vertex_buffer) else {
                        continue;
                    };
                    pass.set_vertex_buffer(0, vb.slice(..));

                    let Ok(ib) = res.buffers.get(cmd.gpu_mesh.index_buffer) else {
                        continue;
                    };
                    pass.set_index_buffer(ib.slice(..), acacia_gpu::api::IndexFormat::Uint32);

                    if let (Some(indirect_buffer), Some(offset)) =
                        (indirect_args, cmd.indirect_args_offset)
                    {
                        let mut dispatcher = RenderPassDispatcher::new(pass, indirect_buffer);
                        dispatch_indirect_draws(
                            &mut dispatcher,
                            res.gpu.supports_multi_draw_indirect(),
                            offset,
                            1,
                        );
                    } else {
                        pass.draw_indexed(0..cmd.gpu_mesh.index_count, 0, cmd.instance_range());
                    }
                }
            });
        });
    }
}
