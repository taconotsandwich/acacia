//! Fullscreen video "cutscene" render pass.
//!
//! Presents a video frame fullscreen over the tonemapped rendered world (and
//! under the UI overlay, so subtitles / a skip button still draw on top) - the engine's
//! equivalent of Unity's `CameraNearPlane` video render mode. The decoded frame
//! is published as a GPU texture in the [`VideoCutscene`] resource (by
//! `acacia-video`'s world system); this feature blits it onto the `ldr` target.
//!
//! It reuses the existing fullscreen composite pipeline ([`FullscreenPipelineRes`])
//! rather than introducing its own: the composite shader is a pass-through blit
//! with the correct fullscreen-triangle UVs, and its pipelines already cover the
//! LDR formats. Color is correct end-to-end with the default `Rgba8UnormSrgb`
//! LDR target — the sRGB runtime texture decodes to linear on sample and the
//! sRGB target re-encodes on store, matching how tonemap fills `ldr`.
//!
//! Mirrors [`crate::skybox_feature::SkyboxFeature`]: the pass is always added
//! and early-returns inside its callback when no cutscene is active. Because it
//! re-declares the already-written `ldr` target, the attachment loads
//! (`LoadOp::Load`), so an idle cutscene preserves the rendered world rather than
//! clearing it.

use acacia_ecs::World;
use acacia_gpu::TextureHandle;
use acacia_render::cutscene::VideoCutscene;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::RenderTargetSettings;

use crate::unlit::FullscreenPipelineRes;

/// Blits the active fullscreen video cutscene onto the LDR target.
pub struct VideoCutsceneFeature;

impl RenderFeature for VideoCutsceneFeature {
    fn id(&self) -> &'static str {
        "acacia::video_cutscene"
    }

    fn name(&self) -> &str {
        "Video Cutscene"
    }

    fn description(&self) -> &str {
        "Fullscreen video presented over the rendered world"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("ldr".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("ldr".into())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let ldr_format = world
            .get_resource::<RenderTargetSettings>()
            .copied()
            .unwrap_or_default()
            .ldr_format;

        // The pass blits the sRGB runtime texture straight into `ldr`, which
        // round-trips only when `ldr` re-encodes on store — i.e. an sRGB format
        // (the engine default, Rgba8UnormSrgb). With a linear LDR target the
        // video would be written too dark. Warn rather than silently mis-color.
        if !ldr_format.is_srgb() {
            tracing::warn!(
                "video_cutscene: LDR target {ldr_format:?} is not sRGB; the cutscene assumes an \
                 sRGB LDR target and will be color-incorrect with this format"
            );
        }

        graph.add_pass("video_cutscene", |b| {
            // Re-declaring the already-written `ldr` adds the ordering edge to
            // tonemap and an implicit read, so the attachment loads (preserving
            // the rendered world) and a disabled cutscene is a no-op, not a clear.
            b.write_color("ldr", ldr_format);
            b.set_execute_with_world(move |ctx, world, res| {
                let Some(cutscene) = world.get_resource::<VideoCutscene>() else {
                    return;
                };
                if !cutscene.enabled || cutscene.texture == TextureHandle::PLACEHOLDER {
                    return;
                }
                let Some(fs_res) = world.get_resource::<FullscreenPipelineRes>() else {
                    tracing::warn!("video_cutscene: FullscreenPipelineRes missing");
                    return;
                };
                let Ok(view) = res.textures.view(cutscene.texture) else {
                    tracing::warn!("video_cutscene: texture view failed");
                    return;
                };
                let Some(pipeline) = fs_res.composite_pipeline_for(ldr_format) else {
                    tracing::warn!("video_cutscene: unsupported LDR format {ldr_format:?}");
                    return;
                };

                let bind_group = res
                    .gpu
                    .device()
                    .create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("video_cutscene_bg"),
                        layout: &fs_res.composite_bg_layout,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::TextureView(view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::Sampler(&fs_res.sampler),
                            },
                        ],
                    });

                let pass = ctx.wgpu_pass();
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
    use acacia_render::debug::compiled_pass_names;

    #[test]
    fn cutscene_feature_id_and_slots() {
        let f = VideoCutsceneFeature;
        assert_eq!(f.id(), "acacia::video_cutscene");
        assert!(f.requires().contains(&PipelineSlot::Color("ldr".into())));
        assert!(f.produces().contains(&PipelineSlot::Color("ldr".into())));
    }

    /// The cutscene must compile into the graph between tonemap and composite,
    /// and (when present) before the UI overlay so UI draws on top.
    #[test]
    fn frame_graph_orders_cutscene_after_tonemap_before_composite() {
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        crate::features::OpaqueUnlitFeature.build(&mut graph, &world);
        crate::features::TonemapFeature::new().build(&mut graph, &world);
        VideoCutsceneFeature.build(&mut graph, &world);

        graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
        crate::features::CompositeFeature.build(&mut graph, &world);
        graph.set_output("swapchain");

        let compiled = graph.compile().expect("graph compiles with cutscene");
        let names = compiled_pass_names(&graph, &compiled);
        assert_eq!(
            names,
            vec!["unlit_forward", "tonemap", "video_cutscene", "composite"]
        );
    }
}
