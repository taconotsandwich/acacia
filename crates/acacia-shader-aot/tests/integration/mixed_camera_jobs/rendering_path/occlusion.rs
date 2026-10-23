//! Screen-space ambient occlusion darkening the ambient light a Camera3D
//! draws in a crease.

use std::f32::consts::PI;

use acacia_core::AssetId;
use acacia_ecs::GlobalTransform3D;
use acacia_gpu::GpuDevice;
use acacia_material::{AdvancedRenderingConfig, AdvancedRenderingPlugin, MaterialStore};
use acacia_mesh::primitives::cube_mesh;
use acacia_post::SsaoConfig;
use acacia_render3d::{Camera3D, MaterialId, MeshFilter3D, MeshRenderer3D};
use glam::{Quat, Vec3};

use super::super::{loaded, pixel, render, world_space_app, Extra, NO_EXTRA};
use super::{author, white, FACE, FORWARD, POST3D};

/// The screen-space ambient occlusion alone, its radius 1 unit, which
/// reaches up the wall from the crease but not from the open.
const SSAO: Extra = Extra {
    registries: POST3D,
    setup: |app| {
        app.add_plugin(AdvancedRenderingPlugin::with_config(
            AdvancedRenderingConfig {
                ssao: Some(SsaoConfig {
                    radius: 1.0,
                    ..Default::default()
                }),
                ..Default::default()
            },
        ));
    },
};

/// The [`SSAO`] on a forward renderer, which draws the depth and normals it
/// reads in a prepass.
const FORWARD_SSAO: Extra = Extra {
    registries: POST3D,
    setup: |app| {
        (SSAO.setup)(app);
        author(app, 0, &[]);
    },
};

/// The column of the middle row where [`crease_and_open`] sees the face of
/// the box 0.17 units from the wall of the cube on it.
const CREASE: u32 = 20;
/// The column where it sees the face 3 units from the wall.
const OPEN: u32 = 60;

/// The pixels at [`CREASE`] and [`OPEN`] the Camera3D of the
/// [`world_space_app`] of a white box with what `extra` adds draws, 4 units
/// in front of [`FACE`], beside a white cube 2 units wide standing on the
/// face 1 unit left of the middle. The camera sees the wall of the cube
/// facing it at a slant. No light falls on either, so both show the flat
/// ambient light alone.
fn crease_and_open(gpu: &GpuDevice, extra: Extra) -> [[u8; 4]; 2] {
    let (mut app, target, camera3d, _) = world_space_app(gpu, 1, white(), extra);
    // An exposure the flat ambient light shows mid-grey under.
    app.world
        .get_component_mut::<Camera3D>(camera3d)
        .unwrap()
        .exposure
        .ev100 = -4.0;
    *app.world
        .get_component_mut::<GlobalTransform3D>(camera3d)
        .unwrap() = GlobalTransform3D {
        position: FACE + 4.0 * Vec3::Z,
        rotation: Quat::from_rotation_y(PI),
        scale: Vec3::ONE,
    };
    let material = MaterialId(AssetId::new());
    app.world
        .resource_mut::<MaterialStore>()
        .insert(material, white());
    let cube = app.world.spawn();
    app.world.add_component(
        cube,
        MeshFilter3D {
            mesh: loaded(cube_mesh()),
            lod_meshes: Vec::new(),
        },
    );
    app.world.add_component(
        cube,
        MeshRenderer3D {
            material,
            ..Default::default()
        },
    );
    app.world.add_component(
        cube,
        GlobalTransform3D {
            position: FACE + Vec3::new(-2.0, 0.0, 1.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::splat(2.0),
        },
    );
    let pixels = render(&mut app, &target, gpu);
    [pixel(&pixels, CREASE), pixel(&pixels, OPEN)]
}

fn near(a: [u8; 4], b: [u8; 4], tolerance: u8) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= tolerance)
}

/// Check that the screen-space ambient occlusion `with` adds to what
/// `without` adds darkens the crease and leaves the open as it was.
fn check_darkens_the_crease(gpu: &GpuDevice, without: Extra, with: Extra) {
    let [crease, open] = crease_and_open(gpu, without);
    assert!(
        near(crease, open, 2),
        "without SSAO got {crease:?} in the crease, want {open:?} as in the open"
    );
    let [occluded, unoccluded] = crease_and_open(gpu, with);
    assert!(
        near(unoccluded, open, 4),
        "with SSAO got {unoccluded:?} in the open, want {open:?} as without"
    );
    assert!(
        occluded[1].saturating_add(8) <= unoccluded[1],
        "with SSAO got {occluded:?} in the crease, want darker than {unoccluded:?} in the open"
    );
}

#[test]
fn a_deferred_renderer_darkens_the_ambient_light_in_a_crease_by_its_ssao() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    check_darkens_the_crease(&gpu, NO_EXTRA, SSAO);
}

#[test]
fn a_forward_renderer_darkens_the_ambient_light_in_a_crease_by_its_ssao() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    check_darkens_the_crease(&gpu, FORWARD, FORWARD_SSAO);
}
