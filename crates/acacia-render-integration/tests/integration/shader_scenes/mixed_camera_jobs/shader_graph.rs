//! Shader graphs compiled, baked and drawn through the mixed camera passes.

use acacia_app::App;
use acacia_core::AlphaMode;
use acacia_core::Color;
use acacia_gpu::GpuDevice;
use acacia_graph::GraphValue;
use acacia_material::{PbrMaterial, UnlitMaterial};
use acacia_render::AcaciaRenderer;
use acacia_render3d::MaterialId;
use acacia_shader::ShaderGraphDescriptorKeys as Keys;
use acacia_shader_test_support::graph_authoring::{
    BakedGraph, bake_graph, color, glowing_blue_graph, graph_of, unlit_blue_graph,
};

use super::emissive::{default_pre_exposure, glowing_blue};
use super::project_material::retarget;
use super::rendering_path::{ADVANCED_FORWARD, FORWARD, FORWARD_PLUS};
#[cfg(feature = "acacia-environment3d")]
use super::surface_lighting::FOG;
use super::surface_lighting::SUN;
use super::{Extra, NO_EXTRA, Pixel, fill_green, pixel, render, unlit_blue, world_space_app, world_space_pixels};

// The inputs of the PBR output, by the order the palette gives them.
const ALBEDO: usize = 0;
const METALLIC: usize = 2;
const ROUGHNESS: usize = 3;

/// The pixels [`world_space_pixels`] reads, with the box drawn in `graph`.
fn graph_pixels(gpu: &GpuDevice, samples: u32, graph: &BakedGraph, disabled: &[&str], extra: Extra) -> [[u8; 4]; 3] {
    let (mut app, target, _, _) = world_space_app(gpu, samples, UnlitMaterial::default(), extra);
    let material = MaterialId(graph.load(&mut app));
    retarget(&mut app, material);
    let mut pipeline = app.world.resource_mut::<AcaciaRenderer>();
    for &id in disabled {
        pipeline.set_feature_enabled(id, false);
    }
    fill_green(&app, &target, gpu);
    let pixels = render(&mut app, &target, gpu);
    [8, 24, 40].map(|x| pixel(&pixels, x))
}

#[test]
fn a_pbr_graph_glows_as_the_pbr_material_of_its_emission() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let disabled = ["acacia::world_sprites"];
    let want = world_space_pixels(&gpu, 1, &glowing_blue(), None, &disabled, NO_EXTRA);
    assert!(Pixel::Bluish.matches(want[1]), "got {want:?}");
    let graph = bake_graph(&glowing_blue_graph(1.0, default_pre_exposure()), AlphaMode::Opaque);
    assert_eq!(graph_pixels(&gpu, 1, &graph, &disabled, NO_EXTRA), want);
}

#[test]
fn a_lit_pbr_graph_shades_as_the_pbr_material_of_its_surface() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let disabled = ["acacia::world_sprites"];
    // Every field of the G-buffer but the extension slab: the base color, the
    // resting dielectric F0 in its alpha, the metallic and roughness, the
    // normal the input leaves at the surface's, and an occlusion of one.
    let [red, green, blue] = [0.6, 0.3, 0.2];
    let material = PbrMaterial::default()
        .with_base_color(Color::from_linear(glam::Vec4::new(red, green, blue, 1.0)))
        .with_metallic(0.25)
        .with_roughness(0.5);
    let want = world_space_pixels(&gpu, 1, &material, None, &disabled, SUN);
    assert!(
        want[1][0] > want[1][2],
        "the sun lights the box in its base color: got {want:?}"
    );
    let document = graph_of(
        Keys::NODE_OUTPUT_PBR,
        &[
            (ALBEDO, color([red, green, blue])),
            (METALLIC, GraphValue::F64(0.25)),
            (ROUGHNESS, GraphValue::F64(0.5)),
        ],
    );
    let graph = bake_graph(&document, AlphaMode::Opaque);
    assert_eq!(graph_pixels(&gpu, 1, &graph, &disabled, SUN), want);
}

#[test]
fn an_unlit_graph_draws_as_the_unlit_material_of_its_color() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let want = world_space_pixels(&gpu, 1, &unlit_blue(), None, &[], NO_EXTRA);
    let graph = bake_graph(&unlit_blue_graph(1.0), AlphaMode::Opaque);
    assert_eq!(graph_pixels(&gpu, 1, &graph, &[], NO_EXTRA), want);
}

#[cfg(feature = "acacia-environment3d")]
#[test]
fn an_unlit_graph_receives_the_same_fog_as_the_unlit_material() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let disabled = ["acacia::world_sprites"];
    for alpha_mode in [AlphaMode::Opaque, AlphaMode::Blend] {
        let material = unlit_blue().with_alpha_mode(alpha_mode);
        let clear = world_space_pixels(&gpu, 1, &material, None, &disabled, NO_EXTRA);
        let want = world_space_pixels(&gpu, 1, &material, None, &disabled, FOG);
        assert_ne!(want[1], clear[1], "fog must reach the {alpha_mode:?} box");
        let graph = bake_graph(&unlit_blue_graph(1.0), alpha_mode);
        assert_eq!(graph_pixels(&gpu, 1, &graph, &disabled, FOG), want, "{alpha_mode:?}");
    }
}

#[test]
fn a_blended_unlit_graph_at_full_opacity_draws_as_an_opaque_one() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // A blended box writes no depth, so the sprites drawn after it cover it.
    let disabled = ["acacia::world_sprites"];
    let want = world_space_pixels(&gpu, 1, &unlit_blue(), None, &disabled, NO_EXTRA);
    let graph = bake_graph(&unlit_blue_graph(1.0), AlphaMode::Blend);
    assert_eq!(graph_pixels(&gpu, 1, &graph, &disabled, NO_EXTRA), want);
}

#[test]
fn an_alpha_cutoff_keeps_the_graph_surface_above_it_and_cuts_the_one_below() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let cutoff = AlphaMode::Cutoff(0.5);
    for (document, kept) in [
        (glowing_blue_graph(0.75, default_pre_exposure()), true),
        (glowing_blue_graph(0.25, default_pre_exposure()), false),
        (unlit_blue_graph(0.75), true),
        (unlit_blue_graph(0.25), false),
    ] {
        let graph = bake_graph(&document, cutoff);
        let [_, on_box, on_sprite] = graph_pixels(&gpu, 1, &graph, &[], NO_EXTRA);
        if kept {
            assert!(Pixel::Bluish.matches(on_box), "got {on_box:?}");
        } else {
            assert_eq!(on_box, on_sprite, "the sprite shows through the cut box");
        }
    }
}

#[test]
fn a_pbr_graph_renders_the_same_under_4x_multisampling() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let disabled = ["acacia::world_sprites"];
    let want = world_space_pixels(&gpu, 4, &glowing_blue(), None, &disabled, NO_EXTRA);
    let graph = bake_graph(&glowing_blue_graph(1.0, default_pre_exposure()), AlphaMode::Opaque);
    assert_eq!(graph_pixels(&gpu, 4, &graph, &disabled, NO_EXTRA), want);
}

/// A PBR graph is an authored PBR surface, which every path draws as it draws
/// the built-in PBR material, the paths without a G-buffer included.
#[test]
fn a_pbr_graph_draws_as_the_pbr_material_on_the_paths_without_a_gbuffer() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let disabled = ["acacia::world_sprites"];
    let graph = bake_graph(&glowing_blue_graph(1.0, default_pre_exposure()), AlphaMode::Opaque);
    for (name, extra) in [
        ("forward", FORWARD),
        ("forward+", FORWARD_PLUS),
        ("advanced forward", ADVANCED_FORWARD),
    ] {
        let want = world_space_pixels(&gpu, 1, &glowing_blue(), None, &disabled, extra);
        assert!(Pixel::Bluish.matches(want[1]), "{name}: got {want:?}");
        assert_eq!(graph_pixels(&gpu, 1, &graph, &disabled, extra), want, "{name}");
    }
}

#[test]
fn an_unlit_graph_draws_on_the_forward_path() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let want: UnlitMaterial = unlit_blue();
    let want = world_space_pixels(&gpu, 1, &want, None, &[], FORWARD);
    let graph = bake_graph(&unlit_blue_graph(1.0), AlphaMode::Opaque);
    assert_eq!(graph_pixels(&gpu, 1, &graph, &[], FORWARD), want);
}

mod lobes;
mod normals;
mod parameters;
mod sampling;
mod screen_position;
