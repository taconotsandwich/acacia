//! Swapchain composite feature.

use acacia_ecs::World;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::RenderGraph;

use crate::fullscreen::FullscreenPipelineRes;

/// Blit LDR result to the swapchain surface.
pub struct CompositeFeature;

fn composite_output_rect(graph: &RenderGraph) -> (u32, u32, u32, u32) {
    graph.native_output_rect()
}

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
        let (viewport_x, viewport_y, viewport_width, viewport_height) =
            composite_output_rect(graph);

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composite_feature_requires_ldr_and_produces_frame_target() {
        let feature = CompositeFeature;
        assert!(feature
            .requires()
            .contains(&PipelineSlot::Color("ldr".into())));
        assert!(feature.produces().contains(&PipelineSlot::Color(
            acacia_render::FRAME_TARGET_GRAPH_OUTPUT.into()
        )));
    }

    #[test]
    fn composite_output_rect_stays_native_when_render_extent_is_scaled() {
        let mut graph = RenderGraph::new(1920, 1080);
        graph.set_viewport_rect(0, 0, 960, 540);
        graph.set_native_output_rect(0, 0, 1920, 1080);

        assert_eq!(composite_output_rect(&graph), (0, 0, 1920, 1080));
    }
}
