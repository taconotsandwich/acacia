use super::*;

use acacia_render::ViewHistoryStore;

pub fn aa_config(mode: Option<i64>) -> acacia_render::config::PipelineConfig {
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

pub fn stable_frames(renderer: &ViewportRenderer) -> u64 {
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
