use std::collections::HashMap;

use acacia_ecs::{RenderLayers, World};
use acacia_rhi::TextureFormat;

use crate::{
    AcaciaRenderFeature, CameraViewportPixels, CurrentRenderCamera, CurrentRenderView, FRAME_TARGET_GRAPH_OUTPUT,
    FrameTarget, NativeRenderFeature, PipelineSlot, RenderGraph, RenderGraphContext, RenderPassEvent,
    RenderTargetSettings, camera_pass_rect, collect_camera_viewports,
};

use super::gpu::draw_world_text_entry_in_view;
use super::prepare::{WorldTextDrawEntry, WorldTextDrawList};

/// Stable render feature identifier for standalone world-space text rendering.
pub const WORLD_TEXT_FEATURE_ID: &str = "acacia::world_text";

/// Collect [`WorldTextDrawList`] entries visible to the active camera's culling mask.
pub fn collect_visible_world_text_entries(world: &World) -> Vec<WorldTextDrawEntry> {
    let culling_mask = world
        .get_resource::<CurrentRenderCamera>()
        .map_or(u32::MAX, |camera| camera.culling_mask);
    world
        .get_resource::<WorldTextDrawList>()
        .map(|list| {
            list.entries
                .iter()
                .filter(|entry| {
                    world
                        .get_component::<RenderLayers>(entry.entity)
                        .map_or(RenderLayers::DEFAULT, |layers| *layers)
                        .intersects(culling_mask)
                })
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

fn world_text_target_format(world: &World, target: &str) -> TextureFormat {
    if target == FRAME_TARGET_GRAPH_OUTPUT {
        let camera_format = world
            .get_resource::<CurrentRenderCamera>()
            .and_then(|camera| camera.target_texture)
            .and_then(|bits| {
                let handle: acacia_rhi::Handle<acacia_gpu::RuntimeRenderTextureEntry> =
                    acacia_rhi::Handle::from_bits(bits)?;
                world
                    .get_resource::<acacia_gpu::RuntimeRenderTextureRegistry>()?
                    .get(handle)
                    .map(|rt| acacia_gpu::engine::texture_format_to_rhi(rt.format))
            });
        if let Some(format) = camera_format.or_else(|| world.get_resource::<FrameTarget>().map(|t| t.format)) {
            return format;
        }
    }
    world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
        .unwrap_or_default()
        .ldr_format
}

/// Standalone render feature drawing [`super::TextRenderer`] entries when neither
/// 2D sprite interleaving nor world-space UI interleaving already drew them.
pub struct AcaciaWorldTextFeature {
    target: &'static str,
    depth_attachment: bool,
}

impl AcaciaWorldTextFeature {
    pub fn new(target: &'static str, depth_attachment: bool) -> Self {
        Self {
            target,
            depth_attachment,
        }
    }
}

impl Default for AcaciaWorldTextFeature {
    fn default() -> Self {
        Self::new("ldr", true)
    }
}

impl AcaciaRenderFeature for AcaciaWorldTextFeature {
    fn id(&self) -> &'static str {
        WORLD_TEXT_FEATURE_ID
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(if self.target == FRAME_TARGET_GRAPH_OUTPUT {
            RenderPassEvent::AfterRendering
        } else {
            RenderPassEvent::UI
        })
    }

    fn order(&self) -> i32 {
        5
    }

    fn name(&self) -> &str {
        "World Text"
    }

    fn description(&self) -> &str {
        "Standalone world-space TextRenderer glyphs rendered into the visible render pipeline"
    }

    fn add_passes(&self, graph: &mut RenderGraph, ctx: &RenderGraphContext<'_>) {
        crate::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            if graph.is_world_text_interleaved() {
                return;
            }
            let entries = collect_visible_world_text_entries(world);
            if entries.is_empty() {
                return;
            }
            let target = self.target;
            let native = graph.native_output_rect();
            let output_upscale = (target == FRAME_TARGET_GRAPH_OUTPUT).then(|| graph.output_upscale());
            let depth_attachment = self.depth_attachment;
            let format = world_text_target_format(world, target);
            let output_import = graph.imported_texture(FRAME_TARGET_GRAPH_OUTPUT);
            graph.add_pass("world_text", |b| {
                b.read(target);
                if depth_attachment {
                    b.read_depth("depth");
                }
                let target_id = b.write_color(target, format);
                b.set_execute_with_world(move |ctx, world, res| {
                    let Some(current_view) = world.get_resource::<CurrentRenderView>() else {
                        return;
                    };
                    let view = match output_upscale {
                        Some(upscale) => current_view.cropped_to_output(upscale),
                        None => *current_view,
                    };
                    let Some(handle) = res.allocations.attachment_handle(target_id) else {
                        return;
                    };
                    let Ok(texture) = res.textures.texture(handle) else {
                        return;
                    };
                    let (width, height) = (texture.width(), texture.height());
                    let mut viewports = HashMap::new();
                    collect_camera_viewports(world, &mut viewports);
                    let (output_width, output_height) = output_import
                        .and_then(|handle| res.textures.texture(handle).ok())
                        .map(|t| (t.width(), t.height()))
                        .unwrap_or((width, height));
                    let camera = view
                        .entity
                        .and_then(|entity| viewports.get(&entity).copied())
                        .map(|viewport| crate::engine::viewport_pixel_rect(viewport, output_width, output_height))
                        .unwrap_or(CameraViewportPixels {
                            x: native.0,
                            y: native.1,
                            width: native.2,
                            height: native.3,
                        });
                    let intermediate = (target != FRAME_TARGET_GRAPH_OUTPUT).then_some((width, height));
                    let Some(viewport) = camera_pass_rect(camera, native, intermediate) else {
                        return;
                    };
                    for entry in &entries {
                        draw_world_text_entry_in_view(
                            ctx.pass(),
                            world,
                            &view,
                            entry,
                            format,
                            viewport,
                            depth_attachment,
                        );
                    }
                });
            });
        });
    }
}

impl NativeRenderFeature for AcaciaWorldTextFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        let mut slots = vec![PipelineSlot::Color(self.target.into())];
        if self.depth_attachment {
            slots.push(PipelineSlot::Depth("depth".into()));
        }
        slots
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(self.target.into())]
    }
}

#[cfg(test)]
#[path = "../tests/world_text/feature.rs"]
mod tests;
