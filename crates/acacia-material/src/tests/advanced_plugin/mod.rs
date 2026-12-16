use super::*;
use crate::{AcaciaDeferredLightingFeature, AcaciaGBufferFeature};
use acacia_post::{AcaciaCompositeFeature, AcaciaTonemapFeature};

fn base_pipeline() -> AcaciaRenderPipeline {
    let mut pipeline = AcaciaRenderPipeline::new();
    pipeline.add_feature(Box::new(AcaciaGBufferFeature));
    pipeline.add_feature(Box::new(AcaciaDeferredLightingFeature));
    pipeline.add_feature(Box::new(AcaciaTonemapFeature::new()));
    pipeline.add_feature(Box::new(AcaciaCompositeFeature));
    pipeline
}

#[test]
fn empty_config_adds_no_features() {
    let mut app = App::new();
    app.add_plugin(AdvancedRenderingPlugin::new());

    let pipeline = app.world.resource::<AcaciaRenderPipeline>();
    assert_eq!(pipeline.feature_count(), 0);
}

#[test]
fn enabling_ssao_adds_depth_copy_and_ssao() {
    let mut app = App::new();
    app.add_plugin(AdvancedRenderingPlugin::with_config(AdvancedRenderingConfig {
        ssao: Some(SsaoConfig::default()),
        ..Default::default()
    }));

    let pipeline = app.world.resource::<AcaciaRenderPipeline>();
    assert_eq!(pipeline.feature_count(), 2);
    assert!(app.world.get_resource::<SsaoConfig>().is_some());
}

#[test]
fn enabling_decals_alone_adds_depth_copy() {
    let mut app = App::new();
    app.add_plugin(AdvancedRenderingPlugin::with_config(AdvancedRenderingConfig {
        decals: true,
        ..Default::default()
    }));

    let pipeline = app.world.resource::<AcaciaRenderPipeline>();
    assert_eq!(pipeline.feature_count(), 2);
}

#[test]
fn all_features_enabled_registers_full_set() {
    let mut app = App::new();
    app.add_resource(base_pipeline());
    app.add_plugin(AdvancedRenderingPlugin::with_config(AdvancedRenderingConfig {
        ssao: Some(SsaoConfig::default()),
        ssr: Some(SsrConfig::default()),
        decals: true,
        ..Default::default()
    }));

    // Four base features plus depth_copy, ssao, decals, and SSR.
    let pipeline = app.world.resource::<AcaciaRenderPipeline>();
    assert_eq!(pipeline.feature_count(), 8);

    let ids: Vec<&str> = pipeline.feature_info().into_iter().map(|info| info.id).collect();
    assert_eq!(
        ids,
        vec![
            "acacia::gbuffer",
            "acacia::depth_copy",
            "acacia::decal",
            "acacia::ssao",
            "acacia::ssr",
            "acacia::deferred_lighting",
            "acacia::tonemap",
            "acacia::composite",
        ]
    );
    assert!(pipeline.validate().is_ok());
}
