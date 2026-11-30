use std::time::Duration;

use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_render::RenderPipeline;
use acacia_rendering_editor::viewport::ViewportRenderer;

#[cfg(feature = "acacia-environment3d")]
#[test]
fn moving_cloud_capture_finishes_history_while_interactive_animation_stays_live() {
    crate::initialize_editor_registry();
    let Some(gpu) = acacia_rendering_editor::viewport_world::shared_test_gpu() else {
        return;
    };
    let mut renderer = ViewportRenderer::new_with_gpu(64, 32, gpu);
    let pipeline = renderer.app.world.resource_mut::<RenderPipeline>();
    let sky = pipeline.feature_index("acacia::sky").unwrap();
    assert!(pipeline.remove_feature("acacia::sky"));
    pipeline.insert_feature(
        sky,
        Box::new(acacia_material::SkyFeature {
            clouds_quality: acacia_material::CloudQuality::High,
            ..Default::default()
        }),
    );
    let clouds = renderer.app.world.spawn();
    renderer.app.world.insert(
        clouds,
        acacia_environment::VolumetricClouds {
            bottom_altitude: -1000.0,
            thickness: 2000.0,
            coverage: 1.0,
            cloud_type: 0.5,
            extinction: 0.001,
            scattering_albedo: 0.0,
            wind: glam::Vec2::new(2.0, 0.0),
            cast_shadows: false,
            ..Default::default()
        },
    );
    renderer
        .render_to_target(ViewportSurfaceKind::EditorWorld, renderer.target.clone())
        .unwrap();
    assert!(renderer.needs_more_convergence_frames());
    let before = renderer
        .app
        .world
        .resource::<acacia_app::Time>()
        .total_secs();
    let timeout = Duration::from_secs(30);
    let started = std::time::Instant::now();
    let pixels = renderer
        .capture_frame(ViewportSurfaceKind::EditorWorld, timeout)
        .unwrap();
    assert!(started.elapsed() < timeout);
    assert_eq!(pixels.len(), 64 * 32 * 4);
    let after = renderer
        .app
        .world
        .resource::<acacia_app::Time>()
        .total_secs();
    assert!(
        after > before,
        "capture must not freeze physical cloud time"
    );
    assert!(!renderer.needs_more_convergence_frames());
    assert!(
        renderer.needs_more_frames(),
        "interactive wind must stay live"
    );
    assert!(!acacia_render::camera_is_converged(
        &renderer.app.world,
        renderer.camera
    ));
    let history = renderer
        .app
        .world
        .resource::<acacia_render::CurrentViewHistory>();
    for field in [
        "cloud_history_surface",
        "cloud_history_background",
        "cloud_history_depth",
        "cloud_history_metadata",
    ] {
        assert!(
            history.texture(field).is_some(),
            "actual cloud history missing {field}"
        );
    }
    eprintln!(
        "moving-cloud capture time={before}->{after}, frame={}, finite=0, interactive=1",
        history.frame_index()
    );
}
