//! Shader graphs moving under the passes that follow what moved: they write
//! the motion built-in materials write, and resolve over frames as they do.

use crate::scene_fixture::{composed_mixed_app, look_orthographically, render};
use acacia_app::App;
use acacia_core::AlphaMode;
use acacia_gpu::GpuDevice;
use acacia_post::AcaciaTemporalAntiAliasingFeature;
use acacia_render::AcaciaRenderer;
use acacia_render3d::MaterialId;
use acacia_shader_test_support::graph_authoring::{BakedGraph, bake_graph, glowing_blue_graph, unlit_blue_graph};
use glam::Vec2;

use super::{check_motion_of, covering, glowing_blue, spawn_cube_in, store_material, unlit_blue};

fn opaque_graphs() -> (BakedGraph, BakedGraph) {
    let exposure = acacia_render3d::Camera3D::default().exposure();
    let pre_exposure = exposure.exposure_multiplier_at(exposure.ev100);
    (
        bake_graph(&unlit_blue_graph(1.0), AlphaMode::Opaque),
        bake_graph(&glowing_blue_graph(1.0, pre_exposure), AlphaMode::Opaque),
    )
}

#[test]
fn the_shader_graphs_that_moved_write_how_far_they_moved_on_screen() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (unlit, pbr) = opaque_graphs();
    check_motion_of(&gpu, 1, 9..=24, |app| {
        (MaterialId(unlit.load(app)), MaterialId(pbr.load(app)))
    });
}

#[test]
fn a_multisampled_shader_graph_writes_the_motion_of_its_nearest_sample() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (unlit, pbr) = opaque_graphs();
    check_motion_of(&gpu, 4, 8..=24, |app| {
        (MaterialId(unlit.load(app)), MaterialId(pbr.load(app)))
    });
}

/// The frames of a cube in the material `material` loads into the app,
/// moving across a view resolving temporally: jittered, reprojected through
/// its motion and blended.
fn resolved_frames(gpu: &GpuDevice, material: impl FnOnce(&mut App) -> MaterialId) -> Vec<Vec<u8>> {
    let (mut app, target, camera3d) = composed_mixed_app(gpu, false, &[], true, 1);
    look_orthographically(&mut app, camera3d);
    app.world
        .resource_mut::<AcaciaRenderer>()
        .add_feature(Box::new(AcaciaTemporalAntiAliasingFeature::new()));
    let material = material(&mut app);
    app.world
        .register_component::<acacia_render3d::MeshFilter>("MeshFilter");
    app.world
        .register_component::<acacia_render3d::MeshRenderer>("MeshRenderer");
    let start = Vec2::new(8.25, 24.25);
    let cube = spawn_cube_in(&mut app, material, start);
    (0..8)
        .map(|frame| {
            *app.world
                .get_component_mut::<acacia_ecs::WorldTransform3D>(cube)
                .unwrap() = covering(start + Vec2::new(frame as f32 * 2.0, 0.0));
            render(&mut app, &target, gpu)
        })
        .collect()
}

#[test]
fn a_moving_shader_graph_resolves_as_the_material_of_its_surface() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (unlit, pbr) = opaque_graphs();
    assert_eq!(
        resolved_frames(&gpu, |app| MaterialId(unlit.load(app))),
        resolved_frames(&gpu, |app| store_material(app, unlit_blue())),
        "unlit"
    );
    assert_eq!(
        resolved_frames(&gpu, |app| MaterialId(pbr.load(app))),
        resolved_frames(&gpu, |app| store_material(app, glowing_blue())),
        "pbr"
    );
}
