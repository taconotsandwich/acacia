use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_editor_host::viewport_contract::ViewportViewMode;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::test_support::terrain2d::publish_green_profile;
use acacia_rendering_editor::viewport::test_support::terrain2d::terrain_world;

#[test]
fn viewport_world_draws_a_terrain2d() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    let profile = publish_green_profile(project.path());
    let gpu = acacia_rendering_editor::viewport_world::shared_test_gpu()
        .expect("GPU owner requires an adapter");
    let mut renderer = ViewportRenderer::new_with_gpu(64, 64, gpu);
    acacia_editor_host::viewport_startup::configure_viewport_project_assets(
        &mut renderer,
        project.path(),
    )
    .unwrap();
    renderer.set_world(&terrain_world(profile)).unwrap();
    renderer.set_view_mode(ViewportViewMode::D2);
    assert!(renderer.has_2d_editor_surface());

    let pixels = renderer
        .capture_frame(
            ViewportSurfaceKind::EditorWorld,
            acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();
    let pixel = pixels.as_chunks::<4>().0[24 * 64 + 40];
    assert!(
        pixel[1] > 200 && pixel[0] < 60 && pixel[2] < 60,
        "the imported Terrain2D fill should be green: {pixel:?}"
    );
    assert_eq!(renderer.viewport_asset_status().shape_profiles, 1);
    assert_eq!(renderer.viewport_asset_status().missing, 0);
}
