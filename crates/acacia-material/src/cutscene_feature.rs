//! Fullscreen video "cutscene" render pass.
//!
//! Presents a video frame fullscreen over the tonemapped rendered world (and
//! under the UI overlay, so subtitles / a skip button still draw on top) - the engine's
//! equivalent of Unity's `CameraNearPlane` video render mode. The decoded frame
//! is published as a GPU texture in the [`VideoCutscene`] resource (by
//! `acacia-video`'s world system); this feature blits it onto an explicitly
//! configured color target.
//!
//! It reuses the existing fullscreen composite pipeline ([`FullscreenPipelineRes`])
//! rather than introducing its own: the composite shader is a pass-through blit
//! with the correct fullscreen-triangle UVs, and its pipelines already cover the
//! LDR/swapchain formats. Color is correct end-to-end with the default
//! `Rgba8UnormSrgb` LDR target and sRGB swapchain formats — the sRGB runtime
//! texture decodes to linear on sample and the sRGB target re-encodes on store,
//! matching how tonemap fills `ldr`.
//!
//! Mirrors [`crate::skybox_feature::SkyboxFeature`]: the pass is always added
//! and early-returns inside its callback when no cutscene is active. Because it
//! re-declares the already-written color target, the attachment loads
//! (`LoadOp::Load`), so an idle cutscene preserves the rendered world rather than
//! clearing it.

use acacia_ecs::World;
use acacia_gpu::TextureHandle;
use acacia_render::cutscene::VideoCutscene;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::{FrameTarget, RenderTargetSettings, FRAME_TARGET_GRAPH_OUTPUT};
use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

use crate::unlit::FullscreenPipelineRes;

/// Blits the active fullscreen video cutscene onto an existing color target.
pub struct VideoCutsceneFeature {
    target: &'static str,
}

impl VideoCutsceneFeature {
    pub fn new(target: &'static str) -> Self {
        Self { target }
    }

    pub fn ldr() -> Self {
        Self::new("ldr")
    }
}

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
        vec![PipelineSlot::Color(self.target.into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(self.target.into())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let target = self.target;
        let target_format = cutscene_target_format(target, world);

        // The pass blits the sRGB runtime texture straight into the configured
        // target. It round-trips only when that target re-encodes on store.
        // Warn rather than silently mis-color.
        if !target_format.is_srgb() {
            warn_non_srgb_target_once(target, target_format);
        }

        graph.add_pass("video_cutscene", |b| {
            // Re-declaring the already-written target adds the ordering edge to
            // the previous writer and an implicit read, so the attachment loads
            // (preserving the rendered world) and a disabled cutscene is a no-op,
            // not a clear.
            b.write_color(target, target_format);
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
                let Some(pipeline) = fs_res.composite_pipeline_for(target_format) else {
                    tracing::warn!(
                        "video_cutscene: unsupported target {target} format {target_format:?}"
                    );
                    return;
                };

                let Ok(bind_group) =
                    res.gpu
                        .create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                            label: Some("video_cutscene_bg"),
                            layout: &fs_res.composite_bg_layout,
                            entries: &[
                                acacia_gpu::api::BindGroupEntry {
                                    binding: 0,
                                    resource: acacia_gpu::api::BindingResource::TextureView(view),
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
                    tracing::warn!("video_cutscene: bind group creation failed");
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

fn warn_non_srgb_target_once(target: &'static str, target_format: acacia_gpu::api::TextureFormat) {
    static WARNED: OnceLock<Mutex<HashSet<(&'static str, acacia_gpu::api::TextureFormat)>>> =
        OnceLock::new();
    let warned = WARNED.get_or_init(|| Mutex::new(HashSet::new()));
    let Ok(mut warned) = warned.lock() else {
        return;
    };
    if warned.insert((target, target_format)) {
        tracing::warn!(
            "video_cutscene: target {target} format {target_format:?} is not sRGB; the \
             cutscene assumes an sRGB target and will be color-incorrect with this format"
        );
    }
}

fn cutscene_target_format(target: &'static str, world: &World) -> acacia_gpu::api::TextureFormat {
    if target == FRAME_TARGET_GRAPH_OUTPUT {
        world
            .get_resource::<FrameTarget>()
            .map(|target| target.format)
            .unwrap_or_else(|| {
                world
                    .get_resource::<RenderTargetSettings>()
                    .copied()
                    .unwrap_or_default()
                    .ldr_format
            })
    } else {
        world
            .get_resource::<RenderTargetSettings>()
            .copied()
            .unwrap_or_default()
            .ldr_format
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_render::debug::compiled_pass_names;

    #[test]
    fn cutscene_feature_id_and_slots() {
        let f = VideoCutsceneFeature::ldr();
        assert_eq!(f.id(), "acacia::video_cutscene");
        assert!(f.requires().contains(&PipelineSlot::Color("ldr".into())));
        assert!(f.produces().contains(&PipelineSlot::Color("ldr".into())));
    }

    #[test]
    fn cutscene_feature_can_target_swapchain_graph_output() {
        let f = VideoCutsceneFeature::new(FRAME_TARGET_GRAPH_OUTPUT);
        assert_eq!(
            f.requires(),
            vec![PipelineSlot::Color(FRAME_TARGET_GRAPH_OUTPUT.into())]
        );
        assert_eq!(
            f.produces(),
            vec![PipelineSlot::Color(FRAME_TARGET_GRAPH_OUTPUT.into())]
        );
    }

    /// The cutscene must compile into the graph between tonemap and composite,
    /// and (when present) before the UI overlay so UI draws on top.
    #[test]
    fn frame_graph_orders_cutscene_after_tonemap_before_composite() {
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        crate::features::OpaqueUnlitFeature.build(&mut graph, &world);
        crate::features::TonemapFeature::new().build(&mut graph, &world);
        VideoCutsceneFeature::ldr().build(&mut graph, &world);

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
