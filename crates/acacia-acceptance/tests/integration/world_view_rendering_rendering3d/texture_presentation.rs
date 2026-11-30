use acacia_ecs::GlobalTransform3D;
use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_render::CameraClearMode;
use acacia_render3d::Camera3D;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::test_support::texture_presentation::presented;
use acacia_rendering_editor::viewport::test_support::texture_presentation::read_back;

#[test]
fn the_presented_texture_shows_the_pixels_a_capture_reads() {
    crate::initialize_editor_registry();
    let Some(gpu) = acacia_rendering_editor::viewport_world::shared_test_gpu() else {
        return;
    };
    for surface in [
        ViewportSurfaceKind::EditorWorld,
        ViewportSurfaceKind::RuntimeGameView,
    ] {
        let mut renderer = ViewportRenderer::new_with_gpu(64, 48, gpu.clone());
        // These paths render separate frames of a static pixel fixture.
        assert!(
            renderer
                .app
                .world
                .resource_mut::<acacia_render::RenderPipeline>()
                .remove_feature("acacia::temporal_aa")
        );
        if surface == ViewportSurfaceKind::RuntimeGameView {
            let camera = renderer.app.world.spawn();
            renderer.app.world.add_component(
                camera,
                Camera3D {
                    clear_mode: CameraClearMode::SolidColor,
                    clear_color: [1.0, 0.0, 0.0, 1.0],
                    ..Default::default()
                },
            );
            renderer
                .app
                .world
                .add_component(camera, GlobalTransform3D::default());
        }
        renderer
            .capture_frame(
                surface,
                acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
            )
            .expect("a first capture warms the renderer up");

        let published = presented(&mut renderer, surface);
        let frames = renderer
            .published_frames()
            .consumer()
            .expect("the renderer published its frames");
        let (frame, shown) = read_back(&gpu, &frames);
        assert_eq!((frame.width, frame.height), (64, 48));
        assert_eq!(frame.device, gpu.id());
        let captured = renderer
            .capture_frame(
                surface,
                acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
            )
            .expect("capture the same frame");

        assert!(
            published.overlay.is_none(),
            "{surface:?} draws no overlay here, so a capture shows the texture alone"
        );
        let differing = shown.iter().zip(&captured).filter(|(a, b)| a != b).count();
        assert_eq!(
            (shown.len(), differing),
            (captured.len(), 0),
            "{surface:?}: the presented texture is not the frame a capture reads"
        );
    }
}

#[test]
fn presented_frames_are_never_read_back() {
    crate::initialize_editor_registry();
    const FRAMES: u64 = 8;
    let Some(gpu) = acacia_rendering_editor::viewport_world::shared_test_gpu() else {
        return;
    };
    let mut renderer = ViewportRenderer::new_with_gpu(64, 48, gpu);
    let before = renderer.last_frame.clone();

    for _ in 0..FRAMES {
        presented(&mut renderer, ViewportSurfaceKind::EditorWorld);
    }
    let frame = renderer
        .published_frames()
        .consumer()
        .and_then(|frames| frames.latest())
        .expect("the last presented frame is the latest");

    assert_eq!(frame.generation, FRAMES, "every frame was published");
    assert!(
        !renderer.has_pending_readback(),
        "presenting started a readback"
    );
    assert_eq!(
        renderer.completed_readbacks, 0,
        "presenting read frames back"
    );
    assert!(
        renderer.last_frame == before,
        "presenting replaced the captured pixels"
    );
}
