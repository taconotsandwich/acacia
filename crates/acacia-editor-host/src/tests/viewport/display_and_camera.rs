use super::*;

#[test]
fn resize_display_syncs_runtime_window_and_sprite_sizes() {
    let mut r = ViewportRenderer::new(320, 180);

    r.resize_display(1280, 720, 2.0);

    assert_eq!(r.width(), 1280);
    assert_eq!(r.height(), 720);
    assert_eq!(r.scale_factor(), 2.0);
    assert_eq!(
        *r.app.world.resource::<acacia_render2d::ScreenSize>(),
        acacia_render2d::ScreenSize {
            width: 1280,
            height: 720,
        }
    );
    {
        let window = r.app.world.resource::<WindowState>();
        assert_eq!(window.width, 1280);
        assert_eq!(window.height, 720);
        assert_eq!(window.scale_factor, 2.0);
        assert!(window.resized);
        let windows = r.app.world.resource::<Windows>();
        let primary = windows
            .primary()
            .expect("primary window state should exist");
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
fn contain_rgba_nearest_pillarboxes_wide_targets() {
    let source = vec![1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255];
    let resized = contain_rgba_nearest(&source, 2, 2, 4, 2).expect("valid source");
    assert_eq!(
        resized,
        vec![
            0, 0, 0, 255, 1, 2, 3, 255, 4, 5, 6, 255, 0, 0, 0, 255, 0, 0, 0, 255, 7, 8, 9, 255, 10,
            11, 12, 255, 0, 0, 0, 255,
        ]
    );
}

#[test]
fn contain_rgba_nearest_letterboxes_tall_targets() {
    let source = vec![1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255];
    let resized = contain_rgba_nearest(&source, 2, 2, 2, 4).expect("valid source");
    assert_eq!(
        resized,
        vec![
            0, 0, 0, 255, 0, 0, 0, 255, 1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255,
            0, 0, 0, 255, 0, 0, 0, 255,
        ]
    );
}

#[test]
fn runtime_camera_status_reports_active_camera2d_transform_and_output() {
    let mut r = ViewportRenderer::new(1280, 720);
    let entity = r.app.world.spawn();
    r.app.world.add_component(
        entity,
        acacia_render2d::Camera2D {
            zoom: 2.0,
            priority: 7,
            ..Default::default()
        },
    );
    r.app.world.add_component(
        entity,
        GlobalTransform2D {
            position: Vec2::new(12.5, -3.25),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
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
    let mut r = ViewportRenderer::new(1280, 720);
    let entity = r.app.world.spawn();
    r.app.world.add_component(
        entity,
        acacia_render2d::Camera2D {
            zoom: 2.0,
            priority: 7,
            ..Default::default()
        },
    );
    r.app.world.add_component(
        entity,
        GlobalTransform2D {
            position: Vec2::new(2.0, 3.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );

    r.configure_editor_camera_2d();
    let first = *r
        .app
        .world
        .get_component::<acacia_render2d::Camera2D>(r.editor_camera_2d)
        .expect("editor camera should exist");
    let first_transform = *r
        .app
        .world
        .get_component::<GlobalTransform2D>(r.editor_camera_2d)
        .expect("editor camera transform should exist");

    r.resize(1280, 1440);
    r.configure_editor_camera_2d();
    let resized = *r
        .app
        .world
        .get_component::<acacia_render2d::Camera2D>(r.editor_camera_2d)
        .expect("editor camera should exist after resize");
    let resized_transform = *r
        .app
        .world
        .get_component::<GlobalTransform2D>(r.editor_camera_2d)
        .expect("editor camera transform should exist after resize");

    assert_eq!(first_transform.position, Vec2::new(2.0, 3.0));
    assert_eq!(resized_transform.position, first_transform.position);
    assert!(r
        .app
        .world
        .is_component_enabled::<acacia_render2d::Camera2D>(r.editor_camera_2d));
    assert!((first.zoom - 2.0).abs() < 1.0e-4);
    assert!((resized.zoom - 4.0).abs() < 1.0e-4);

    let status = r.runtime_camera_status();
    assert!(status.contains("Camera2D"));
    assert!(status.contains("priority 7"));
    assert!(status.contains("zoom 2.00"));
}

#[test]
fn disabled_runtime_camera2d_still_keeps_viewport_2d() {
    let mut r = ViewportRenderer::new(1280, 720);
    let entity = r.app.world.spawn();
    r.app.world.add_component(
        entity,
        acacia_render2d::Camera2D {
            zoom: 2.0,
            priority: 7,
            ..Default::default()
        },
    );
    r.app
        .world
        .add_component(entity, GlobalTransform2D::identity());

    r.app
        .world
        .set_component_enabled::<acacia_render2d::Camera2D>(entity, false);
    r.configure_editor_camera_2d();

    assert!(
        r.app
            .world
            .is_component_enabled::<acacia_render2d::Camera2D>(r.editor_camera_2d),
        "Viewport should use its editor 2D camera even when the authored Camera2D is disabled"
    );
    assert!(
        r.runtime_camera_status()
            .contains("No enabled runtime camera"),
        "disabled Camera2D should only affect Game View runtime camera selection"
    );
}

#[test]
fn runtime_camera_status_ignores_cameras_inactive_in_the_hierarchy() {
    let mut r = ViewportRenderer::new(1280, 720);
    let camera2d = r.app.world.spawn();
    r.app.world.add_component(
        camera2d,
        acacia_render2d::Camera2D {
            priority: 7,
            ..Default::default()
        },
    );
    let camera3d = r.app.world.spawn();
    r.app.world.add_component(
        camera3d,
        acacia_render3d::Camera3D {
            priority: 7,
            ..Default::default()
        },
    );
    r.app.world.set_active(camera2d, false);
    r.app.world.set_active(camera3d, false);

    let status = r.runtime_camera_status();

    assert!(
        status.contains("No enabled runtime camera"),
        "inactive cameras are not what the runtime draws: {status}"
    );
    assert!(status.contains("Camera2D 1"), "{status}");
    assert!(status.contains("Camera3D 1"), "{status}");
}

/// INVARIANT (finding E18): a pure-3D scene with zero authored `Camera2D`
/// nodes must report zero, never one. The renderer always spawns its own
/// hidden `editor_camera_2d` helper (used for 2D viewport navigation
/// regardless of the authored scene's dimension); the Game View header's
/// camera census must exclude it, the same way it already excludes the
/// editor's 3D camera from `Camera3D` counts.
#[test]
fn runtime_camera_status_excludes_editor_camera_2d_from_camera2d_count() {
    let r = ViewportRenderer::new(1280, 720);

    let status = r.runtime_camera_status();

    assert!(
        status.contains("Camera2D 0"),
        "the editor's own hidden 2D navigation camera must not count toward \
         the authored Camera2D census: {status}"
    );
}

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn viewport_renderer_enables_screen_camera_authoring_preview() {
    let r = ViewportRenderer::new(1280, 720);

    assert!(r
        .app
        .world
        .get_resource::<acacia_ui_paint::UiScreenCameraAuthoringPreview>()
        .is_some());
}

#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-ui"
))]
#[test]
fn viewport_renderer_screen_camera_preview_uses_explicit_target_size() {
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

#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-ui"
))]
#[test]
fn screen_space_overlay_guide_uses_active_camera_preview_rect() {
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

    let canvas = screen_space_canvas(Handle::<acacia_ui::CompiledUiDocument>::new(AssetId::new()));
    assert_eq!(
        r.screen_canvas_authoring_rect(&canvas),
        r.screen_camera_authoring_preview_rect()
            .map(|(_, rect)| rect)
    );
    assert_ne!(
        r.screen_canvas_authoring_rect(&canvas),
        r.viewport_authoring_frame_rect()
    );
}

fn authored_camera3d(id: Uuid, priority: i64, enabled: bool) -> NodeData {
    let mut camera = acacia_binary::Table::new();
    camera.insert("Priority".into(), acacia_binary::Value::Integer(priority));
    acacia_node::set_component_table_enabled(&mut camera, enabled);
    let mut node = node_3d(id, [0.0, 0.0, 0.0]);
    node.components
        .insert("Camera3D".into(), acacia_binary::Value::Table(camera));
    node
}

/// The editor view renders from its own camera, so a world loaded for it
/// keeps every authored camera's enable state: the Game View camera status
/// and the screen camera preview read that state.
#[test]
fn editor_world_keeps_the_authored_camera3d_enable_state() {
    let enabled = Uuid::new_v4();
    let disabled = Uuid::new_v4();
    let mut r = ViewportRenderer::new(1280, 720);
    r.set_world(&test_world(vec![
        authored_camera3d(enabled, 3, true),
        authored_camera3d(disabled, 9, false),
    ]))
    .unwrap();
    let enabled = r.app.world.lookup_by_id(enabled).unwrap();

    assert_eq!(r.active_camera3d().map(|(entity, _)| entity), Some(enabled));
    let status = r.runtime_camera_status();
    assert!(status.contains("Camera3D | priority 3"), "{status}");
    #[cfg(feature = "editor-package-acacia-ui")]
    assert_eq!(
        r.screen_camera_authoring_preview_rect()
            .map(|(entity, _)| entity),
        Some(enabled)
    );
}

#[test]
fn editor_2d_view_follows_the_editor_camera_enable() {
    let mut r = ViewportRenderer::new(1280, 720);
    r.app
        .world
        .set_component_enabled::<acacia_render2d::Camera2D>(r.editor_camera_2d, true);
    assert!(r.editor_2d_view_active());

    r.disable_editor_camera_2d();

    assert!(!r.editor_2d_view_active());
}
