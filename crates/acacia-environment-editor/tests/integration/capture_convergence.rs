use std::time::Duration;

use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_render::AcaciaRenderer;
use acacia_rendering_editor::viewport::ViewportRenderer;

#[test]
fn moving_cloud_capture_finishes_history_while_interactive_animation_stays_live() {
    crate::initialize_editor_registry();
    let Some(gpu) = acacia_rendering_editor::viewport_world::shared_test_gpu() else {
        return;
    };
    let mut renderer = ViewportRenderer::new_with_gpu(64, 32, gpu);
    let mut pipeline = renderer.app.world.resource_mut::<AcaciaRenderer>();
    assert!(pipeline.remove_feature("acacia::sky"));
    pipeline.add_feature(Box::new(acacia_material::AcaciaSkyFeature {
        clouds_quality: acacia_material::CloudQuality::High,
        ..Default::default()
    }));
    let clouds = renderer.app.world.spawn();
    renderer.app.world.insert(
        clouds,
        acacia_environment::VolumetricClouds::default()
            .with_bottom_altitude(-1000.0)
            .unwrap()
            .with_thickness(2000.0)
            .unwrap()
            .with_coverage(1.0)
            .unwrap()
            .with_cloud_type(0.5)
            .unwrap()
            .with_extinction(0.001)
            .unwrap()
            .with_scattering_albedo(0.0)
            .unwrap()
            .with_wind([2.0, 0.0].into())
            .unwrap()
            .with_casts_shadows(false),
    );
    renderer
        .render_to_target(ViewportSurfaceKind::EditorWorld, renderer.target.clone())
        .unwrap();
    assert!(renderer.needs_more_convergence_frames());
    let before = renderer.app.world.resource::<acacia_app::Time>().elapsed_time();
    let timeout = Duration::from_secs(30);
    let started = std::time::Instant::now();
    let pixels = renderer
        .capture_frame(ViewportSurfaceKind::EditorWorld, timeout)
        .unwrap();
    assert!(started.elapsed() < timeout);
    assert_eq!(pixels.len(), 64 * 32 * 4);
    let after = renderer.app.world.resource::<acacia_app::Time>().elapsed_time();
    assert!(after > before, "capture must not freeze physical cloud time");
    assert!(!renderer.needs_more_convergence_frames());
    assert!(renderer.needs_more_frames(), "interactive wind must stay live");
    assert!(!acacia_render::camera_is_converged(
        &renderer.app.world,
        renderer.camera
    ));
    let history = renderer.app.world.resource::<acacia_render::CurrentViewHistory>();
    for field in [
        "cloud_history_surface",
        "cloud_history_background",
        "cloud_history_depth",
        "cloud_history_metadata",
    ] {
        assert!(history.texture(field).is_some(), "actual cloud history missing {field}");
    }
    eprintln!(
        "moving-cloud capture time={before}->{after}, frame={}, finite=0, interactive=1",
        history.frame_index()
    );
}
