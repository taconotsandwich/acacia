//! Failure-mode test: a zero-sized froxel grid.
//!
//! > Provide a froxel grid size of `(0, 0, 0)` (misconfiguration) and assert
//! > that the volumetric compute pass is skipped entirely with a logged
//! > warning rather than a GPU dispatch of zero threads.
//!
//! `AcaciaVolumetricFeature::build` logs a warning and declares no pass when any
//! grid axis is zero, so nothing is dispatched and the frame around it still
//! compiles, without fog.

use acacia_ecs::World;
use acacia_gpu::GpuTextureId;
use acacia_post::{AcaciaVolumetricFeature, VolumetricConfig};
use acacia_render::debug::compiled_pass_names;
use acacia_render::engine::RhiRenderGraph;
use acacia_rhi::{BufferUsages, TextureFormat};
use glam::UVec3;

/// A lit scene: the lights, then a pass that lights `hdr` and writes `depth`.
fn lit_scene() -> RhiRenderGraph {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.add_compute_pass("light_cull", |b| {
        b.write_buffer("light_buffer", BufferUsages::STORAGE, 65_536);
    });
    graph.add_pass("lighting", |b| {
        b.read_buffer("light_buffer");
        b.write_color("hdr", TextureFormat::Rgba16Float);
        b.write_depth("depth", TextureFormat::Depth32Float);
    });
    graph
}

fn volumetrics(grid_size: UVec3) -> AcaciaVolumetricFeature {
    AcaciaVolumetricFeature::with_config(VolumetricConfig {
        grid_size,
        ..Default::default()
    })
}

#[test]
fn zero_grid_volumetric_feature_declares_no_pass() {
    for grid_size in [
        UVec3::ZERO,
        UVec3::new(0, 90, 64),
        UVec3::new(160, 0, 64),
        UVec3::new(160, 90, 0),
    ] {
        let mut graph = lit_scene();
        let before = graph.pass_count();
        acacia_render::engine::run_feature_passes(&volumetrics(grid_size), &mut graph, &fog_world());
        assert_eq!(graph.pass_count(), before, "grid {grid_size}");
    }
}

#[test]
fn zero_grid_frame_compiles_without_fog() {
    let mut graph = lit_scene();
    acacia_render::engine::run_feature_passes(&volumetrics(UVec3::ZERO), &mut graph, &fog_world());
    graph.add_pass("tonemap", |b| {
        b.read("hdr");
        b.write_color("final_out", TextureFormat::Rgba8Unorm);
    });
    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    graph.add_pass("blit", |b| {
        b.read("final_out");
        b.write_to("swapchain");
    });
    graph.set_output("swapchain");

    let compiled = graph
        .compile()
        .expect("a frame with a zero-grid volumetric feature must compile");
    let names = compiled_pass_names(&graph, &compiled);
    assert!(!names.iter().any(|name| name.starts_with("volumetric")), "{names:?}");
}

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
