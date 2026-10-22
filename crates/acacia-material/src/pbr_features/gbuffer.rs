use super::*;

/// Deferred geometry pass writing albedo, normals, and metallic/roughness to
/// the gbuffer for later lighting.
pub struct GBufferFeature;

impl RenderFeature for GBufferFeature {
    fn id(&self) -> &'static str {
        "acacia::gbuffer"
    }

    // The deferred path shades what this pass writes, and needs it.
    fn rendering_paths(&self) -> RenderingPaths {
        RenderingPaths::only(RenderingPath::Deferred)
    }

    fn required_by(&self) -> RenderingPaths {
        RenderingPaths::only(RenderingPath::Deferred)
    }

    fn name(&self) -> &str {
        "GBuffer"
    }

    fn description(&self) -> &str {
        "Deferred geometry pass writing albedo, normals, and metallic/roughness"
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("albedo".into()),
            PipelineSlot::Color("normal".into()),
            PipelineSlot::Color("metallic_roughness".into()),
            PipelineSlot::Color("emissive".into()),
            PipelineSlot::Color("model".into()),
            PipelineSlot::Depth("depth".into()),
        ]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let depth_format = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default()
            .depth_format;

        graph.add_pass("gbuffer", |b| {
            acacia_render3d::depend_on_skinned_deformation(b);
            b.write_color("albedo", acacia_gpu::api::TextureFormat::Rgba8Unorm);
            b.write_color("normal", acacia_gpu::api::TextureFormat::Rgba16Float);
            b.write_color(
                "metallic_roughness",
                acacia_gpu::api::TextureFormat::Rg8Unorm,
            );
            b.write_color("emissive", acacia_gpu::api::TextureFormat::Rgba16Float);
            b.write_color("model", acacia_gpu::api::TextureFormat::Rgba8Uint);
            b.write_depth("depth", depth_format);
            b.set_execute_with_world(move |ctx, world, res| {
                let Some(pipeline_res) = world.get_resource::<PbrPipelineRes>() else {
                    tracing::warn!("gbuffer: PbrPipelineRes missing");
                    return;
                };
                let Some(camera_ub) = world.get_resource::<CameraUniformBuffer>() else {
                    tracing::warn!("gbuffer: CameraUniformBuffer missing");
                    return;
                };
                let Some(draw_lists) = world.get_resource::<DrawLists>() else {
                    tracing::warn!("gbuffer: DrawLists missing");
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
                    tracing::warn!("gbuffer: camera bind group lookup failed");
                    return;
                };

                if draw_lists.gbuffer.is_empty() {
                    return;
                }

                let pass = ctx.pass();
                pass.set_bind_group(0, camera_bg, &[]);
                pass.set_bind_group(1, &pipeline_res.empty_bg, &[]);

                // Track the active pipeline so we only rebind on a crossfade
                // boundary. When `crossfade_count == 0` (the common case) only
                // the base pipeline is ever bound.
                let mut current_pipeline: Option<*const acacia_gpu::api::RenderPipeline> = None;
                for cmd in &draw_lists.gbuffer {
                    if !cmd.material_passes.contains(MaterialPassMask::GBUFFER) {
                        continue;
                    }

                    let target_pipeline = if cmd.instances.is_some() {
                        let Some(pipeline) = pipeline_res.static_pipeline_for(
                            cmd.alpha_mode,
                            false,
                            cmd.double_sided,
                        ) else {
                            continue;
                        };
                        pipeline
                    } else {
                        pipeline_res.opaque_pipeline(cmd.crossfade, cmd.double_sided)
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

                    let Some(material_bind_group) =
                        cmd.material_bind_group_for(MaterialPassMask::GBUFFER)
                    else {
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
