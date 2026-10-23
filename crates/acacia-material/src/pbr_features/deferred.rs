use super::*;

/// Fullscreen deferred lighting pass with Cook-Torrance BRDF. Reads the
/// gbuffer textures and produces an HDR color output.
pub struct DeferredLightingFeature;

impl RenderFeature for DeferredLightingFeature {
    fn id(&self) -> &'static str {
        "acacia::deferred_lighting"
    }

    // The deferred path shades its opaque geometry here, and needs it.
    fn rendering_paths(&self) -> RenderingPaths {
        RenderingPaths::only(RenderingPath::Deferred)
    }

    fn required_by(&self) -> RenderingPaths {
        RenderingPaths::only(RenderingPath::Deferred)
    }

    fn name(&self) -> &str {
        "Deferred Lighting"
    }

    fn description(&self) -> &str {
        "Fullscreen deferred lighting pass with Cook-Torrance BRDF"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("albedo".into()),
            PipelineSlot::Color("normal".into()),
            PipelineSlot::Color("metallic_roughness".into()),
            PipelineSlot::Color("emissive".into()),
            PipelineSlot::Color("model".into()),
            PipelineSlot::Depth("depth".into()),
            PipelineSlot::Buffer("light_buffer".into()),
            // Optional: PipelineSlot::Color("ao_blurred") -- from SSAO, read
            // through the lighting group
            // Optional: PipelineSlot::Color("volumetric_result") -- from Volumetrics
        ]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        if !graph.has_resource("depth_linear") {
            acacia_post::DepthCopyFeature.build(graph, world);
        }
        let hdr_format = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default()
            .hdr_format;

        let multisampled = graph.sample_count() > 1;
        graph.add_pass("deferred_lighting", |b| {
            b.read("albedo");
            b.read("normal");
            b.read("metallic_roughness");
            b.read("emissive");
            b.read("model");
            // Positions come from the depth (its resolve when multisampled).
            // Only the pixels the gbuffer pass drew are shaded; the rest keep
            // the camera's clear. Single-sampled the shader discards the far
            // plane; multisampled the pass depth tests each sample as well.
            b.read("depth");
            if multisampled {
                b.read_depth("depth");
            }

            // Optional: Volumetric lighting
            let has_volumetrics = b.has_resource("volumetric_result");
            if has_volumetrics {
                b.read("volumetric_result");
            }

            // The SSAO, when on, darkens the ambient light.
            let lighting = LightingInputs::read_occluded(b);

            b.write_color("hdr", hdr_format);
            b.set_execute_with_world(move |ctx, world, res| {
                let Some(pipeline_res) = world.get_resource::<DeferredLightingPipelineRes>() else {
                    tracing::warn!("deferred_lighting: DeferredLightingPipelineRes missing");
                    return;
                };
                let Some(camera_ub) = world.get_resource::<CameraUniformBuffer>() else {
                    tracing::warn!("deferred_lighting: CameraUniformBuffer missing");
                    return;
                };
                let Ok(camera_bg) = res.bind_groups.get_group(camera_ub.bind_group) else {
                    tracing::warn!("deferred_lighting: camera bind group lookup failed");
                    return;
                };
                let Some(lighting_bg) = lighting.bind(world, res, pipeline_res.variant) else {
                    return;
                };

                let Some(&albedo_id) = res.resource_names.get("albedo") else {
                    return;
                };
                let Some(&normal_id) = res.resource_names.get("normal") else {
                    return;
                };
                let Some(&mr_id) = res.resource_names.get("metallic_roughness") else {
                    return;
                };
                let Some(&emissive_id) = res.resource_names.get("emissive") else {
                    return;
                };
                let Some(&depth_id) = res.resource_names.get("depth") else {
                    return;
                };
                let Some(&model_id) = res.resource_names.get("model") else {
                    return;
                };

                let Some(albedo_handle) = res.allocations.texture_handle(albedo_id) else {
                    return;
                };
                let Some(normal_handle) = res.allocations.texture_handle(normal_id) else {
                    return;
                };
                let Some(mr_handle) = res.allocations.texture_handle(mr_id) else {
                    return;
                };
                let Some(emissive_handle) = res.allocations.texture_handle(emissive_id) else {
                    return;
                };
                let Some(depth_handle) = res.allocations.texture_handle(depth_id) else {
                    return;
                };
                let Some(model_handle) = res.allocations.texture_handle(model_id) else {
                    return;
                };

                let Ok(albedo_view) = res.textures.view(albedo_handle) else {
                    return;
                };
                let Ok(normal_view) = res.textures.view(normal_handle) else {
                    return;
                };
                let Ok(mr_view) = res.textures.view(mr_handle) else {
                    return;
                };
                let Ok(emissive_view) = res.textures.view(emissive_handle) else {
                    return;
                };
                let Ok(model_view) = res.textures.view(model_handle) else {
                    return;
                };
                let Ok(depth_texture) = res.textures.texture(depth_handle) else {
                    return;
                };
                let depth_view =
                    depth_texture.create_view(&acacia_gpu::api::TextureViewDescriptor {
                        label: Some("gbuffer_depth_view"),
                        aspect: acacia_gpu::api::TextureAspect::DepthOnly,
                        ..Default::default()
                    });

                let Ok(sampler) = res.gpu.create_sampler(&acacia_gpu::api::SamplerDescriptor {
                    label: Some("gbuffer_sampler"),
                    mag_filter: acacia_gpu::api::FilterMode::Nearest,
                    min_filter: acacia_gpu::api::FilterMode::Nearest,
                    ..Default::default()
                }) else {
                    tracing::warn!("deferred_lighting: gbuffer sampler creation failed");
                    return;
                };

                let Ok(gbuffer_bg) =
                    res.gpu
                        .create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                            label: Some("gbuffer_textures"),
                            layout: &pipeline_res.gbuffer_bg_layout,
                            entries: &[
                                acacia_gpu::api::BindGroupEntry {
                                    binding: 0,
                                    resource: acacia_gpu::api::BindingResource::TextureView(
                                        albedo_view,
                                    ),
                                },
                                acacia_gpu::api::BindGroupEntry {
                                    binding: 1,
                                    resource: acacia_gpu::api::BindingResource::TextureView(
                                        normal_view,
                                    ),
                                },
                                acacia_gpu::api::BindGroupEntry {
                                    binding: 2,
                                    resource: acacia_gpu::api::BindingResource::TextureView(
                                        mr_view,
                                    ),
                                },
                                acacia_gpu::api::BindGroupEntry {
                                    binding: 3,
                                    resource: acacia_gpu::api::BindingResource::TextureView(
                                        emissive_view,
                                    ),
                                },
                                acacia_gpu::api::BindGroupEntry {
                                    binding: 4,
                                    resource: acacia_gpu::api::BindingResource::Sampler(&sampler),
                                },
                                acacia_gpu::api::BindGroupEntry {
                                    binding: 5,
                                    resource: acacia_gpu::api::BindingResource::TextureView(
                                        &depth_view,
                                    ),
                                },
                                acacia_gpu::api::BindGroupEntry {
                                    binding: 6,
                                    resource: acacia_gpu::api::BindingResource::TextureView(
                                        model_view,
                                    ),
                                },
                            ],
                        })
                else {
                    tracing::warn!("deferred_lighting: gbuffer bind group creation failed");
                    return;
                };

                let pass = ctx.pass();
                pass.set_pipeline(&pipeline_res.pipeline);
                pass.set_bind_group(0, camera_bg, &[]);
                pass.set_bind_group(1, &lighting_bg, &[]);
                pass.set_bind_group(2, &gbuffer_bg, &[]);
                pass.draw(0..3, 0..1);
            });
        });
    }
}
