use acacia_editor_test_support::world_view::test_world;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::test_support::display_and_camera::authored_camera3d;
use uuid::Uuid;

/// The editor view renders from its own camera, so a world loaded for it
/// keeps every authored camera's enable state: the Game View camera status
/// and the screen camera preview read that state.
#[test]
fn editor_world_keeps_the_authored_camera3d_enable_state() {
    crate::initialize_editor_registry();
    let enabled = Uuid::new_v4();
    let disabled = Uuid::new_v4();
    let mut r = ViewportRenderer::new(1280, 720);
    r.set_world(&test_world(vec![
        authored_camera3d(enabled, 3, true),
        authored_camera3d(disabled, 9, false),
    ]))
    .unwrap();
    let enabled = r.app.world.lookup_by_id(enabled).unwrap();

    assert_eq!(r.active_camera3d(), Some(enabled));
    let status = r.runtime_camera_status();
    assert!(status.contains("Camera3D | priority 3"), "{status}");
    assert_eq!(
        r.screen_camera_authoring_preview_rect()
            .map(|(entity, _)| entity),
        Some(enabled)
    );
}
