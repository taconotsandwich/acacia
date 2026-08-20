use std::borrow::Cow;

use acacia_ecs::World;
use acacia_render::{
    PipelineSlot, RenderFeature, RenderGraph, RenderPipeline, RenderTargetSettings,
};

use crate::gpu::{line_color_format, LineGpuResources, LineRenderTarget};

pub const LINE_RENDER_FEATURE_ID: &str = "acacia::line_ribbon";
const LINE_COLOR_TARGET: &str = "hdr";
const LINE_DEPTH_TARGET: &str = "depth";
const TONEMAP_FEATURE_ID: &str = "acacia::tonemap";
const COMPOSITE_FEATURE_ID: &str = "acacia::composite";

pub struct LineRenderFeature {
    target: Cow<'static, str>,
}

impl Default for LineRenderFeature {
    fn default() -> Self {
        Self::with_target(LINE_COLOR_TARGET)
    }
}

impl LineRenderFeature {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_target(target: impl Into<Cow<'static, str>>) -> Self {
        Self {
            target: target.into(),
        }
    }

    pub fn target(&self) -> &str {
        &self.target
    }
}

impl RenderFeature for LineRenderFeature {
    fn id(&self) -> &'static str {
        LINE_RENDER_FEATURE_ID
    }

    fn name(&self) -> &str {
        "Line and Trail Ribbons"
    }

    fn description(&self) -> &str {
        "Draws depth-tested transparent 3D lines and trails"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        Vec::new()
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color(self.target.to_string()),
            PipelineSlot::Depth(LINE_DEPTH_TARGET.to_string()),
        ]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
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
    }
}

pub(crate) fn ensure_line_render_feature(world: &mut World) {
    let target = world
        .get_resource::<LineRenderTarget>()
        .map(|target| target.clone())
        .unwrap_or_default();
    let Some(pipeline) = world.get_resource_mut::<RenderPipeline>() else {
        return;
    };
    if pipeline.has_feature(LINE_RENDER_FEATURE_ID) {
        return;
    }

    let insertion_index = pipeline
        .feature_index(TONEMAP_FEATURE_ID)
        .or_else(|| pipeline.feature_index(COMPOSITE_FEATURE_ID))
        .unwrap_or_else(|| pipeline.feature_count());
    pipeline.insert_feature(
        insertion_index,
        Box::new(LineRenderFeature::with_target(target.target)),
    );
}

#[cfg(test)]
mod tests {
    use acacia_render::feature::RenderFeature;

    use super::*;

    struct TestFeature {
        id: &'static str,
    }

    impl RenderFeature for TestFeature {
        fn id(&self) -> &'static str {
            self.id
        }

        fn name(&self) -> &str {
            self.id
        }

        fn build(&self, _graph: &mut RenderGraph, _world: &World) {}
    }

    #[test]
    fn feature_declares_depth_and_color_slots() {
        let feature = LineRenderFeature::new();

        assert_eq!(feature.id(), LINE_RENDER_FEATURE_ID);
        assert_eq!(feature.target(), LINE_COLOR_TARGET);
        assert!(feature.requires().is_empty());
        assert_eq!(
            feature.produces(),
            vec![
                PipelineSlot::Color(LINE_COLOR_TARGET.to_string()),
                PipelineSlot::Depth(LINE_DEPTH_TARGET.to_string()),
            ]
        );
    }

    #[test]
    fn feature_builds_color_and_depth_attachments() {
        let world = World::new();
        let mut graph = RenderGraph::new(64, 64);

        LineRenderFeature::new().build(&mut graph, &world);

        assert_eq!(graph.pass_count(), 1);
        assert!(graph.has_resource(LINE_COLOR_TARGET));
        assert!(graph.has_resource(LINE_DEPTH_TARGET));
    }

    #[test]
    fn registration_inserts_before_tonemap() {
        let mut world = World::new();
        world.insert_resource(LineRenderTarget::default());
        let mut pipeline = RenderPipeline::new();
        pipeline.add_feature(Box::new(TestFeature { id: "opaque" }));
        pipeline.add_feature(Box::new(TestFeature {
            id: TONEMAP_FEATURE_ID,
        }));
        pipeline.add_feature(Box::new(TestFeature {
            id: COMPOSITE_FEATURE_ID,
        }));
        world.insert_resource(pipeline);

        ensure_line_render_feature(&mut world);

        let info = world.resource::<RenderPipeline>().feature_info();
        let ids: Vec<_> = info.iter().map(|feature| feature.id).collect();
        assert_eq!(
            ids,
            vec![
                "opaque",
                LINE_RENDER_FEATURE_ID,
                TONEMAP_FEATURE_ID,
                COMPOSITE_FEATURE_ID
            ]
        );
    }

    #[test]
    fn registration_is_idempotent() {
        let mut world = World::new();
        world.insert_resource(LineRenderTarget::default());
        world.insert_resource(RenderPipeline::new());

        ensure_line_render_feature(&mut world);
        ensure_line_render_feature(&mut world);

        assert_eq!(world.resource::<RenderPipeline>().feature_count(), 1);
    }

    #[test]
    fn standalone_line_pipeline_validates() {
        let mut pipeline = RenderPipeline::new();
        pipeline.add_feature(Box::new(LineRenderFeature::new()));

        assert!(pipeline.validate().is_ok());
    }
}
