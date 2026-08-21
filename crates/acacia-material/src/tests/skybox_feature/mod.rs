use super::*;
use acacia_gpu::TextureHandle;
use acacia_render::debug::compiled_pass_names;

#[test]
fn skybox_feature_requires_hdr_and_depth() {
    let feature = SkyboxFeature;
    let requires = feature.requires();
    assert!(requires.contains(&PipelineSlot::Color("hdr".into())));
    assert!(requires.contains(&PipelineSlot::Depth("depth".into())));
}

#[test]
fn skybox_feature_produces_hdr() {
    let feature = SkyboxFeature;
    let produces = feature.produces();
    assert_eq!(produces.len(), 1);
    assert!(produces.contains(&PipelineSlot::Color("hdr".into())));
}

#[test]
fn skybox_feature_id_and_name() {
    let feature = SkyboxFeature;
    assert_eq!(feature.id(), "acacia::skybox");
    assert_eq!(feature.name(), "Skybox");
}

#[test]
fn pipeline_validates_with_skybox() {
    let mut pipeline = acacia_render::RenderPipeline::new();
    pipeline.add_feature(Box::new(crate::pbr_features::GBufferFeature));
    pipeline.add_feature(Box::new(crate::pbr_features::DeferredLightingFeature));
    pipeline.add_feature(Box::new(crate::features::OpaqueUnlitFeature));
    pipeline.add_feature(Box::new(SkyboxFeature));
    pipeline.add_feature(Box::new(acacia_post::TonemapFeature::new()));
    pipeline.add_feature(Box::new(acacia_post::CompositeFeature));
    assert!(pipeline.validate().is_ok());
}

#[test]
fn frame_graph_compiles_with_skybox() {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    crate::features::OpaqueUnlitFeature.build(&mut graph, &world);
    SkyboxFeature.build(&mut graph, &world);
    acacia_post::TonemapFeature::new().build(&mut graph, &world);

    graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
    acacia_post::CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("graph should compile with skybox");
    let names = compiled_pass_names(&graph, &compiled);
    assert_eq!(
        names,
        vec!["unlit_forward", "skybox", "tonemap", "composite"]
    );
}

#[test]
fn skybox_depth_test_keeps_geometry_in_front() {
    let state = skybox_depth_stencil(acacia_gpu::api::TextureFormat::Depth32Float);
    assert_eq!(
        state.depth_compare,
        Some(acacia_gpu::api::CompareFunction::LessEqual)
    );
    assert_eq!(state.depth_write_enabled, Some(false));
}

#[test]
fn skybox_params_layout() {
    assert_eq!(std::mem::size_of::<SkyboxParams>(), 16);
    assert_eq!(std::mem::align_of::<SkyboxParams>(), 4);
}

#[test]
fn skybox_pipeline_uses_supported_sample_count() {
    let settings = RenderTargetSettings {
        sample_count: 4,
        ..Default::default()
    };
    assert_eq!(skybox_multisample_state(&settings).count, 4);
}
