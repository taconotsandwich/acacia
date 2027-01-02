use acacia_core::AssetId;
use acacia_ecs::WorldTransform3D;
use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_render::CameraClearMode;
use acacia_render3d::Camera3D;
use acacia_rendering_editor::viewport::ViewportRenderer;

#[test]
fn explicit_capture_drains_the_previous_frame_before_reading_current_pixels() {
    crate::initialize_editor_registry();
    let mut renderer = ViewportRenderer::new(64, 64);
    assert!(renderer.gpu_ready(), "current-frame capture requires a GPU adapter");
    let camera = renderer.app.world.spawn();
    renderer.app.world.add_component(
        camera,
        Camera3D::default()
            .with_clear_mode(CameraClearMode::SolidColor)
            .with_clear_color(acacia_core::Color::new(1.0, 0.0, 0.0, 1.0)),
    );
    renderer.app.world.add_component(camera, WorldTransform3D::default());
    renderer.render_runtime();
    assert!(renderer.has_pending_readback());
    renderer
        .app
        .world
        .get_component_mut::<Camera3D>(camera)
        .unwrap()
        .set_clear_color(acacia_core::Color::new(0.0, 1.0, 0.0, 1.0));
    let green = renderer
        .capture_frame(
            ViewportSurfaceKind::RuntimeGameView,
            acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();
    assert_eq!(green.len(), 64 * 64 * 4);
    assert!(
        green.as_chunks::<4>().0.iter().all(|pixel| pixel[1] > pixel[0]),
        "capture must not return the pending red frame"
    );
    assert!(!renderer.has_pending_readback());
    assert_eq!(renderer.completed_readbacks, 2);
    renderer
        .app
        .world
        .get_component_mut::<Camera3D>(camera)
        .unwrap()
        .set_clear_color(acacia_core::Color::new(0.0, 0.0, 1.0, 1.0));
    let blue = renderer
        .capture_frame(
            ViewportSurfaceKind::RuntimeGameView,
            acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();
    assert!(blue.as_chunks::<4>().0.iter().all(|pixel| pixel[2] > pixel[1]));
    assert_eq!(renderer.completed_readbacks, 3);
}

/// The editor frame renders from the editor camera alone. A world camera
/// that outranks it, including one that appears after the world loaded,
/// stays out of the editor frame.
#[test]
fn editor_frame_renders_only_the_editor_camera() {
    crate::initialize_editor_registry();
    let Some(gpu) = acacia_rendering_editor::viewport_world::shared_test_gpu() else {
        return;
    };
    let mut renderer = ViewportRenderer::new_with_gpu(64, 64, gpu);
    let camera = renderer.app.world.spawn();
    renderer.app.world.add_component(
        camera,
        Camera3D::default()
            .with_priority(2000)
            .with_clear_mode(CameraClearMode::SolidColor)
            .with_clear_color(acacia_core::Color::new(1.0, 0.0, 0.0, 1.0)),
    );
    renderer.app.world.add_component(camera, WorldTransform3D::default());

    let pixels = renderer
        .capture_frame(
            ViewportSurfaceKind::EditorWorld,
            acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();

    assert!(
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| !(pixel[0] > 200 && pixel[1] < 50 && pixel[2] < 50)),
        "the world camera must not draw into the editor frame"
    );
}

/// The canvas behind the world is its theme token taken as linear light, like
/// the colors of the grid that fades into it, and shown through the view's
/// tone map.
#[test]
fn the_canvas_has_the_color_the_grid_fades_into() {
    crate::initialize_editor_registry();
    let Some(gpu) = acacia_rendering_editor::viewport_world::shared_test_gpu() else {
        return;
    };
    let mut renderer = ViewportRenderer::new_with_gpu(64, 64, gpu);
    let pixels = renderer
        .capture_frame(
            ViewportSurfaceKind::EditorWorld,
            acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();
    assert_eq!(pixels[..3], [75, 78, 96]);
}

struct FailedRenderFeature {
    graph_failure: bool,
}
impl acacia_render::AcaciaRenderFeature for FailedRenderFeature {
    fn id(&self) -> &'static str {
        "fixture::failed_render"
    }
    fn name(&self) -> &str {
        "Failed render fixture"
    }
    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, _world| {
            graph.add_pass("failed_frame_fixture", |b| {
                b.write_color(
                    acacia_render::FRAME_TARGET_GRAPH_OUTPUT,
                    acacia_rhi::TextureFormat::Rgba8UnormSrgb,
                );
            });
            graph.add_pass("unused_fixture_pass", |b| {
                b.write_color("unused_fixture_output", acacia_rhi::TextureFormat::Rgba8UnormSrgb);
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for FailedRenderFeature {
    fn requires(&self) -> Vec<acacia_render::PipelineSlot> {
        if self.graph_failure {
            Vec::new()
        } else {
            vec![acacia_render::PipelineSlot::Color("missing_fixture_input".into())]
        }
    }
    fn produces(&self) -> Vec<acacia_render::PipelineSlot> {
        vec![acacia_render::PipelineSlot::Color(
            acacia_render::FRAME_TARGET_GRAPH_OUTPUT.into(),
        )]
    }
}

#[test]
fn capture_and_target_rendering_report_graph_errors_and_recover() {
    crate::initialize_editor_registry();
    let Some(gpu) = acacia_rendering_editor::viewport_world::shared_test_gpu() else {
        return;
    };
    let mut renderer = ViewportRenderer::new_with_gpu(16, 16, gpu);
    let camera = renderer.app.world.spawn();
    renderer.app.world.add_component(camera, Camera3D::default());
    renderer.app.world.add_component(camera, WorldTransform3D::default());
    let id = AssetId::new();
    renderer
        .apply_authored_renderer(&acacia_loader::RendererManifest::default())
        .unwrap();
    for graph_failure in [false, true] {
        let mut pipeline = acacia_render::AcaciaRenderer::new();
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
            .set_renderer(acacia_core::AssetRef::new(id));
        let assert_expected_error = |error: &acacia_rendering_editor::viewport::ViewportError, context: &str| {
            let acacia_rendering_editor::viewport::ViewportError::RenderFailed(
                acacia_render::FrameTargetError::Render(source),
            ) = error
            else {
                panic!("{context}: expected RenderFailed(Render(_)), got {error:?}");
            };
            if graph_failure {
                assert!(
                    matches!(
                        source.downcast_ref::<acacia_render::RenderGraphExecuteError>(),
                        Some(acacia_render::RenderGraphExecuteError::Graph(graph_error))
                            if matches!(
                                graph_error.as_ref(),
                                acacia_render::RenderGraphError::OrphanWriter { pass, resource }
                                    if pass == "unused_fixture_pass" && resource == "unused_fixture_output"
                            )
                    ),
                    "{context}: {error}"
                );
            } else {
                assert!(
                    error.to_string().contains("missing_fixture_input"),
                    "{context}: {error}"
                );
            }
        };
        let error = renderer
            .capture_frame(
                ViewportSurfaceKind::RuntimeGameView,
                acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
            )
            .expect_err("capture must report a graph failure instead of cached pixels");
        assert_expected_error(&error, "capture must report a graph failure");
        assert!(!renderer.has_pending_readback());
        let error = renderer
            .render_to_target(ViewportSurfaceKind::RuntimeGameView, renderer.target.clone())
            .expect_err("target rendering must report a graph failure");
        assert_expected_error(&error, "target rendering must report a graph failure");
        renderer
            .app
            .world
            .get_component_mut::<Camera3D>(camera)
            .unwrap()
            .set_renderer(acacia_core::AssetRef::nil());
        let pixels = renderer
            .capture_frame(
                ViewportSurfaceKind::RuntimeGameView,
                acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
            )
            .expect("the next valid frame must recover without poisoning the renderer");
        assert_eq!(pixels.len(), 16 * 16 * 4);
    }
}

#[test]
fn gpu_target_rendering_does_not_start_cpu_readback() {
    crate::initialize_editor_registry();
    let Some(gpu) = acacia_rendering_editor::viewport_world::shared_test_gpu() else {
        return;
    };
    let mut renderer = ViewportRenderer::new_with_gpu(32, 16, gpu);
    let first = renderer.target.clone();
    renderer
        .render_to_target(ViewportSurfaceKind::RuntimeGameView, first.clone())
        .unwrap();
    assert_eq!((first.width, first.height), (32, 16));
    assert!(!renderer.has_pending_readback());
    assert_eq!(renderer.completed_readbacks, 0);

    renderer.resize(64, 32);
    let resized = renderer.target.clone();
    renderer
        .render_to_target(ViewportSurfaceKind::RuntimeGameView, resized.clone())
        .unwrap();
    assert_eq!((resized.width, resized.height), (64, 32));
    assert_ne!(resized.texture, first.texture);
    assert!(!renderer.has_pending_readback());
    assert_eq!(renderer.completed_readbacks, 0);

    let pixels = renderer
        .capture_frame(
            ViewportSurfaceKind::RuntimeGameView,
            acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();
    assert_eq!(pixels.len(), 64 * 32 * 4);
    assert_eq!(renderer.completed_readbacks, 1);
}
