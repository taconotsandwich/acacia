use super::*;
use acacia_render::RenderPassEvent;

mod gbuffer;

/// Fullscreen deferred lighting pass with Cook-Torrance BRDF. Reads the
/// gbuffer textures and produces an HDR color output.
pub struct AcaciaDeferredLightingFeature;

impl AcaciaRenderFeature for AcaciaDeferredLightingFeature {
    fn id(&self) -> &'static str {
        "acacia::deferred_lighting"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::DeferredLights)
    }

    fn order(&self) -> i32 {
        0
    }

    // The deferred path shades its opaque geometry here, and needs it.
    fn rendering_paths(&self) -> RenderingPaths {
        RenderingPaths::only(RenderingPath::Deferred)
    }

    fn name(&self) -> &str {
        "Deferred Lighting"
    }

    fn description(&self) -> &str {
        "Fullscreen deferred lighting pass with Cook-Torrance BRDF"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let hdr_format = world
                .get_resource::<RenderTargetSettings>()
                .map(|settings| *settings)
                .unwrap_or_default()
                .hdr_format;

            let profiles = crate::subsurface::profile_usage(world);
            let split = graph.schedules_feature("acacia::subsurface") && profiles.diffuse;
            let multisampled = graph.sample_count() > 1;
            let ssr_attempt = acacia_post::SsrTemporalState::producer_attempt(
                world,
                graph,
                acacia_post::ssr_temporal::SsrProducer::DeferredLighting,
            );
            graph.add_pass("deferred_lighting", |b| {
                let gbuffer_ids = gbuffer::GBufferIds {
                    albedo: b.read("albedo"),
                    normal: b.read("normal"),
                    metallic_roughness: b.read("metallic_roughness"),
                    emissive: b.read("emissive"),
                    model: b.read("model"),
                    // Positions come from the depth (its resolve when multisampled).
                    // Only the pixels the gbuffer pass drew are shaded; the rest keep
                    // the camera's clear. Single-sampled the shader discards the far
                    // plane; multisampled the pass depth tests each sample as well.
                    depth: b.read("depth"),
                };
                if multisampled {
                    b.read_depth("depth");
                }

                // The SSAO, when on, darkens the ambient light.
                let lighting = LightingInputs::read_opaque(b, ssr_attempt.clone(), true);

                b.write_color("hdr", hdr_format);
                if split {
                    b.write_color_with_clear("sss_irradiance", hdr_format, acacia_rhi::Color::TRANSPARENT);
                }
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
                    let cookies_active = world
                        .get_resource::<crate::light_cookies::LightCookies3D>()
                        .is_some_and(|cookies| cookies.is_active());
                    let variant = pipeline_res.lighting_variant(cookies_active);
                    if cookies_active && let Some(group) = world.get_resource::<crate::lighting_group::LightingGroup>()
                    {
                        group.log_cookie_budget_drops(res.gpu, true, variant);
                    }
                    let Some(lighting_bg) = lighting.bind(world, res, variant) else {
                        return;
                    };

                    let instances = receiver_instances(world, res.buffers, &pipeline_res.placeholder_instances);
                    let Some(gbuffer_bg) = gbuffer::bind(res, &pipeline_res.gbuffer_bg_layout, gbuffer_ids, instances)
                    else {
                        tracing::warn!("deferred_lighting: G-buffer binding failed");
                        return;
                    };
                    let Ok(pipeline) = pipeline_res.pipeline_for(split, cookies_active) else {
                        tracing::warn!("deferred_lighting: pipeline lookup failed");
                        return;
                    };

                    let pass = ctx.pass();
                    pass.set_pipeline(&pipeline);
                    pass.set_bind_group(0, camera_bg, &[]);
                    pass.set_bind_group(1, &lighting_bg, &[]);
                    pass.set_bind_group(2, &gbuffer_bg, &[]);
                    pass.draw(0..3, 0..1);
                    if let Some(attempt) = &ssr_attempt {
                        attempt.producer_encoded(acacia_post::ssr_temporal::SsrProducer::DeferredLighting);
                    }
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaDeferredLightingFeature {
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
        ]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }

    fn required_by(&self) -> RenderingPaths {
        RenderingPaths::only(RenderingPath::Deferred)
    }
}

pub(super) fn receiver_instances<'a>(
    world: &World,
    buffers: &'a acacia_gpu::BufferStore,
    placeholder: &'a acacia_gpu::api::Buffer,
) -> &'a acacia_gpu::api::Buffer {
    world
        .get_resource::<InstanceTable>()
        .and_then(|table| table.buffer())
        .and_then(|id| buffers.get(id).ok())
        .unwrap_or(placeholder)
}
