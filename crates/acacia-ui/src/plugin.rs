use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_loader::AssetServer;
use acacia_render::config::RenderFeatureConstructorRegistry;
use acacia_render::{CameraViewportProviders, RenderPipeline};
use acacia_ui_paint::{
    UiDrawList, UiGpuBuffers, UiOverlayDrawList, UiOverlayTargetFeature, UiScreenCameraDrawList,
    UiWorldSpaceDrawList,
};
use acacia_ui_text::{FontSystem, GlyphAtlas};

use crate::canvas_state::{UiDocumentAssets, UiDocumentStore, UiEventQueue, UiFontAssets};
use crate::css_loader::CssLoader;
use crate::document_loader::UIDocumentLoader;
use crate::integration::UiImageResolvers;
use crate::systems::{
    ui_canvas_sync_system, ui_css_load_system, ui_css_restyle_system,
    ui_event_queue_begin_frame_system, ui_font_asset_sync_system, ui_frame_context_system,
    ui_gpu_upload_system, ui_input_system, ui_layout_system, ui_paint_system,
    ui_style_resolution_system, ui_text_shaping_system, ui_transition_system, UiFrameContext,
    UiTransitionScratch,
};

pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        build_ui_plugin(app, "ldr");
    }
}

#[derive(Clone, Copy, Debug)]
pub struct UiPluginWithOverlayTarget {
    overlay_target: &'static str,
}

impl UiPlugin {
    pub fn with_overlay_target(overlay_target: &'static str) -> UiPluginWithOverlayTarget {
        UiPluginWithOverlayTarget { overlay_target }
    }
}

impl Plugin for UiPluginWithOverlayTarget {
    fn build(&self, app: &mut App) {
        build_ui_plugin(app, self.overlay_target);
    }
}

fn build_ui_plugin(app: &mut App, overlay_target: &'static str) {
    app.add_resource(UiDocumentStore::new());
    app.add_resource(UiEventQueue::new());
    if app.world.get_resource::<UiDocumentAssets>().is_none() {
        app.add_resource(UiDocumentAssets::new());
    }
    app.add_resource(UiFontAssets::new());
    app.add_resource(UiDrawList::new());
    app.add_resource(UiOverlayDrawList::new());
    app.add_resource(FontSystem::new());
    app.add_resource(GlyphAtlas::new());
    app.add_resource(UiGpuBuffers::default());
    app.add_resource(UiScreenCameraDrawList::new());
    app.add_resource(UiWorldSpaceDrawList::new());
    app.add_resource(UiFrameContext::default());
    app.add_resource(UiTransitionScratch::default());
    if app
        .world
        .get_resource::<CameraViewportProviders>()
        .is_none()
    {
        app.add_resource(CameraViewportProviders::new());
    }
    if app.world.get_resource::<UiImageResolvers>().is_none() {
        app.add_resource(UiImageResolvers::new());
    }

    // Ensure AssetServer exists and register the UIDocument loader so
    // `.html` cache files imported with `type_name = "acacia.uicore.uidocument"` can be
    // hydrated into `UIDocument` handles at runtime.
    if app.world.get_resource::<AssetServer>().is_none() {
        app.add_resource(AssetServer::new());
    }
    {
        let server = app.world.resource_mut::<AssetServer>();
        server.register_loader(acacia_image::ImageLoader);
        server.register_loader(UIDocumentLoader);
        server.register_loader(CssLoader);
    }

    app.world.register_component::<crate::UICanvas>("UICanvas");

    app.add_exclusive_system(Phase::LateUpdate, ui_event_queue_begin_frame_system);
    app.add_exclusive_system(Phase::LateUpdate, ui_canvas_sync_system);
    app.add_exclusive_system(Phase::LateUpdate, ui_css_load_system);
    app.add_exclusive_system(Phase::LateUpdate, ui_css_restyle_system);
    app.add_exclusive_system(Phase::LateUpdate, ui_style_resolution_system);
    app.add_exclusive_system(Phase::LateUpdate, ui_transition_system);
    app.add_exclusive_system(Phase::LateUpdate, ui_font_asset_sync_system);
    app.add_exclusive_system(Phase::LateUpdate, ui_frame_context_system);
    // Layout shapes text at constrained widths via taffy's measure hook,
    // then text shaping consumes those final shapes.
    app.add_exclusive_system(Phase::LateUpdate, ui_layout_system);
    app.add_exclusive_system(Phase::LateUpdate, ui_text_shaping_system);
    app.add_exclusive_system(Phase::LateUpdate, ui_input_system);
    app.add_exclusive_system(Phase::PreRender, ui_frame_context_system);
    app.add_exclusive_system(Phase::PreRender, ui_paint_system);
    app.add_exclusive_system(Phase::PreRender, ui_gpu_upload_system);

    if let Some(registry) = app
        .world
        .get_resource_mut::<acacia_node::NodeComponentRegistry>()
    {
        crate::canvas_serde::register_ui_canvas_descriptor(registry);
    }

    // Register the three UI overlay constructors this package owns. Hosted in
    // acacia-ui-paint (which owns the concrete feature types) and called from the
    // shared build path so both UiPlugin variants register the same set.
    acacia_ui_paint::register_authored_feature_constructors(
        RenderFeatureConstructorRegistry::ensure_in(&mut app.world),
    );

    if let Some(pipeline) = app.world.get_resource_mut::<RenderPipeline>() {
        insert_ui_overlay_feature(pipeline, overlay_target);
    }
}

fn insert_ui_overlay_feature(pipeline: &mut RenderPipeline, overlay_target: &'static str) {
    if pipeline.has_feature("acacia::ui_overlay") {
        return;
    }

    let idx = pipeline
        .feature_index("acacia::composite")
        .map(|index| {
            if overlay_target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT {
                index + 1
            } else {
                index
            }
        })
        .or_else(|| {
            pipeline
                .feature_index("acacia::tonemap")
                .map(|index| index + 1)
        })
        .unwrap_or(pipeline.feature_count());
    pipeline.insert_feature(idx, Box::new(UiOverlayTargetFeature::new(overlay_target)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::World;
    use acacia_render::feature::RenderFeature;
    use acacia_render::graph::RenderGraph;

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
    fn ldr_overlay_inserts_before_composite() {
        let mut pipeline = RenderPipeline::new();
        pipeline.add_feature(Box::new(TestFeature {
            id: "acacia::tonemap",
        }));
        pipeline.add_feature(Box::new(TestFeature {
            id: "acacia::composite",
        }));

        insert_ui_overlay_feature(&mut pipeline, "ldr");

        let ids = pipeline
            .feature_info()
            .iter()
            .map(|feature| feature.id)
            .collect::<Vec<_>>();
        assert_eq!(
            ids,
            vec!["acacia::tonemap", "acacia::ui_overlay", "acacia::composite"]
        );
    }

    #[test]
    fn graph_output_overlay_inserts_after_composite() {
        let mut pipeline = RenderPipeline::new();
        pipeline.add_feature(Box::new(TestFeature {
            id: "acacia::render2d",
        }));
        pipeline.add_feature(Box::new(TestFeature {
            id: "acacia::composite",
        }));

        insert_ui_overlay_feature(&mut pipeline, acacia_render::FRAME_TARGET_GRAPH_OUTPUT);

        let ids = pipeline
            .feature_info()
            .iter()
            .map(|feature| feature.id)
            .collect::<Vec<_>>();
        assert_eq!(
            ids,
            vec![
                "acacia::render2d",
                "acacia::composite",
                "acacia::ui_overlay"
            ]
        );
    }
}
