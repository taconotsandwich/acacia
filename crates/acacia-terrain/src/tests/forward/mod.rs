use acacia_ecs::World;
use acacia_render::engine::RhiRenderGraph;

use super::*;

#[test]
fn terrain_forward_keeps_shared_shadow_and_cluster_inputs_live() {
    use acacia_rhi::BufferUsages;

    let world = World::new();
    let mut graph = RhiRenderGraph::new(64, 64);
    graph.add_pass("scene", |builder| {
        builder.write_color("hdr", TextureFormat::Rgba16Float);
        builder.write_depth("depth", TextureFormat::Depth32Float);
    });
    graph.add_compute_pass("clusters", |builder| {
        for name in ["light_cluster_params", "light_clusters", "light_cluster_indices"] {
            builder.write_buffer(name, BufferUsages::STORAGE, 64);
        }
    });
    for name in [
        "shadow_atlas",
        "shadow_cascades",
        "shadow_point_cubes",
        "shadow_spot_array",
    ] {
        graph.add_pass(name, |builder| {
            builder.write_depth(name, TextureFormat::Depth32Float);
        });
    }
    acacia_render::engine::run_feature_passes(&AcaciaTerrainForwardFeature, &mut graph, &world);
    graph.set_output("hdr");
    let compiled = graph
        .compile()
        .expect("terrain reads the actual shared lighting graph inputs");
    let names = acacia_render::debug::compiled_pass_names(&graph, &compiled);
    assert_eq!(names.len(), 7);
    let terrain = names.iter().position(|name| *name == "terrain_forward").unwrap();
    for producer in [
        "scene",
        "clusters",
        "shadow_atlas",
        "shadow_cascades",
        "shadow_point_cubes",
        "shadow_spot_array",
    ] {
        assert!(names.iter().position(|name| *name == producer).unwrap() < terrain);
    }

    let mut deferred = RhiRenderGraph::new(64, 64);
    deferred.import_texture("albedo", acacia_gpu::GpuTextureId::PLACEHOLDER);
    deferred.import_texture("hdr", acacia_gpu::GpuTextureId::PLACEHOLDER);
    acacia_render::engine::run_feature_passes(&AcaciaTerrainForwardFeature, &mut deferred, &world);
    assert_eq!(deferred.pass_count(), 0, "deferred terrain remains in the G-buffer");
}
