use acacia_core::Vector2;
use acacia_ecs::WorldTransform2D;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_window::WindowState;
use acacia_window::Windows;

#[test]
fn resize_display_syncs_runtime_window_and_sprite_sizes() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(320, 180);

    r.resize_display(1280, 720, 2.0);

    assert_eq!(r.width(), 1280);
    assert_eq!(r.height(), 720);
    assert_eq!(r.scale_factor(), 2.0);
    assert_eq!(
        *r.app.world.resource::<acacia_render2d::ScreenSize>(),
        acacia_render2d::ScreenSize::new(1280, 720)
    );
    {
        let window = r.app.world.resource::<WindowState>();
        assert_eq!(window.width, 1280);
        assert_eq!(window.height, 720);
        assert_eq!(window.scale_factor, 2.0);
        assert!(window.resized);
        let windows = r.app.world.resource::<Windows>();
        let primary = windows.primary().expect("primary window state should exist");
        assert_eq!(primary.width, 1280);
        assert_eq!(primary.height, 720);
        assert_eq!(primary.scale_factor, 2.0);
    }

    r.resize_display(1280, 720, 2.0);

    assert!(!r.app.world.resource::<WindowState>().resized);
    assert!(
        !r.app
            .world
            .resource::<Windows>()
            .primary()
            .expect("primary window state should exist")
            .resized
    );
}

#[test]
fn runtime_camera_status_reports_active_camera2d_transform_and_output() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(1280, 720);
    let entity = r.app.world.spawn();
    r.app.world.add_component(
        entity,
        acacia_render2d::Camera2D::default()
            .with_zoom(2.0)
            .expect("valid zoom")
            .with_priority(7),
    );
    r.app.world.add_component(
        entity,
        acacia_ecs::Transform2D::identity()
            .with_local_position(Vector2::new(12.5, -3.25))
            .with_local_rotation(0.0)
            .with_local_scale(Vector2::ONE)
            .to_world(),
    );

    let status = r.runtime_camera_status();

    assert!(status.contains("Camera2D"));
    assert!(status.contains("pos (12.50, -3.25)"));
    assert!(status.contains("priority 7"));
    assert!(status.contains("zoom 2.00"));
    assert!(status.contains("output 1280x720 (1.78:1)"));
}

#[test]
fn editor_camera2d_preserves_world_height_across_resize() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(1280, 720);
    let entity = r.app.world.spawn();
    r.app.world.add_component(
        entity,
        acacia_render2d::Camera2D::default()
            .with_zoom(2.0)
            .expect("valid zoom")
            .with_priority(7),
    );
    r.app.world.add_component(
        entity,
        acacia_ecs::Transform2D::identity()
            .with_local_position(Vector2::new(2.0, 3.0))
            .with_local_rotation(0.0)
            .with_local_scale(Vector2::ONE)
            .to_world(),
    );

    r.configure_editor_camera_2d();
    let editor = r.editor_camera_2d().expect("editor camera should exist");
    let first = *r
        .app
        .world
        .get_component::<acacia_render2d::Camera2D>(editor)
        .expect("editor camera should exist");
    let first_transform = *r
        .app
        .world
        .get_component::<WorldTransform2D>(editor)
        .expect("editor camera transform should exist");

    r.resize(1280, 1440);
    r.configure_editor_camera_2d();
    let resized = *r
        .app
        .world
        .get_component::<acacia_render2d::Camera2D>(editor)
        .expect("editor camera should exist after resize");
    let resized_transform = *r
        .app
        .world
        .get_component::<WorldTransform2D>(editor)
        .expect("editor camera transform should exist after resize");

    assert_eq!(first_transform.position(), Vector2::new(2.0, 3.0));
    assert_eq!(resized_transform.position(), first_transform.position());
    assert!(r.editor_2d_view_active());
    assert!((first.zoom() - 2.0).abs() < 1.0e-4);
    assert!((resized.zoom() - 4.0).abs() < 1.0e-4);

    let status = r.runtime_camera_status();
    assert!(status.contains("Camera2D"));
    assert!(status.contains("priority 7"));
    assert!(status.contains("zoom 2.00"));
}

#[test]
fn disabled_runtime_camera2d_still_keeps_viewport_2d() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(1280, 720);
    let entity = r.app.world.spawn();
    r.app.world.add_component(
        entity,
        acacia_render2d::Camera2D::default()
            .with_zoom(2.0)
            .expect("valid zoom")
            .with_priority(7),
    );
    r.app.world.add_component(entity, WorldTransform2D::identity());

    r.app
        .world
        .set_component_enabled::<acacia_render2d::Camera2D>(entity, false);
    r.configure_editor_camera_2d();

    assert!(
        r.editor_2d_view_active(),
        "Viewport should use its editor 2D camera even when the authored Camera2D is disabled"
    );
    assert!(
        r.runtime_camera_status().contains("No enabled runtime camera"),
        "disabled Camera2D should only affect Game View runtime camera selection"
    );
}

/// INVARIANT (finding E18): a pure-3D scene with zero authored `Camera2D`
/// nodes must report zero, never one. The renderer always spawns its own
/// hidden `editor_camera_2d` helper (used for 2D viewport navigation
/// regardless of the authored scene's dimension); the Game View header's
/// camera census must exclude it, the same way it already excludes the
/// editor's 3D camera from `Camera3D` counts.
#[test]
fn runtime_camera_status_excludes_editor_camera_2d_from_camera2d_count() {
    crate::initialize_editor_registry();
    let r = ViewportRenderer::new(1280, 720);

    let status = r.runtime_camera_status();

    assert!(
        status.contains("Camera2D 0"),
        "the editor's own hidden 2D navigation camera must not count toward \
         the authored Camera2D census: {status}"
    );
}

#[test]
fn editor_2d_view_follows_the_editor_camera_enable() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(1280, 720);
    let editor = r.editor_camera_2d().expect("editor camera should exist");
    r.app
        .world
        .set_component_enabled::<acacia_render2d::Camera2D>(editor, true);
    assert!(r.editor_2d_view_active());

    r.disable_editor_camera_2d();

    assert!(!r.editor_2d_view_active());
}
