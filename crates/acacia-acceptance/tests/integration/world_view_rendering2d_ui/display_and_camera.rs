use acacia_core::AssetId;
use acacia_ecs::GlobalTransform2D;
use acacia_editor_test_support::ui_fixtures::screen_space_canvas;
use acacia_loader::Handle;
use acacia_rendering_editor::viewport::ViewportRenderer;

#[test]
fn viewport_renderer_enables_screen_camera_authoring_preview() {
    crate::initialize_editor_registry();
    let r = ViewportRenderer::new(1280, 720);

    assert!(
        r.app
            .world
            .get_resource::<acacia_ui_paint::UiScreenCameraAuthoringPreview>()
            .is_some()
    );
}

#[cfg(feature = "acacia-rendering2d")]
#[test]
fn viewport_renderer_screen_camera_preview_uses_explicit_target_size() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(1280, 720);
    let camera = r.app.world.spawn();
    r.app.world.add_component(
        camera,
        acacia_render2d::Camera2D {
            priority: 7,
            ..Default::default()
        },
    );
    r.app
        .world
        .add_component(camera, GlobalTransform2D::identity());

    assert!(r.set_screen_camera_preview_target(960, 448, 1.0));
    assert!(!r.set_screen_camera_preview_target(960, 448, 1.0));
    assert!(r.set_screen_camera_preview_target(1280, 720, 1.0));
    assert!(r.set_screen_camera_preview_target(960, 448, 1.0));
    r.configure_editor_camera_2d();
    r.update_screen_camera_authoring_preview();

    let preview = r
        .app
        .world
        .get_resource::<acacia_ui_paint::UiScreenCameraAuthoringPreview>()
        .expect("preview resource should exist");
    let target = preview
        .target_for(Some(camera))
        .expect("camera target should be published");
    assert_eq!(target.target_size, [960, 448]);
    assert_eq!(target.target_scale_factor, 1.0);
    assert_eq!(target.rect[0], 160);
    assert!((target.rect[1] - 136).abs() <= 1);
    assert_eq!(target.rect[2], 960);
    assert!((target.rect[3] - 448).abs() <= 1);
    assert_ne!(target.rect, [0, 0, 1280, 720]);
}

#[cfg(feature = "acacia-rendering2d")]
#[test]
fn screen_space_overlay_guide_uses_active_camera_preview_rect() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(1280, 720);
    let camera = r.app.world.spawn();
    r.app.world.add_component(
        camera,
        acacia_render2d::Camera2D {
            priority: 7,
            ..Default::default()
        },
    );
    r.app
        .world
        .add_component(camera, GlobalTransform2D::identity());

    assert!(r.set_screen_camera_preview_target(960, 448, 1.0));
    r.configure_editor_camera_2d();

    let canvas = screen_space_canvas(Handle::<acacia_ui_core::CompiledUiDocument>::new(
        AssetId::new(),
    ));
    let entity = r.app.world.spawn();
    r.app.world.add_component(entity, canvas);
    let guides = r.screen_guide_rectangles();
    assert_eq!(guides.len(), 1, "one screen canvas draws one screen guide");
    let rect = Some(guides[0]);
    assert_eq!(
        rect,
        r.screen_camera_authoring_preview_rect()
            .map(|(_, rect)| rect)
    );
    assert_ne!(rect, r.viewport_authoring_frame_rect());
}
