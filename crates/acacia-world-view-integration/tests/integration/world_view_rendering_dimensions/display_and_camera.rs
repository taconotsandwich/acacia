use acacia_rendering_editor::viewport::ViewportRenderer;

#[test]
fn runtime_camera_status_ignores_cameras_inactive_in_the_hierarchy() {
    crate::initialize_editor_registry();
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
