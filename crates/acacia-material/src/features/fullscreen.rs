use super::*;

/// Settings for fullscreen tone mapping.
#[derive(Debug, Clone)]
pub struct TonemapConfig {
    pub exposure: f32,
    pub contrast: f32,
}

impl Default for TonemapConfig {
    fn default() -> Self {
        Self {
            exposure: 1.0,
            contrast: 1.0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct TonemapParamsGpu {
    exposure: f32,
    contrast: f32,
    _padding: [f32; 2],
}

/// Fullscreen ACES filmic tone mapping with linear-to-sRGB conversion.
pub struct TonemapFeature {
    config: TonemapConfig,
}

impl TonemapFeature {
    pub fn new() -> Self {
        Self {
            config: TonemapConfig::default(),
        }
    }

    pub fn with_config(config: TonemapConfig) -> Self {
        Self { config }
    }
}

impl Default for TonemapFeature {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderFeature for TonemapFeature {
    fn id(&self) -> &'static str {
        "acacia::tonemap"
    }

    fn name(&self) -> &str {
        "Tonemap"
    }

    fn description(&self) -> &str {
        "Fullscreen ACES filmic tone mapping with linear-to-sRGB conversion"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("ldr".into())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let exposure = self.config.exposure;
        let contrast = self.config.contrast;
        let ldr_format = world
            .get_resource::<RenderTargetSettings>()
            .copied()
            .unwrap_or_default()
            .ldr_format;

        graph.add_pass("tonemap", |b| {
            let input = if b.has_resource("color_graded_hdr") {
                "color_graded_hdr"
            } else if b.has_resource("bloomed_hdr") {
                "bloomed_hdr"
            } else {
                "hdr"
            };
            b.read(input);
            b.write_color("ldr", ldr_format);
            b.set_execute_with_world(move |ctx, world, res| {
                let Some(fs_res) = world.get_resource::<FullscreenPipelineRes>() else {
                    tracing::warn!("tonemap: FullscreenPipelineRes missing");
                    return;
                };

                let Some(&hdr_id) = res.resource_names.get(input) else {
                    tracing::warn!("tonemap: {input} resource not found");
                    return;
                };
                let Some(hdr_handle) = res.allocations.texture_handle(hdr_id) else {
                    tracing::warn!("tonemap: {input} texture handle missing");
                    return;
                };
                let Ok(hdr_view) = res.textures.view(hdr_handle) else {
                    tracing::warn!("tonemap: {input} texture view failed");
                    return;
                };

                let params = TonemapParamsGpu {
                    exposure,
                    contrast,
                    _padding: [0.0; 2],
                };
                let Ok(params_buffer) =
                    res.gpu
                        .create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
                            label: Some("tonemap_params"),
                            contents: bytemuck::bytes_of(&params),
                            usage: acacia_gpu::api::BufferUsages::UNIFORM,
                        })
                else {
                    tracing::warn!("tonemap: parameter buffer creation failed");
                    return;
                };

                let Ok(bind_group) =
                    res.gpu
                        .create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                            label: Some("tonemap_bg"),
                            layout: &fs_res.tonemap_bg_layout,
                            entries: &[
                                acacia_gpu::api::BindGroupEntry {
                                    binding: 0,
                                    resource: acacia_gpu::api::BindingResource::TextureView(
                                        hdr_view,
                                    ),
                                },
                                acacia_gpu::api::BindGroupEntry {
                                    binding: 1,
                                    resource: acacia_gpu::api::BindingResource::Sampler(
                                        &fs_res.sampler,
                                    ),
                                },
                                acacia_gpu::api::BindGroupEntry {
                                    binding: 2,
                                    resource: params_buffer.as_entire_binding(),
                                },
                            ],
                        })
                else {
                    tracing::warn!("tonemap: bind group creation failed");
                    return;
                };

                let Some(pipeline) = fs_res.tonemap_pipeline_for(ldr_format) else {
                    tracing::warn!("tonemap: unsupported LDR format {ldr_format:?}");
                    return;
                };

                let pass = ctx.pass();
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.draw(0..3, 0..1);
            });
        });
    }
}

/// Blit LDR result to the swapchain surface.
pub struct CompositeFeature;

impl RenderFeature for CompositeFeature {
    fn id(&self) -> &'static str {
        "acacia::composite"
    }

    fn name(&self) -> &str {
        "Composite"
    }

    fn description(&self) -> &str {
        "Blit LDR result to the swapchain surface"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("ldr".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(
            acacia_render::FRAME_TARGET_GRAPH_OUTPUT.into(),
        )]
    }

    fn build(&self, graph: &mut RenderGraph, _world: &World) {
        let (viewport_x, viewport_y, viewport_width, viewport_height) = graph.viewport_rect();

        graph.add_pass("composite", |b| {
            let input = if b.has_resource("anti_aliased_ldr") {
                "anti_aliased_ldr"
            } else {
                "ldr"
            };
            b.read(input);
            b.write_to("swapchain");
            b.set_execute_with_world(move |ctx, world, res| {
                let Some(fs_res) = world.get_resource::<FullscreenPipelineRes>() else {
                    tracing::warn!("composite: FullscreenPipelineRes missing");
                    return;
                };

                let Some(&ldr_id) = res.resource_names.get(input) else {
                    tracing::warn!("composite: {input} resource not found");
                    return;
                };
                let Some(ldr_handle) = res.allocations.texture_handle(ldr_id) else {
                    tracing::warn!("composite: {input} texture handle missing");
                    return;
                };
                let Ok(ldr_view) = res.textures.view(ldr_handle) else {
                    tracing::warn!("composite: {input} texture view failed");
                    return;
                };
                let target_format = res
                    .resource_names
                    .get("swapchain")
                    .and_then(|id| res.allocations.texture_handle(*id))
                    .and_then(|handle| res.textures.format(handle).ok())
                    .unwrap_or(acacia_gpu::api::TextureFormat::Rgba8UnormSrgb);

                let Ok(bind_group) =
                    res.gpu
                        .create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                            label: Some("composite_bg"),
                            layout: &fs_res.composite_bg_layout,
                            entries: &[
                                acacia_gpu::api::BindGroupEntry {
                                    binding: 0,
                                    resource: acacia_gpu::api::BindingResource::TextureView(
                                        ldr_view,
                                    ),
                                },
                                acacia_gpu::api::BindGroupEntry {
                                    binding: 1,
                                    resource: acacia_gpu::api::BindingResource::Sampler(
                                        &fs_res.sampler,
                                    ),
                                },
                            ],
                        })
                else {
                    tracing::warn!("composite: bind group creation failed");
                    return;
                };

                let Some(pipeline) = fs_res.composite_pipeline_for(target_format) else {
                    tracing::warn!("composite: unsupported target format {target_format:?}");
                    return;
                };

                let pass = ctx.pass();
                pass.set_viewport(
                    viewport_x as f32,
                    viewport_y as f32,
                    viewport_width as f32,
                    viewport_height as f32,
                    0.0,
                    1.0,
                );
                pass.set_scissor_rect(viewport_x, viewport_y, viewport_width, viewport_height);
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.draw(0..3, 0..1);
            });
        });
    }
}
