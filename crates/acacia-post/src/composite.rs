//! Swapchain composite feature built directly on public [`RenderGraph`] verbs.

use acacia_render::engine::NativeRenderFeature;
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot};
use acacia_render::{BlitDesc, RenderGraph, RenderGraphContext, RenderPassEvent};

/// Blit LDR result to the swapchain surface.
pub struct AcaciaCompositeFeature;

impl AcaciaRenderFeature for AcaciaCompositeFeature {
    fn in_capture(&self) -> bool {
        false
    }

    fn id(&self) -> &'static str {
        "acacia::composite"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::Composite)
    }

    fn order(&self) -> i32 {
        0
    }

    fn name(&self) -> &str {
        "Composite"
    }

    fn description(&self) -> &str {
        "Blit LDR result to the swapchain surface"
    }

    fn add_passes(&self, graph: &mut RenderGraph, _ctx: &RenderGraphContext<'_>) {
        let Some(source) = graph.texture("anti_aliased_ldr").or_else(|| graph.camera_ldr()) else {
            return;
        };
        let Some(destination) = graph.frame_output() else {
            return;
        };
        if let Err(error) = graph.add_raster_pass("composite", |pass| {
            pass.read_texture(source)?;
            pass.write_color(destination)?;
            pass.blit(BlitDesc::new(source, destination))?;
            Ok(())
        }) {
            tracing::warn!("composite pass registration failed: {error}");
        }
    }
}

impl NativeRenderFeature for AcaciaCompositeFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("ldr".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(acacia_render::FRAME_TARGET_GRAPH_OUTPUT.into())]
    }
}

#[cfg(test)]
#[path = "tests/composite/mod.rs"]
mod tests;
