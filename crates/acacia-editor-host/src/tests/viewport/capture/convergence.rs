use super::*;
use acacia_post::{TemporalAaConfig, TemporalAaFeature};
use acacia_render::{RenderPipeline, ViewHistoryStore};

#[test]
fn capture_finishes_the_temporal_frames_its_view_requests() {
    let Some(gpu) = crate::viewport_world::shared_test_gpu() else {
        return;
    };
    let mut renderer = ViewportRenderer::new_with_gpu(16, 16, gpu);
    assert!(renderer
        .app
        .world
        .resource_mut::<RenderPipeline>()
        .remove_feature("acacia::temporal_aa"));
    acacia_render::config::insert_feature_in_canonical_order(
        renderer.app.world.resource_mut::<RenderPipeline>(),
        Box::new(TemporalAaFeature::with_config(TemporalAaConfig {
            current_frame_weight: 0.25,
            ..Default::default()
        })),
    );
    let pixels = renderer
        .capture_frame(ViewportSurfaceKind::EditorWorld, Duration::from_secs(30))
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
    let frames = store
        .states()
        .find(|(key, _)| key.camera == Some(renderer.camera))
        .unwrap()
        .1
        .get::<acacia_render::RenderConvergence>()
        .unwrap()
        .stable_frames();
    frames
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
            .capture_frame(ViewportSurfaceKind::EditorWorld, Duration::from_secs(30))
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
            .capture_frame(ViewportSurfaceKind::EditorWorld, Duration::from_secs(30))
            .unwrap();
        assert_eq!(stable_frames(&renderer), 0);
        renderer.apply_authored_renderer(&aa_config(None)).unwrap();
        renderer
            .capture_frame(ViewportSurfaceKind::EditorWorld, Duration::from_secs(30))
            .unwrap();
        assert!(
            stable_frames(&renderer) >= 7,
            "returning to default restarts temporal accumulation"
        );
        assert!(renderer
            .app
            .world
            .resource::<RenderPipeline>()
            .feature_info()
            .iter()
            .find(|feature| feature.id == "acacia::anti_aliasing")
            .is_some_and(|feature| !feature.enabled));
    }
}
