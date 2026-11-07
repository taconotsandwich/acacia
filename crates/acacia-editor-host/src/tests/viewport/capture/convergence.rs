use super::*;
use acacia_post::{TemporalAaConfig, TemporalAaFeature};
use acacia_render::{RenderPipeline, ViewHistoryStore};

#[test]
fn capture_finishes_the_temporal_frames_its_view_requests() {
    let Some(gpu) = crate::viewport_world::shared_test_gpu() else {
        return;
    };
    let mut renderer = ViewportRenderer::new_with_gpu(16, 16, gpu);
    assert!(
        renderer
            .app
            .world
            .resource_mut::<RenderPipeline>()
            .remove_feature("acacia::temporal_aa")
    );
    acacia_render::config::insert_feature_in_canonical_order(
        renderer.app.world.resource_mut::<RenderPipeline>(),
        Box::new(TemporalAaFeature::with_config(TemporalAaConfig {
            current_frame_weight: 0.25,
            ..Default::default()
        })),
    );
    let pixels = renderer
        .capture_frame(
            ViewportSurfaceKind::EditorWorld,
            crate::render_coordinator::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();
    assert_eq!(pixels.len(), 16 * 16 * 4);
    assert!(
        !renderer
            .app
            .world
            .resource::<ViewHistoryStore>()
            .needs_more_frames(),
        "a capture must not stop on the first unresolved temporal frame"
    );
}

fn aa_config(mode: Option<i64>) -> acacia_render::config::PipelineConfig {
    use acacia_binary::{Table, Value};
    acacia_render::config::PipelineConfig {
        asset_type: Some("AcaciaRendererAsset3D".into()),
        rendering_path: None,
        isometric_angle: None,
        features: mode
            .into_iter()
            .map(|mode| {
                let mut settings = Table::new();
                settings.insert("mode".into(), Value::Integer(mode));
                acacia_render::FeatureConfig {
                    id: "acacia::anti_aliasing".into(),
                    enabled: true,
                    settings,
                }
            })
            .collect(),
    }
}

fn stable_frames(renderer: &ViewportRenderer) -> u64 {
    let store = renderer.app.world.resource::<ViewHistoryStore>();
    store
        .states()
        .find(|(key, _)| key.camera == Some(renderer.camera))
        .unwrap()
        .1
        .get::<acacia_render::RenderConvergence>()
        .unwrap()
        .stable_frames()
}

#[test]
fn default_3d_temporal_aa_yields_to_an_authored_aa_choice() {
    let Some(gpu) = crate::viewport_world::shared_test_gpu() else {
        return;
    };
    for mode in [None, Some(0), Some(1)] {
        let mut renderer = ViewportRenderer::new_with_gpu(16, 16, gpu.clone());
        renderer.apply_authored_renderer(&aa_config(mode)).unwrap();
        renderer
            .capture_frame(
                ViewportSurfaceKind::EditorWorld,
                crate::render_coordinator::TEST_CAPTURE_TIMEOUT,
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
    let Some(gpu) = crate::viewport_world::shared_test_gpu() else {
        return;
    };
    let mut renderer = ViewportRenderer::new_with_gpu(16, 16, gpu);
    for mode in [0, 1] {
        renderer
            .apply_authored_renderer(&aa_config(Some(mode)))
            .unwrap();
        renderer
            .capture_frame(
                ViewportSurfaceKind::EditorWorld,
                crate::render_coordinator::TEST_CAPTURE_TIMEOUT,
            )
            .unwrap();
        assert_eq!(stable_frames(&renderer), 0);
        renderer.apply_authored_renderer(&aa_config(None)).unwrap();
        renderer
            .capture_frame(
                ViewportSurfaceKind::EditorWorld,
                crate::render_coordinator::TEST_CAPTURE_TIMEOUT,
            )
            .unwrap();
        assert!(
            stable_frames(&renderer) >= 7,
            "returning to default restarts temporal accumulation"
        );
        assert!(
            renderer
                .app
                .world
                .resource::<RenderPipeline>()
                .feature_info()
                .iter()
                .find(|feature| feature.id == "acacia::anti_aliasing")
                .is_some_and(|feature| !feature.enabled)
        );
    }
}

#[cfg(feature = "editor-package-acacia-environment3d")]
#[test]
fn moving_cloud_capture_finishes_history_while_interactive_animation_stays_live() {
    let Some(gpu) = crate::viewport_world::shared_test_gpu() else {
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
