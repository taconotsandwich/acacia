use super::*;
use acacia_render3d::Camera3D;

pub struct FailedRenderFeature {
    graph_failure: bool,
}
impl acacia_render::RenderFeature for FailedRenderFeature {
    fn id(&self) -> &'static str {
        "fixture::failed_render"
    }
    fn name(&self) -> &str {
        "Failed render fixture"
    }
    fn requires(&self) -> Vec<acacia_render::PipelineSlot> {
        if self.graph_failure {
            Vec::new()
        } else {
            vec![acacia_render::PipelineSlot::Color(
                "missing_fixture_input".into(),
            )]
        }
    }
    fn produces(&self) -> Vec<acacia_render::PipelineSlot> {
        vec![acacia_render::PipelineSlot::Color(
            acacia_render::FRAME_TARGET_GRAPH_OUTPUT.into(),
        )]
    }
    fn build(&self, graph: &mut acacia_render::RenderGraph, _world: &acacia_ecs::World) {
        graph.add_pass("failed_frame_fixture", |b| {
            b.write_color(
                acacia_render::FRAME_TARGET_GRAPH_OUTPUT,
                acacia_gpu::TextureFormat::Rgba8UnormSrgb,
            );
        });
        graph.add_pass("unused_fixture_pass", |b| {
            b.write_color(
                "unused_fixture_output",
                acacia_gpu::TextureFormat::Rgba8UnormSrgb,
            );
        });
    }
}

#[test]
fn capture_and_target_rendering_report_graph_errors_and_recover() {
    let Some(gpu) = crate::viewport_world::shared_test_gpu() else {
        return;
    };
    let mut renderer = ViewportRenderer::new_with_gpu(16, 16, gpu);
    let camera = renderer.app.world.spawn();
    renderer
        .app
        .world
        .add_component(camera, Camera3D::default());
    renderer
        .app
        .world
        .add_component(camera, GlobalTransform3D::default());
    let id = AssetId::new();
    if renderer
        .app
        .world
        .get_resource::<acacia_render::CameraRenderers>()
        .is_none()
    {
        renderer
            .app
            .add_resource(acacia_render::CameraRenderers::default());
    }
    for graph_failure in [false, true] {
        let mut pipeline = acacia_render::RenderPipeline::new();
        pipeline.add_feature(Box::new(FailedRenderFeature { graph_failure }));
        renderer
            .app
            .world
            .resource_mut::<acacia_render::CameraRenderers>()
            .insert(id, pipeline);
        renderer
            .app
            .world
            .get_component_mut::<Camera3D>(camera)
            .unwrap()
            .renderer = acacia_render::Renderer3DId(id);
        let expected = if graph_failure {
            "unused_fixture"
        } else {
            "missing_fixture_input"
        };
        let error = renderer
            .capture_frame(
                ViewportSurfaceKind::RuntimeGameView,
                acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
            )
            .expect_err("capture must report a graph failure instead of cached pixels");
        assert!(
            error.contains(expected),
            "capture must report a graph failure: {error}"
        );
        assert!(!renderer.has_pending_readback());
        let error = renderer
            .render_to_target(
                ViewportSurfaceKind::RuntimeGameView,
                renderer.target.clone(),
            )
            .expect_err("target rendering must report a graph failure");
        assert!(error.contains(expected), "{error}");
        renderer
            .app
            .world
            .get_component_mut::<Camera3D>(camera)
            .unwrap()
            .renderer = Default::default();
        let pixels = renderer
            .capture_frame(
                ViewportSurfaceKind::RuntimeGameView,
                acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
            )
            .expect("the next valid frame must recover without poisoning the renderer");
        assert_eq!(pixels.len(), 16 * 16 * 4);
    }
}
