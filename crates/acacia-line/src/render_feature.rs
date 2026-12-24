use std::borrow::Cow;

use acacia_ecs::World;
use acacia_render::{AcaciaRenderFeature, AcaciaRenderer, PipelineSlot, RenderPassEvent, RenderTargetSettings};

use crate::gpu::{LineGpuResources, LineRenderTarget, line_color_format};

pub const LINE_RENDER_FEATURE_ID: &str = "acacia::line_ribbon";
const LINE_COLOR_TARGET: &str = "hdr";
const LINE_DEPTH_TARGET: &str = "depth";

pub struct AcaciaLineRenderFeature {
    target: Cow<'static, str>,
}

impl Default for AcaciaLineRenderFeature {
    fn default() -> Self {
        Self::with_target(LINE_COLOR_TARGET)
    }
}

impl AcaciaLineRenderFeature {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_target(target: impl Into<Cow<'static, str>>) -> Self {
        Self { target: target.into() }
    }

    pub fn target(&self) -> &str {
        &self.target
    }
}

impl AcaciaRenderFeature for AcaciaLineRenderFeature {
    fn id(&self) -> &'static str {
        LINE_RENDER_FEATURE_ID
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::AfterTransparents)
    }

    fn order(&self) -> i32 {
        500
    }

    fn name(&self) -> &str {
        "Line and Trail Ribbons"
    }

    fn description(&self) -> &str {
        "Draws depth-tested transparent 3D lines and trails"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let settings = world
                .get_resource::<RenderTargetSettings>()
                .map(|settings| *settings)
                .unwrap_or_default();
            let target = self.target.clone();
            let color_format = line_color_format(world, &target);

            graph.add_pass("line_ribbons", move |builder| {
                builder.write_color(&target, color_format);
                if builder.has_resource(LINE_DEPTH_TARGET) {
                    builder.read_depth(LINE_DEPTH_TARGET);
                } else {
                    builder.write_depth(LINE_DEPTH_TARGET, settings.depth_format);
                }
                builder.set_execute_with_world(|context, world, _resources| {
                    let Some(resources) = world.get_resource::<LineGpuResources>() else {
                        return;
                    };
                    resources.render(context.pass());
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaLineRenderFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        Vec::new()
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color(self.target.to_string()),
            PipelineSlot::Depth(LINE_DEPTH_TARGET.to_string()),
        ]
    }
}

/// Add the ribbon pass to the world's renderer once it has one, at the
/// pass's event: over the scene in `hdr`, before the first pass that reads
/// the scene colour.
pub(crate) fn ensure_line_render_feature(world: &mut World) {
    let target = world
        .get_resource::<LineRenderTarget>()
        .map(|target| target.clone())
        .unwrap_or_default();
    let Some(mut pipeline) = world.get_resource_mut::<AcaciaRenderer>() else {
        return;
    };
    if !pipeline.has_feature(LINE_RENDER_FEATURE_ID) {
        pipeline.add_feature(Box::new(AcaciaLineRenderFeature::with_target(target.target)));
    }
}

#[cfg(test)]
#[path = "tests/render_feature/mod.rs"]
mod tests;
