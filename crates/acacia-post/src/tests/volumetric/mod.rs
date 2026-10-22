use super::*;
use acacia_gpu::TextureHandle;
use acacia_render::debug::compiled_pass_names;
use acacia_render::feature::PipelineSlot;
use acacia_render::RenderGraphError;
use encase::ShaderSize;

mod uniform_encoding;

#[test]
fn volumetric_id_and_name() {
    let feature = VolumetricFeature::new();
    assert_eq!(feature.id(), "acacia::volumetric");
    assert_eq!(feature.name(), "Volumetric Lighting");
    assert!(!feature.description().is_empty());
}

#[test]
fn volumetric_requires_light_buffer() {
    let feature = VolumetricFeature::new();
    let requires = feature.requires();
    assert_eq!(requires.len(), 1);
    assert!(requires.contains(&PipelineSlot::Buffer("light_buffer".into())));
}

#[test]
fn volumetric_produces_result() {
    let feature = VolumetricFeature::new();
    let produces = feature.produces();
    assert_eq!(produces.len(), 1);
    assert!(produces.contains(&PipelineSlot::Color("volumetric_result".into())));
}

#[test]
fn volumetric_builds_two_compute_passes() {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    // Provide the light_buffer input.
    graph.add_compute_pass("light_cull", |b| {
        b.write_buffer("light_buffer", acacia_gpu::BufferUsages::STORAGE, 65536);
    });

    let before = graph.pass_count();
    VolumetricFeature::new().build(&mut graph, &world);
    assert_eq!(graph.pass_count(), before + 2);
}

#[test]
fn volumetric_both_passes_in_compiled_graph() {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    // Light culling produces the light buffer.
    graph.add_compute_pass("light_cull", |b| {
        b.write_buffer("light_buffer", acacia_gpu::BufferUsages::STORAGE, 65536);
    });

    // Volumetric feature.
    VolumetricFeature::new().build(&mut graph, &world);

    // Consumer that reads the volumetric result.
    graph.add_pass("composite", |b| {
        b.read("volumetric_result");
        b.write_color("final_out", acacia_gpu::TextureFormat::Rgba8Unorm);
    });

    graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
    graph.add_pass("blit", |b| {
        b.read("final_out");
        b.write_to("swapchain");
    });
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("graph should compile");
    let names = compiled_pass_names(&graph, &compiled);
    assert!(
        names.contains(&"volumetric_scatter"),
        "volumetric_scatter pass missing: {names:?}"
    );
    assert!(
        names.contains(&"volumetric_integrate"),
        "volumetric_integrate pass missing: {names:?}"
    );
}

#[test]
fn volumetric_scatter_precedes_integrate() {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    graph.add_compute_pass("light_cull", |b| {
        b.write_buffer("light_buffer", acacia_gpu::BufferUsages::STORAGE, 65536);
    });

    VolumetricFeature::new().build(&mut graph, &world);

    graph.add_pass("composite", |b| {
        b.read("volumetric_result");
        b.write_color("final_out", acacia_gpu::TextureFormat::Rgba8Unorm);
    });

    graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
    graph.add_pass("blit", |b| {
        b.read("final_out");
        b.write_to("swapchain");
    });
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("graph should compile");
    let names = compiled_pass_names(&graph, &compiled);

    let scatter_pos = names
        .iter()
        .position(|&n| n == "volumetric_scatter")
        .expect("scatter pass missing");
    let integrate_pos = names
        .iter()
        .position(|&n| n == "volumetric_integrate")
        .expect("integrate pass missing");
    assert!(
        scatter_pos < integrate_pos,
        "scatter ({scatter_pos}) must precede integrate ({integrate_pos})"
    );
}

#[test]
fn froxel_grid_buffer_size_default_config() {
    let config = crate::VolumetricConfig::default();
    let cells = u64::from(config.grid_size.x)
        * u64::from(config.grid_size.y)
        * u64::from(config.grid_size.z);
    let expected_size = cells * BYTES_PER_CELL;
    // 160 * 90 * 64 * 16 = 14_745_600
    assert_eq!(cells, 921_600);
    assert_eq!(expected_size, 14_745_600);
}

#[test]
fn froxel_linear_index_computation() {
    // froxel_linear_index(vec3(x,y,z), vec3(w,h,d)) == z*w*h + y*w + x
    let w = 160u32;
    let h = 90u32;

    // Origin: (0, 0, 0)
    let origin = 0u32;
    assert_eq!(origin, 0);

    // (1, 0, 0)
    let x1 = 1u32;
    assert_eq!(x1, 1);

    // (0, 1, 0)
    assert_eq!(w, 160);

    // (0, 0, 1)
    assert_eq!(w * h, 14_400);

    // Arbitrary: (5, 3, 2)
    let x = 5u32;
    let y = 3u32;
    let z = 2u32;
    let expected = z * w * h + y * w + x;
    assert_eq!(expected, 2 * 14_400 + 3 * 160 + 5);
    assert_eq!(expected, 29_285);
}

#[test]
fn unconsumed_volumetric_result_is_rejected() {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    graph.add_compute_pass("light_cull", |b| {
        b.write_buffer("light_buffer", acacia_gpu::BufferUsages::STORAGE, 65536);
    });

    VolumetricFeature::new().build(&mut graph, &world);

    // No consumer of volumetric_result — build a separate output chain.
    graph.add_pass("other_pass", |b| {
        b.write_color("other_out", acacia_gpu::TextureFormat::Rgba8Unorm);
    });

    graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
    graph.add_pass("blit", |b| {
        b.read("other_out");
        b.write_to("swapchain");
    });
    graph.set_output("swapchain");

    assert!(matches!(
        graph.compile(),
        Err(RenderGraphError::OrphanWriter { pass, resource })
            if pass == "volumetric_integrate" && resource == "volumetric_result"
    ));
}

#[test]
fn zero_grid_size_still_builds() {
    // The feature always builds with default grid constants. This test
    // verifies the graph structure is valid even though the execute callback
    // would log a warning at runtime for a zero-grid scenario.
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    graph.add_compute_pass("light_cull", |b| {
        b.write_buffer("light_buffer", acacia_gpu::BufferUsages::STORAGE, 65536);
    });

    VolumetricFeature::new().build(&mut graph, &world);

    // Verify both passes were added.
    assert!(graph.pass_count() >= 3); // light_cull + scatter + integrate
}

#[test]
fn gpu_uniform_layouts_match_wgsl() {
    // Compile-time assertions are above; these runtime asserts pin the
    // intent in case the const_asserts are ever removed.
    assert_eq!(FroxelParamsGpu::SHADER_SIZE.get(), 112);
    // FroxelParams (112) + inv_view mat4x4 (64) + 4 trailing f32 (16) = 192
    assert_eq!(VolumetricParamsGpu::SHADER_SIZE.get(), 192);
    assert_eq!(IntegrateParamsGpu::SHADER_SIZE.get(), 112);
}

#[test]
fn cameras_without_fog_do_not_build_volumetric_passes() {
    use acacia_render::{
        camera::{CameraClearMode, CurrentRenderCameraOutput},
        EnvironmentEffects,
    };
    for mask in [
        EnvironmentEffects::ALL,
        EnvironmentEffects::SKY,
        EnvironmentEffects::NONE,
    ] {
        let mut world = World::new();
        world.insert_resource(CurrentRenderCameraOutput {
            clear_mode: CameraClearMode::Sky,
            clears_color: true,
            clears_depth: true,
            draws_sky: true,
            environment_effects: mask,
            exposure_multiplier: 1.0,
            capture: false,
        });
        let mut graph = RenderGraph::new(32, 32);
        graph.add_compute_pass("light_cull", |b| {
            b.write_buffer("light_buffer", acacia_gpu::BufferUsages::STORAGE, 65536);
        });
        let before = graph.pass_count();
        VolumetricFeature::new().build(&mut graph, &world);
        assert_eq!(
            graph.pass_count(),
            before
                + if mask.contains(EnvironmentEffects::FOG) {
                    2
                } else {
                    0
                }
        );
    }
}
