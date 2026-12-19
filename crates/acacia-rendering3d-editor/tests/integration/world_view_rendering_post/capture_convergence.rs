use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_post::AcaciaTemporalAntiAliasingFeature;
use acacia_post::TemporalAntiAliasingConfig;
use acacia_render::AcaciaRenderer;
use acacia_render::ViewHistoryStore;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::test_support::capture::convergence::aa_config;
use acacia_rendering_editor::viewport::test_support::capture::convergence::stable_frames;

#[test]
fn capture_finishes_the_temporal_frames_its_view_requests() {
    crate::initialize_editor_registry();
    let Some(gpu) = acacia_rendering_editor::viewport_world::shared_test_gpu() else {
        return;
    };
    let mut renderer = ViewportRenderer::new_with_gpu(16, 16, gpu);
    assert!(
        renderer
            .app
            .world
            .resource_mut::<AcaciaRenderer>()
            .remove_feature("acacia::temporal_anti_aliasing")
    );
    renderer
        .app
        .world
        .resource_mut::<AcaciaRenderer>()
        .add_feature(Box::new(AcaciaTemporalAntiAliasingFeature::with_config(
            TemporalAntiAliasingConfig {
                current_frame_weight: 0.25,
                ..Default::default()
            },
        )));
    let pixels = renderer
        .capture_frame(
            ViewportSurfaceKind::EditorWorld,
            acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();
    assert_eq!(pixels.len(), 16 * 16 * 4);
    assert!(
        !renderer.app.world.resource::<ViewHistoryStore>().needs_more_frames(),
        "a capture must not stop on the first unresolved temporal frame"
    );
}

#[test]
fn default_3d_temporal_aa_yields_to_an_authored_aa_choice() {
    crate::initialize_editor_registry();
    let Some(gpu) = acacia_rendering_editor::viewport_world::shared_test_gpu() else {
        return;
    };
    for mode in [None, Some(0), Some(1)] {
        let mut renderer = ViewportRenderer::new_with_gpu(16, 16, gpu.clone());
        renderer.apply_authored_renderer(&aa_config(mode)).unwrap();
        renderer
            .capture_frame(
                ViewportSurfaceKind::EditorWorld,
                acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
            )
            .unwrap();
        if mode.is_none() {
            assert!(
                stable_frames(&renderer) >= 7,
                "the default 3D view accumulates temporal samples"
            );
        } else {
            assert_eq!(
                stable_frames(&renderer),
                0,
                "explicit None or FXAA leaves no temporal work"
            );
        }
    }
}

#[test]
fn a_reused_renderer_restores_default_temporal_aa_after_none_or_fxaa() {
    crate::initialize_editor_registry();
    let Some(gpu) = acacia_rendering_editor::viewport_world::shared_test_gpu() else {
        return;
    };
    let features = |renderer: &ViewportRenderer| {
        renderer
            .app
            .world
            .resource::<AcaciaRenderer>()
            .feature_info()
            .into_iter()
            .map(|feature| (feature.id, feature.enabled))
            .collect::<Vec<_>>()
    };
    let mut fresh = ViewportRenderer::new_with_gpu(16, 16, gpu.clone());
    fresh.apply_authored_renderer(&aa_config(None)).unwrap();
    fresh
        .capture_frame(
            ViewportSurfaceKind::EditorWorld,
            acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();
    let mut renderer = ViewportRenderer::new_with_gpu(16, 16, gpu);
    for mode in [0, 1] {
        renderer.apply_authored_renderer(&aa_config(Some(mode))).unwrap();
        renderer
            .capture_frame(
                ViewportSurfaceKind::EditorWorld,
                acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
            )
            .unwrap();
        assert_eq!(stable_frames(&renderer), 0);
        renderer.apply_authored_renderer(&aa_config(None)).unwrap();
        renderer
            .capture_frame(
                ViewportSurfaceKind::EditorWorld,
                acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
            )
            .unwrap();
        assert!(
            stable_frames(&renderer) >= 7,
            "returning to default restarts temporal accumulation"
        );
        assert_eq!(
            features(&renderer),
            features(&fresh),
            "returning to default draws with the features of a renderer that never left it"
        );
    }
}
