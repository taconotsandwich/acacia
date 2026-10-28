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

        let packed = crate::subsurface::profile_usage(world).packed;
        let ssr_attempt = acacia_post::SsrTemporalState::producer_attempt(
            world,
            graph,
            acacia_post::ssr_temporal::SsrProducer::GBuffer,
        );
        graph.add_pass("gbuffer", |b| {
            acacia_render3d::depend_on_skinned_deformation(b);
            b.write_color("albedo", acacia_gpu::api::TextureFormat::Rgba16Uint);
            b.write_color("normal", acacia_gpu::api::TextureFormat::Rgba16Uint);
            b.write_color(
                "metallic_roughness",
                acacia_gpu::api::TextureFormat::Rg16Uint,
            );
            b.write_color("emissive", acacia_gpu::api::TextureFormat::Rgba16Float);
            b.write_color("model", acacia_gpu::api::TextureFormat::Rgba8Uint);
            b.write_depth("depth", depth_format);
            b.set_packed_color(
                "normal",
                "depth",
                acacia_render::resource::PackedColorKind::Normal,
            );
            b.set_packed_color(
                "metallic_roughness",
                "depth",
                acacia_render::resource::PackedColorKind::MetallicRoughness,
            );
            b.set_packed_color(
                "albedo",
                "depth",
                acacia_render::resource::PackedColorKind::Albedo,
            );
            if packed {
                b.set_packed_alpha("emissive", "model", "depth");
            }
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
                let Ok(camera_bg) = res.bind_groups.get_group(camera_ub.bind_group) else {
                    tracing::warn!("gbuffer: camera bind group lookup failed");
                    return;
                };

                if draw_lists.gbuffer.is_empty() {
                    if let Some(attempt) = &ssr_attempt {
                        attempt.producer_encoded(acacia_post::ssr_temporal::SsrProducer::GBuffer);
                    }
                    return;
                }

                let pass = ctx.pass();
                pass.set_bind_group(0, camera_bg, &[]);
                pass.set_bind_group(1, &pipeline_res.empty_bg, &[]);

                let draws = draw_lists
                    .gbuffer
                    .iter()
                    .map(|cmd| (cmd, MaterialPassMask::GBUFFER));
                let encoded = draw_pbr(pass, world, res, draws, |cmd| {
                    if cmd.instances.is_some() {
                        pipeline_res
                            .static_pipeline_for(cmd.alpha_mode, false, cmd.double_sided)
                            .expect("opaque static instance draw")
                    } else {
                        pipeline_res.opaque_pipeline(cmd.crossfade, cmd.double_sided)
                    }
                });
                if encoded {
                    if let Some(attempt) = &ssr_attempt {
                        attempt.producer_encoded(acacia_post::ssr_temporal::SsrProducer::GBuffer);
                    }
                }
            });
        });
    }
}
