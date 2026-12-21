use acacia_gpu::GpuTextureId;
use acacia_render::AcaciaRenderer;
use acacia_render::debug::{compiled_pass_names, pass_names};
use acacia_render::engine::{NativeRenderFeature, RhiRenderGraph};
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot, RenderingPaths};
use acacia_rhi::{BufferUsages, TextureFormat};
use encase::ShaderSize;
use glam::UVec3;

use super::resources::BYTES_PER_CELL;
use super::uniforms::{FroxelParamsGpu, IntegrateParamsGpu, VolumetricParamsGpu};
use super::*;

mod uniform_encoding;

/// Inputs the feature reads, in the order a frame produces them.
#[derive(Clone, Copy)]
struct Inputs {
    lights: bool,
    hdr: bool,
    depth: bool,
}

const ALL_INPUTS: Inputs = Inputs {
    lights: true,
    hdr: true,
    depth: true,
};

fn scene_graph(inputs: Inputs) -> RhiRenderGraph {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    if inputs.lights {
        graph.add_compute_pass("light_cull", |b| {
            b.write_buffer("light_buffer", BufferUsages::STORAGE, 65536);
        });
    }
    if inputs.hdr || inputs.depth {
        graph.add_pass("lighting", |b| {
            if inputs.lights {
                b.read_buffer("light_buffer");
            }
            if inputs.hdr {
                b.write_color("hdr", TextureFormat::Rgba16Float);
            }
            if inputs.depth {
                b.write_depth("depth", TextureFormat::Depth32Float);
            }
        });
    }
    graph
}

fn finish(graph: &mut RhiRenderGraph) {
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
}

fn grid(x: u32, y: u32, z: u32) -> AcaciaVolumetricFeature {
    AcaciaVolumetricFeature::with_config(VolumetricConfig {
        grid_size: UVec3::new(x, y, z),
        ..VolumetricConfig::default()
    })
}

#[test]
fn volumetric_id_and_name() {
    let feature = AcaciaVolumetricFeature::new();
    assert_eq!(feature.id(), "acacia::volumetric");
    assert_eq!(feature.name(), "Volumetric Fog");
    assert!(!feature.description().is_empty());
}

#[test]
fn volumetric_reads_the_lights_and_the_lit_scene() {
    assert_eq!(
        AcaciaVolumetricFeature::new().requires(),
        vec![
            PipelineSlot::Buffer("light_buffer".into()),
            PipelineSlot::Color("hdr".into()),
            PipelineSlot::Depth("depth".into()),
        ]
    );
}

#[test]
fn volumetric_writes_its_fog_into_hdr() {
    assert_eq!(
        AcaciaVolumetricFeature::new().produces(),
        vec![PipelineSlot::Color("hdr".into())]
    );
}

#[test]
fn volumetric_runs_on_every_rendering_path() {
    assert_eq!(AcaciaVolumetricFeature::new().rendering_paths(), RenderingPaths::ALL);
}

#[test]
fn volumetric_fogs_hdr_after_lighting_and_before_tonemap() {
    let mut graph = scene_graph(ALL_INPUTS);
    acacia_render::engine::run_feature_passes(&AcaciaVolumetricFeature::new(), &mut graph, &fog_world());
    finish(&mut graph);

    let compiled = graph.compile().expect("graph should compile");
    let names = compiled_pass_names(&graph, &compiled);
    let at = |pass: &str| {
        names
            .iter()
            .position(|&name| name == pass)
            .unwrap_or_else(|| panic!("{pass} missing from {names:?}"))
    };
    assert!(at("volumetric_scatter") < at("volumetric_integrate"), "{names:?}");
    assert!(at("volumetric_integrate") < at("atmosphere_apply"), "{names:?}");
    assert!(at("lighting") < at("atmosphere_apply"), "{names:?}");
    assert!(at("atmosphere_apply") < at("tonemap"), "{names:?}");
}

#[test]
fn volumetric_builds_nothing_without_each_input() {
    for missing in 0..3 {
        let inputs = Inputs {
            lights: missing != 0,
            hdr: missing != 1,
            depth: missing != 2,
        };
        let mut graph = scene_graph(inputs);
        let before = graph.pass_count();
        let mut world = fog_world();
        if !inputs.lights {
            world.remove_resource::<acacia_light3d::SceneLightBuffer>();
        }
        acacia_render::engine::run_feature_passes(&AcaciaVolumetricFeature::new(), &mut graph, &world);
        assert_eq!(graph.pass_count(), before, "missing input {missing}");
    }
}

#[test]
fn volumetric_builds_nothing_for_an_empty_grid() {
    for feature in [grid(0, 90, 64), grid(160, 0, 64), grid(160, 90, 0)] {
        let mut graph = scene_graph(ALL_INPUTS);
        let before = graph.pass_count();
        acacia_render::engine::run_feature_passes(&feature, &mut graph, &fog_world());
        assert_eq!(graph.pass_count(), before);
    }
}

#[test]
fn froxel_grid_buffer_size_default_config() {
    let config = crate::VolumetricConfig::default();
    let cells = u64::from(config.grid_size.x) * u64::from(config.grid_size.y) * u64::from(config.grid_size.z);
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
    let (x, y, z) = (5u32, 3u32, 2u32);
    let expected = z * w * h + y * w + x;
    assert_eq!(expected, 2 * 14_400 + 3 * 160 + 5);
    assert_eq!(expected, 29_285);
}

#[test]
fn gpu_uniform_layouts_match_wgsl() {
    // Compile-time assertions are above; these runtime asserts pin the
    // intent in case the const_asserts are ever removed.
    assert_eq!(FroxelParamsGpu::SHADER_SIZE.get(), 112);
    // FroxelParams (112) + inv_view (64) + five scalars, rounded to 16 = 208
    assert_eq!(VolumetricParamsGpu::SHADER_SIZE.get(), 208);
    // FroxelParams (112) + pre_exposure and 3 pad f32 (16) = 128
    assert_eq!(IntegrateParamsGpu::SHADER_SIZE.get(), 128);
}

#[test]
fn cameras_without_fog_do_not_build_volumetric_passes() {
    use acacia_render::{
        EnvironmentEffects,
        camera::{CameraClearMode, CurrentRenderCameraOutput},
    };
    for mask in [
        EnvironmentEffects::ALL,
        EnvironmentEffects::SKY,
        EnvironmentEffects::NONE,
    ] {
        let mut world = fog_world();
        world.insert_resource(CurrentRenderCameraOutput {
            clear_mode: CameraClearMode::Sky,
            clears_color: true,
            clears_depth: true,
            draws_sky: true,
            environment_effects: mask,
            pre_exposure: 1.0,
            capture: false,
            motion_vectors: false,
            jitters: false,
        });
        let mut graph = scene_graph(ALL_INPUTS);
        let before = graph.pass_count();
        acacia_render::engine::run_feature_passes(&AcaciaVolumetricFeature::new(), &mut graph, &world);
        // Scatter, integrate, transmittance and luminance composition.
        let fog_passes = if mask.contains(EnvironmentEffects::FOG) { 4 } else { 0 };
        assert_eq!(graph.pass_count(), before + fog_passes);
        finish(&mut graph);
        let compiled = graph.compile().expect("fog camera graph compiles");
        let names = compiled_pass_names(&graph, &compiled);
        for pass in [
            "volumetric_scatter",
            "volumetric_integrate",
            "atmosphere_apply_transmittance",
            "atmosphere_apply",
        ] {
            assert_eq!(
                names.contains(&pass),
                mask.contains(EnvironmentEffects::FOG),
                "{pass} with {mask:?}: {names:?}"
            );
        }
    }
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

#[test]
fn absent_scene_medium_adds_no_fog_passes() {
    let mut graph = scene_graph(ALL_INPUTS);
    let before = graph.pass_count();
    let mut world = fog_world();
    world.remove_resource::<acacia_render3d::VolumetricMedium>();
    acacia_render::engine::run_feature_passes(&AcaciaVolumetricFeature::new(), &mut graph, &world);
    assert_eq!(graph.pass_count(), before);
}

struct ScheduledStub(&'static str, fn(&mut RhiRenderGraph));

impl AcaciaRenderFeature for ScheduledStub {
    fn id(&self) -> &'static str {
        self.0
    }

    fn name(&self) -> &str {
        self.0
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, _world| {
            (self.1)(graph);
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for ScheduledStub {}

#[test]
fn volumetric_skips_atmosphere_apply_when_sky_or_scene_color_copy_is_scheduled() {
    for (scheduled_id, expects_apply) in [
        ("acacia::sky", false),
        ("acacia::scene_color_copy", false),
        ("acacia::other", true),
    ] {
        let mut pipeline = AcaciaRenderer::new();
        pipeline.add_feature(Box::new(ScheduledStub("scene", |graph| {
            graph.add_compute_pass("light_cull", |b| {
                b.write_buffer("light_buffer", BufferUsages::STORAGE, 65536);
            });
            graph.add_pass("lighting", |b| {
                b.read_buffer("light_buffer");
                b.write_color("hdr", TextureFormat::Rgba16Float);
                b.write_depth("depth", TextureFormat::Depth32Float);
            });
        })));
        pipeline.add_feature(Box::new(ScheduledStub(scheduled_id, |_| {})));
        pipeline.add_feature(Box::new(AcaciaVolumetricFeature::new()));

        let mut graph = RhiRenderGraph::new(1920, 1080);
        pipeline.build_graph(&mut graph, &fog_world());
        let names = pass_names(&graph);
        assert!(names.contains(&"volumetric_scatter"), "{scheduled_id}: {names:?}");
        assert!(names.contains(&"volumetric_integrate"), "{scheduled_id}: {names:?}");
        assert_eq!(
            names.contains(&"atmosphere_apply_transmittance"),
            expects_apply,
            "{scheduled_id}: {names:?}"
        );
        assert_eq!(
            names.contains(&"atmosphere_apply"),
            expects_apply,
            "{scheduled_id}: {names:?}"
        );
    }
}
