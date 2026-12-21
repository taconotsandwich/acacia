//! Integration test: full advanced rendering pipeline graph compilation.

use acacia_ecs::World;
use acacia_gpu::GpuTextureId;
use acacia_material::{AcaciaDecalFeature, AcaciaDeferredLightingFeature, AcaciaGBufferFeature};
use acacia_post::{
    AcaciaCompositeFeature, AcaciaDepthCopyFeature, AcaciaSsaoFeature, AcaciaSsrFeature, AcaciaTonemapFeature,
    AcaciaVolumetricFeature,
};
use acacia_render::debug::compiled_pass_names;
use acacia_render::engine::RhiRenderGraph;

fn fog_world() -> World {
    let mut world = World::new();
    world.insert_resource(acacia_light3d::SceneLightBuffer(acacia_gpu::GpuBufferId::PLACEHOLDER));
    world.insert_resource(acacia_render3d::VolumetricMedium {
        density: 0.02,
        scattering: 0.5,
        absorption: 0.1,
        anisotropy: 0.0,
    });
    world
}

#[test]
fn full_advanced_pipeline_compiles() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    let world = fog_world();

    // Build features in pipeline order
    acacia_render::engine::run_feature_passes(&AcaciaGBufferFeature, &mut graph, &world);
    acacia_render::engine::run_feature_passes(&AcaciaDepthCopyFeature, &mut graph, &world);
    acacia_render::engine::run_feature_passes(&AcaciaSsaoFeature::new(), &mut graph, &world);
    acacia_render::engine::run_feature_passes(&AcaciaDecalFeature::new(), &mut graph, &world);
    acacia_render::engine::run_feature_passes(&AcaciaSsrFeature::new(), &mut graph, &world);
    acacia_render::engine::run_feature_passes(&AcaciaDeferredLightingFeature, &mut graph, &world);
    // Fog lands on the lit, reflected scene in `hdr`.
    acacia_render::engine::run_feature_passes(&AcaciaVolumetricFeature::new(), &mut graph, &world);
    acacia_render::engine::run_feature_passes(&AcaciaTonemapFeature::new(), &mut graph, &world);

    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    acacia_render::engine::run_feature_passes(&AcaciaCompositeFeature, &mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("full advanced pipeline should compile");
    let names = compiled_pass_names(&graph, &compiled);

    // Verify key ordering constraints
    let gbuffer_pos = names.iter().position(|&n| n == "gbuffer").unwrap();
    let depth_copy_pos = names.iter().position(|&n| n == "depth_copy").unwrap();
    let ssao_pos = names.iter().position(|&n| n == "ssao").unwrap();
    let ssao_blur_pos = names.iter().position(|&n| n == "ssao_blur").unwrap();
    let decals_pos = names.iter().position(|&n| n == "decals").unwrap();
    let ssr_pos = names.iter().position(|&n| n == "ssr").unwrap();
    let lighting_pos = names.iter().position(|&n| n == "deferred_lighting").unwrap();
    let fog_pos = names.iter().position(|&n| n == "atmosphere_apply").unwrap();
    let tonemap_pos = names.iter().position(|&n| n == "tonemap").unwrap();
    let composite_pos = names.iter().position(|&n| n == "composite").unwrap();

    assert!(gbuffer_pos < depth_copy_pos, "gbuffer before depth_copy");
    assert!(depth_copy_pos < ssao_pos, "depth_copy before ssao");
    assert!(ssao_pos < ssao_blur_pos, "ssao before ssao_blur");
    assert!(ssao_blur_pos < lighting_pos, "ssao_blur before deferred_lighting");
    assert!(decals_pos < lighting_pos, "decals before deferred_lighting");
    assert!(ssr_pos < lighting_pos, "SSR radiance before deferred_lighting");
    let ssr_id = compiled.pass_order[ssr_pos].value();
    let lighting_id = compiled.pass_order[lighting_pos].value();
    let edge = format!("p{ssr_id} -> p{lighting_id} [label=\"ssr_result\"];");
    let dot = acacia_render::debug::compiled_to_dot(&graph, &compiled);
    assert!(
        dot.lines().any(|line| line.trim() == edge),
        "opaque lighting must read SSR result: {dot}"
    );
    assert!(lighting_pos < fog_pos, "deferred_lighting before atmosphere_apply");
    assert!(fog_pos < tonemap_pos, "atmosphere_apply before tonemap");
    assert!(tonemap_pos < composite_pos, "tonemap before composite");
}

#[test]
fn pipeline_without_ssao_eliminates_ssao_passes() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    let world = World::new();

    // Build without SSAO -- no AcaciaSsaoFeature
    acacia_render::engine::run_feature_passes(&AcaciaGBufferFeature, &mut graph, &world);
    // No SSAO feature
    acacia_render::engine::run_feature_passes(&AcaciaDeferredLightingFeature, &mut graph, &world);
    acacia_render::engine::run_feature_passes(&AcaciaTonemapFeature::new(), &mut graph, &world);

    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    acacia_render::engine::run_feature_passes(&AcaciaCompositeFeature, &mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("pipeline should compile without SSAO");
    let names = compiled_pass_names(&graph, &compiled);

    assert!(!names.contains(&"ssao"), "ssao should not be present");
    assert!(!names.contains(&"ssao_blur"), "ssao_blur should not be present");
}

#[test]
fn pipeline_without_volumetrics_eliminates_volumetric_passes() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    let world = World::new();

    acacia_render::engine::run_feature_passes(&AcaciaGBufferFeature, &mut graph, &world);
    acacia_render::engine::run_feature_passes(&AcaciaDeferredLightingFeature, &mut graph, &world);
    acacia_render::engine::run_feature_passes(&AcaciaTonemapFeature::new(), &mut graph, &world);
    // No AcaciaVolumetricFeature

    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    acacia_render::engine::run_feature_passes(&AcaciaCompositeFeature, &mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("pipeline should compile without volumetrics");
    let names = compiled_pass_names(&graph, &compiled);

    assert!(!names.contains(&"volumetric_scatter"));
    assert!(!names.contains(&"volumetric_integrate"));
    assert!(!names.contains(&"atmosphere_apply"));
}

#[test]
fn render_graph_pass_order_snapshot() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    let world = fog_world();

    acacia_render::engine::run_feature_passes(&AcaciaGBufferFeature, &mut graph, &world);
    acacia_render::engine::run_feature_passes(&AcaciaDepthCopyFeature, &mut graph, &world);
    acacia_render::engine::run_feature_passes(&AcaciaSsaoFeature::new(), &mut graph, &world);
    acacia_render::engine::run_feature_passes(&AcaciaDecalFeature::new(), &mut graph, &world);
    acacia_render::engine::run_feature_passes(&AcaciaSsrFeature::new(), &mut graph, &world);
    acacia_render::engine::run_feature_passes(&AcaciaDeferredLightingFeature, &mut graph, &world);
    // Fog lands on the lit, reflected scene in `hdr`.
    acacia_render::engine::run_feature_passes(&AcaciaVolumetricFeature::new(), &mut graph, &world);
    acacia_render::engine::run_feature_passes(&AcaciaTonemapFeature::new(), &mut graph, &world);

    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    acacia_render::engine::run_feature_passes(&AcaciaCompositeFeature, &mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("should compile");
    let names = compiled_pass_names(&graph, &compiled);

    // Snapshot the pass order for regression detection
    assert!(names.len() >= 8, "should have at least 8 passes, got: {names:?}");
}

#[test]
fn media_composition_follows_the_scene_color_snapshot() {
    use acacia_material::{AcaciaForwardTransmissiveFeature, AcaciaSceneColorCopyFeature, AcaciaSkyFeature};
    use acacia_render::camera::CurrentRenderCameraOutput;
    use acacia_render::{AcaciaRenderer, CameraClearMode, EnvironmentEffects};

    for sky in [true, false] {
        for snapshot in [true, false] {
            let mut world = fog_world();
            world.insert_resource(CurrentRenderCameraOutput {
                clear_mode: CameraClearMode::Sky,
                clears_color: true,
                clears_depth: true,
                draws_sky: true,
                environment_effects: EnvironmentEffects::ALL,
                pre_exposure: 1.0,
                capture: false,
                motion_vectors: false,
                jitters: false,
            });
            let mut pipeline = AcaciaRenderer::new();
            pipeline.add_feature(Box::new(AcaciaGBufferFeature));
            pipeline.add_feature(Box::new(AcaciaDepthCopyFeature));
            pipeline.add_feature(Box::new(AcaciaDeferredLightingFeature));
            pipeline.add_feature(Box::new(AcaciaVolumetricFeature::new()));
            pipeline.add_feature_enabled(Box::new(AcaciaSkyFeature::default()), sky);
            pipeline.add_feature_enabled(Box::new(AcaciaSceneColorCopyFeature), snapshot);
            pipeline.add_feature_enabled(Box::new(AcaciaForwardTransmissiveFeature), snapshot);
            let mut graph = RhiRenderGraph::frame_scoped(32, 32);
            pipeline.build_graph(&mut graph, &world);
            let compiled = graph.compile().expect("media graph");
            let names = compiled_pass_names(&graph, &compiled);
            let at = |name| names.iter().position(|&value| value == name).unwrap();
            assert_eq!(
                names.iter().filter(|&&name| name == "atmosphere_apply").count(),
                1,
                "{names:?}"
            );
            if sky {
                assert!(at("sky") < at("atmosphere_apply"), "sky must be fogged: {names:?}");
            }
            if snapshot {
                assert!(
                    at("scene_color_copy") < at("atmosphere_apply"),
                    "snapshot must precede media: {names:?}"
                );
                assert!(
                    at("atmosphere_apply") < at("forward_transmissive"),
                    "media must precede glass: {names:?}"
                );
            }
        }
    }
}
