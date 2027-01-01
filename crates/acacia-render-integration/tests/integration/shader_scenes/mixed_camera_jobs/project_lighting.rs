//! The primary directional light in a project's own surface shader.

use acacia_app::RenderLayerMask;
use acacia_core::Entity;
use acacia_ecs::RenderLayers;
use acacia_light3d::DirectionalLight3D;
use acacia_render3d::MeshRenderer;
use acacia_shader_aot::{LIGHTING_SHADER_IMPORT, SURFACE_SHADER_IMPORT};

use super::project_material::{load_project_material, retarget};
use super::surface_lighting::sun;
use super::target_settings::spawn_box;
use super::{NO_EXTRA, Pixel, pixel, render, unlit_blue, world_space_app};

/// The sun lights only the boxes that share a render layer with it, though
/// their shader is the project's own.
#[test]
fn a_project_shader_is_lit_by_a_sun_on_its_objects_layers_only() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    const LEFT: u32 = 0b0100;
    const RIGHT: u32 = 0b1000;
    let (mut app, target, _, _) = world_space_app(&gpu, 1, unlit_blue(), NO_EXTRA);
    sun(&mut app);

    // Red where the light reaches the box, green where it does not.
    let material = load_project_material(
        &mut app,
        serde_json::json!({
            "passes": [{
                "name": "surface",
                "vertex_entry": "vs_surface",
                "fragment_entry": "fs_surface"
            }]
        }),
        serde_json::json!({}),
        format!(
            r#"#import "{SURFACE_SHADER_IMPORT}"
#import "{LIGHTING_SHADER_IMPORT}"

@vertex
fn vs_surface(
    input: AcaciaSurfaceVertexInput,
    @builtin(instance_index) instance_index: u32,
) -> AcaciaSurfaceVertexOutput {{
    return acacia_surface_vertex(input, instance_index);
}}

@fragment
fn fs_surface(input: AcaciaSurfaceVertexOutput) -> @location(0) vec4<f32> {{
    let light = acacia_primary_directional_light(input.layer_mask);
    return vec4<f32>(light.weight, 1.0 - light.weight, 0.0, 1.0);
}}
"#
        ),
    );
    let mut left = None;
    app.world
        .query_each::<(Entity, &MeshRenderer), acacia_ecs::Active, ()>(|(entity, _)| left = Some(entity));
    let left = left.expect("the app has a box on the left");
    retarget(&mut app, material);
    let right = spawn_box(&mut app, material);
    app.world.add_component(left, RenderLayers(LEFT));
    app.world.add_component(right, RenderLayers(RIGHT));

    const LIT: Pixel = Pixel::Reddish;
    const UNLIT: Pixel = Pixel::Greenish;
    for (sun_layers, want) in [(LEFT, [LIT, UNLIT]), (RIGHT, [UNLIT, LIT]), (LEFT | RIGHT, [LIT, LIT])] {
        app.world
            .for_each_component_mut::<DirectionalLight3D>(acacia_ecs::IncludeInactive, |_, mut light| {
                light.set_layer_mask(RenderLayerMask::new(sun_layers));
            });
        let pixels = render(&mut app, &target, &gpu);
        let got = [pixel(&pixels, 24), pixel(&pixels, 40)];
        assert!(
            want[0].matches(got[0]) && want[1].matches(got[1]),
            "the left and the right box under a sun on layers {sun_layers:#b} are {got:?}, not {want:?}"
        );
    }
}
