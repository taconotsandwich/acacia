//! Screen-space ambient occlusion darkening the ambient light a Camera3D
//! draws in a crease.

use acacia_core::engine::ToScript;
use acacia_core::{AssetId, Matrix4x4, Quaternion, Vector3};
use std::f32::consts::PI;

use acacia_ecs::WorldTransform3D;
use acacia_gpu::GpuDevice;
use acacia_material::{AdvancedRenderingConfig, AdvancedRenderingPlugin, MaterialStore};
use acacia_mesh::primitives::cube_mesh;
use acacia_post::SsaoConfig;
use acacia_render3d::{Camera3D, MaterialId, MeshFilter, MeshRenderer};
use glam::{Quat, Vec3};

use super::super::{Extra, NO_EXTRA, loaded, pixel, render, world_space_app};
use super::{FACE, FORWARD, author, white};

/// The screen-space ambient occlusion alone, its radius 1 unit, which
/// reaches up the wall from the crease but not from the open.
const SSAO: Extra = Extra {
    registries: &[],
    setup: |app| {
        app.add_plugin(AdvancedRenderingPlugin::with_config(AdvancedRenderingConfig {
            ssao: Some(SsaoConfig {
                radius: 1.0,
                ..Default::default()
            }),
            ..Default::default()
        }));
    },
};

/// The [`SSAO`] on a forward renderer, which draws the depth and normals it
/// reads in a prepass.
const FORWARD_SSAO: Extra = Extra {
    registries: &[],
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
/// facing it at a slant. Both receive only the explicit uniform sky.
fn crease_and_open(gpu: &GpuDevice, extra: Extra) -> [[u8; 4]; 2] {
    let (mut app, target, camera3d, _) = world_space_app(gpu, 1, white(), extra);
    app.world.insert_resource(crate::uniform_sky::uniform_sky(gpu, 0.03));
    // An exposure the sky irradiance shows mid-grey under.
    {
        let mut cam = app.world.get_component_mut::<Camera3D>(camera3d).unwrap();
        let mut exposure = cam.exposure();
        exposure.ev100 = -4.0;
        cam.set_exposure(exposure).unwrap();
    }
    *app.world.get_component_mut::<WorldTransform3D>(camera3d).unwrap() = acacia_ecs::Transform3D::identity()
        .with_local_position((FACE + 4.0 * Vec3::Z).to_script())
        .with_local_rotation(Quat::from_rotation_y(PI).to_script())
        .with_local_scale(Vector3::ONE)
        .to_world();
    let material = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(material, white());
    let cube = app.world.spawn();
    app.world.add_component(
        cube,
        acacia_render3d::engine::mesh_filter_from_handle(loaded(cube_mesh())),
    );
    app.world
        .add_component(cube, MeshRenderer::default().with_material(material));
    app.world.add_component(
        cube,
        acacia_ecs::Transform3D::identity()
            .with_local_position((FACE + Vec3::new(-2.0, 0.0, 1.0)).to_script())
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::splat(2.0))
            .to_world(),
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

pub(super) fn local_shadow_scene(
    app: &mut acacia_app::App,
    spot: bool,
    occluded: bool,
    layered: bool,
    source_radius: f32,
) -> acacia_core::Entity {
    let light = app.world.spawn();
    if spot {
        app.world.add_component(
            light,
            acacia_light3d::SpotLight3D::default()
                .with_intensity(4000.0)
                .unwrap()
                .with_source_radius(source_radius)
                .unwrap()
                .with_range(40.0)
                .unwrap()
                .with_casts_shadows(true),
        );
    } else {
        app.world.add_component(
            light,
            acacia_light3d::PointLight3D::default()
                .with_intensity(4000.0)
                .unwrap()
                .with_source_radius(source_radius)
                .unwrap()
                .with_range(40.0)
                .unwrap()
                .with_casts_shadows(true),
        );
    }
    app.world.add_component(
        light,
        acacia_ecs::Transform3D::identity()
            .with_local_position((FACE + Vec3::new(-8.0, 0.0, 8.0)).to_script())
            .with_local_rotation(Quat::from_rotation_y(3.0 * std::f32::consts::FRAC_PI_4).to_script())
            .to_world(),
    );
    if layered {
        let mut pipeline = app
            .world
            .resource_mut::<acacia_material::shadow_feature::ShadowDepthPipelineRes>();
        pipeline.point_cube_pipeline = None;
        pipeline.spot_pipeline = None;
    }
    if occluded {
        super::shadow_occluder(app, FACE + Vec3::new(-4.0, 0.0, 4.0), 4.0);
    }
    light
}

#[test]
fn local_shadow_arrays_occlude_on_both_rendering_paths() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for samples in [1, 4] {
        for (extra, render_scale) in [(FORWARD, 1.0), (FORWARD, 0.5), (NO_EXTRA, 1.0), (NO_EXTRA, 0.5)] {
            for spot in [false, true] {
                for layered in [false, true] {
                    let scene = |occluded| {
                        super::face_pixel(&gpu, samples, extra, white(), |app| {
                            app.world
                                .resource_mut::<acacia_render::RenderTargetSettings>()
                                .render_scale = render_scale;
                            local_shadow_scene(app, spot, occluded, layered, 0.0);
                        })
                    };
                    let lit = scene(false);
                    let shadowed = scene(true);
                    assert!(
                        lit[1] >= shadowed[1].saturating_add(64),
                        "samples={samples}, scale={render_scale} spot={spot} layered={layered}: lit={lit:?}, shadowed={shadowed:?}"
                    );
                }
            }
        }
    }
}

fn directional_shadow_pixel(
    gpu: &GpuDevice,
    samples: u32,
    render_scale: f32,
    extra: Extra,
    diameter: f32,
    blocker_distance: Option<f32>,
) -> [u8; 4] {
    super::face_pixel(gpu, samples, extra, white(), |app| {
        app.world
            .resource_mut::<acacia_render::RenderTargetSettings>()
            .render_scale = render_scale;
        let light = app.world.spawn();
        app.world.add_component(
            light,
            acacia_light3d::DirectionalLight3D::default()
                .with_intensity(2.0)
                .unwrap()
                .with_angular_diameter(diameter)
                .unwrap()
                .with_casts_shadows(true),
        );
        app.world.add_component(
            light,
            acacia_ecs::Transform3D::identity()
                .with_local_rotation(Quat::from_rotation_y(3.0 * std::f32::consts::FRAC_PI_4).to_script())
                .to_world(),
        );
        let mut config = app.world.resource_mut::<acacia_light3d::shadow::ShadowConfig>();
        config.filter = acacia_light3d::shadow::ShadowFilter::Pcss;
        if blocker_distance.is_none() {
            config.max_distance = 200.0;
        }
        if let Some(distance) = blocker_distance {
            super::shadow_occluder(app, FACE + Vec3::new(-distance, 0.0, distance), 8.0);
        }
    })
}

#[test]
fn a_larger_sun_softens_a_directional_shadow() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for samples in [1, 4] {
        for (extra, render_scale) in [(FORWARD, 1.0), (FORWARD, 0.5), (NO_EXTRA, 1.0), (NO_EXTRA, 0.5)] {
            let sharp = directional_shadow_pixel(&gpu, samples, render_scale, extra, 0.0, Some(20.0));
            let soft = directional_shadow_pixel(&gpu, samples, render_scale, extra, 45.0_f32.to_radians(), Some(20.0));
            let close = directional_shadow_pixel(&gpu, samples, render_scale, extra, 45.0_f32.to_radians(), Some(8.0));
            assert_eq!(sharp[3], 255, "the sharp fixture must draw");
            assert_eq!(soft[3], 255, "the soft fixture must draw");
            assert_eq!(close[3], 255, "the close fixture must draw");
            assert!(
                soft[1] >= sharp[1].saturating_add(32),
                "samples={samples}, scale={render_scale}: sharp={sharp:?}, soft={soft:?}"
            );
            assert!(
                soft[1] >= close[1].saturating_add(16),
                "samples={samples}, scale={render_scale}: close={close:?}, far={soft:?}"
            );
        }
    }
}

#[test]
fn directional_pcss_keeps_an_unobstructed_plane_lit() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for samples in [1, 4] {
        for (extra, render_scale) in [(FORWARD, 1.0), (FORWARD, 0.5), (NO_EXTRA, 1.0), (NO_EXTRA, 0.5)] {
            let sharp = directional_shadow_pixel(&gpu, samples, render_scale, extra, 0.0, None);
            assert_eq!(sharp[3], 255);
            assert!(sharp[1] >= 128, "the unobstructed surface must be lit: {sharp:?}");
            for diameter in [0.00925, 5.0_f32.to_radians(), 45.0_f32.to_radians()] {
                let soft = directional_shadow_pixel(&gpu, samples, render_scale, extra, diameter, None);
                assert_eq!(soft[3], 255);
                assert!(
                    sharp[1].abs_diff(soft[1]) <= 8,
                    "samples={samples}, scale={render_scale}, diameter={diameter}: unobstructed sharp={sharp:?}, soft={soft:?}"
                );
            }
        }
    }
}

fn local_pcss_pixel(
    gpu: &GpuDevice,
    samples: u32,
    render_scale: f32,
    extra: Extra,
    kind: (bool, bool),
    source_radius: f32,
    blocker_distance: Option<f32>,
) -> [u8; 4] {
    let (mut app, target, camera, _) = world_space_app(gpu, samples, white(), extra);
    super::face_view(&mut app, camera, 12.0);
    app.world
        .resource_mut::<acacia_render::RenderTargetSettings>()
        .render_scale = render_scale;
    local_shadow_scene(&mut app, kind.0, false, kind.1, source_radius);
    app.world.resource_mut::<acacia_light3d::ShadowConfig>().filter = acacia_light3d::ShadowFilter::Pcss;
    if let Some(distance) = blocker_distance {
        super::shadow_occluder(&mut app, FACE + Vec3::new(-distance, 0.0, distance), 1.0);
    }
    pixel(&render(&mut app, &target, gpu), super::super::SIZE / 2)
}

#[test]
fn local_pcss_uses_source_size_and_blocker_separation() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for samples in [1, 4] {
        for (extra, scale) in [(FORWARD, 1.0), (FORWARD, 0.5), (NO_EXTRA, 1.0), (NO_EXTRA, 0.5)] {
            for spot in [false, true] {
                for layered in [false, true] {
                    let scene = |radius, distance| {
                        local_pcss_pixel(&gpu, samples, scale, extra, (spot, layered), radius, distance)
                    };
                    let sharp = scene(0.0, Some(4.0));
                    let soft = scene(3.0, Some(4.0));
                    let close = scene(3.0, Some(1.0));
                    for rgba in [sharp, soft, close] {
                        assert_eq!(rgba[3], 255, "the receiver must draw");
                    }
                    assert!(
                        soft[1] >= sharp[1].saturating_add(32),
                        "samples={samples} scale={scale} spot={spot} layered={layered}: sharp={sharp:?}, soft={soft:?}"
                    );
                    assert!(
                        soft[1] >= close[1].saturating_add(16),
                        "samples={samples} scale={scale} spot={spot} layered={layered}: close={close:?}, far={soft:?}"
                    );
                    let lit = scene(0.0, None);
                    let broad_lit = scene(3.0, None);
                    assert!(lit[1] >= 128, "the unobstructed receiver must be lit: {lit:?}");
                    assert!(
                        lit[1].abs_diff(broad_lit[1]) <= 8,
                        "samples={samples} scale={scale} spot={spot} layered={layered}: unobstructed sharp={lit:?}, soft={broad_lit:?}"
                    );
                }
            }
        }
    }
}

mod casters;

#[test]
fn local_shadows_consume_current_skinned_deformation_each_frame() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for extra in [NO_EXTRA, FORWARD] {
        for spot in [false, true] {
            let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), extra);
            super::face_view(&mut app, camera, 12.0);
            local_shadow_scene(&mut app, spot, false, false, 0.0);
            let occluder = super::shadow_occluder(&mut app, FACE + Vec3::new(-4.0, 0.0, 4.0), 4.0);
            let count =
                acacia_render3d::engine::mesh_filter_handle(&app.world.get_component::<MeshFilter>(occluder).unwrap())
                    .get()
                    .unwrap()
                    .vertex_count();
            let mut skin = acacia_render3d::SkinnedMeshRenderer::default();
            skin.set_skinning(
                vec![Matrix4x4::IDENTITY],
                acacia_core::SkinInfluences::new(
                    vec![1; count],
                    vec![acacia_core::SkinInfluence { joint: 0, weight: 1.0 }; count],
                )
                .unwrap(),
            );
            app.world.add_component(occluder, skin);
            let shadowed = pixel(&render(&mut app, &target, &gpu), super::super::SIZE / 2);
            app.world
                .get_component_mut::<acacia_render3d::SkinnedMeshRenderer>(occluder)
                .unwrap()
                .set_skin_matrices(vec![glam::Mat4::from_translation(Vec3::Y * 3.0).to_script()]);
            let lit = pixel(&render(&mut app, &target, &gpu), super::super::SIZE / 2);
            app.world
                .get_component_mut::<acacia_render3d::SkinnedMeshRenderer>(occluder)
                .unwrap()
                .set_skin_matrices(vec![Matrix4x4::IDENTITY]);
            let returned = pixel(&render(&mut app, &target, &gpu), super::super::SIZE / 2);
            assert!(
                lit[1] >= shadowed[1].saturating_add(64),
                "spot={spot}: current deformation must uncover the receiver: {shadowed:?} -> {lit:?}"
            );
            assert!(
                near(returned, shadowed, 2),
                "spot={spot}: the current deformation must restore its shadow: {returned:?}, initial={shadowed:?}"
            );
        }
    }
}

#[test]
fn color_temperature_tints_direct_lighting_when_enabled() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let render_with = |extra: Extra, enabled: bool, kelvin: f32| {
        super::face_pixel(&gpu, 1, extra, white(), |app| {
            let light = app.world.spawn();
            app.world.add_component(
                light,
                acacia_light3d::DirectionalLight3D::default()
                    .with_intensity(2.0)
                    .unwrap()
                    .with_casts_shadows(false)
                    .with_use_color_temperature(enabled)
                    .with_color_temperature(kelvin)
                    .unwrap(),
            );
            app.world.add_component(
                light,
                acacia_ecs::Transform3D::identity()
                    .with_local_rotation(Quat::from_rotation_y(PI).to_script())
                    .to_world(),
            );
        })
    };
    for extra in [NO_EXTRA, FORWARD] {
        let disabled = render_with(extra, false, 2_000.0);
        let warm = render_with(extra, true, 2_000.0);
        let cool = render_with(extra, true, 15_000.0);
        assert!(
            disabled[0].abs_diff(disabled[2]) <= 2 && disabled[0] >= 120,
            "disabled color temperature must stay neutral white: {disabled:?}"
        );
        assert!(
            warm[0] >= warm[2].saturating_add(60) && warm[0] > warm[1] && warm[1] > warm[2],
            "2000 K light must render warm: {warm:?}"
        );
        assert!(
            cool[2] >= cool[0].saturating_add(30) && cool[2] > cool[1],
            "15000 K light must render cool: {cool:?}"
        );
    }
}

#[test]
fn per_light_shadow_bias_overrides_renderer_bias_per_slot_on_both_paths() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let make_bias = |depth: f32, slope: f32, normal: f32| {
        let mut bias = acacia_light3d::ShadowBias::default();
        bias.depth = depth;
        bias.slope = slope;
        bias.normal = normal;
        bias
    };
    for extra in [NO_EXTRA, FORWARD] {
        // Two shadowed local lights (spot or point) behind the same tilted occluder:
        // red overrides depth bias in metres (0.9 m stays shadowed behind the blocker
        // gap; 6.0 m unshadows only red), green keeps None.
        let two_local = |spot: bool,
                         red_bias: Option<acacia_light3d::ShadowBias>,
                         green_bias: Option<acacia_light3d::ShadowBias>| {
            super::face_pixel(&gpu, 1, extra, white(), |app| {
                let mut config = app.world.resource_mut::<acacia_light3d::ShadowConfig>();
                config.slope_bias = 0.0;
                config.normal_bias = 0.0;
                config.filter = acacia_light3d::ShadowFilter::Hard;

                let transform = acacia_ecs::Transform3D::identity()
                    .with_local_position((FACE + Vec3::new(-8.0, 0.0, 8.0)).to_script())
                    .with_local_rotation(Quat::from_rotation_y(3.0 * std::f32::consts::FRAC_PI_4).to_script())
                    .to_world();
                for (color, bias) in [
                    (acacia_core::Color::new(1.0, 0.0, 0.0, 1.0), red_bias),
                    (acacia_core::Color::new(0.0, 1.0, 0.0, 1.0), green_bias),
                ] {
                    let light = app.world.spawn();
                    if spot {
                        app.world.add_component(
                            light,
                            acacia_light3d::SpotLight3D::default()
                                .with_color(color)
                                .unwrap()
                                .with_intensity(4000.0)
                                .unwrap()
                                .with_range(40.0)
                                .unwrap()
                                .with_casts_shadows(true)
                                .with_shadow_bias(bias)
                                .unwrap(),
                        );
                    } else {
                        app.world.add_component(
                            light,
                            acacia_light3d::PointLight3D::default()
                                .with_color(color)
                                .unwrap()
                                .with_intensity(4000.0)
                                .unwrap()
                                .with_range(40.0)
                                .unwrap()
                                .with_casts_shadows(true)
                                .with_shadow_bias(bias)
                                .unwrap(),
                        );
                    }
                    app.world.add_component(light, transform);
                }
                let occluder = super::shadow_occluder(app, FACE + Vec3::new(-4.0, 0.0, 4.0), 4.0);
                // Tilt the occluder so its faces are oblique to both the 45-degree spot
                // view and the axis-aligned point-cube faces for slope-bias testing.
                *app.world.get_component_mut::<WorldTransform3D>(occluder).unwrap() =
                    acacia_ecs::Transform3D::identity()
                        .with_local_position((FACE + Vec3::new(-4.0, 0.0, 4.0)).to_script())
                        .with_local_rotation(Quat::from_rotation_y(0.4).to_script())
                        .with_local_scale(Vector3::splat(4.0))
                        .to_world();
            })
        };

        for spot in [true, false] {
            let baseline = two_local(spot, None, None);
            assert!(
                baseline[0] <= 25 && baseline[1] <= 25,
                "spot={spot}: baseline both lights must be shadowed: {baseline:?}"
            );

            let sub_gap_metres = two_local(spot, Some(make_bias(0.9, 0.0, 0.0)), None);
            assert!(
                sub_gap_metres[0] <= 25 && sub_gap_metres[1] <= 25,
                "spot={spot}: 0.9 m bias stays shorter than the blocker gap and remains shadowed: {sub_gap_metres:?}"
            );

            let depth_override = two_local(spot, Some(make_bias(6.0, 0.0, 0.0)), None);
            assert!(
                depth_override[0] >= 100 && depth_override[1] <= 25,
                "spot={spot}: per-light 6.0 m depth bias must unshadow only the red light: {depth_override:?}"
            );

            let normal_override = two_local(spot, Some(make_bias(0.005, 0.0, 8.0)), None);
            assert!(
                normal_override[0] >= 100 && normal_override[1] <= 25,
                "spot={spot}: per-light normal bias must unshadow only the red light: {normal_override:?}"
            );

            let slope_override = two_local(spot, Some(make_bias(0.005, 1_000_000.0, 0.0)), None);
            assert!(
                slope_override[0] >= 100 && slope_override[1] <= 25,
                "spot={spot}: per-light slope bias must unshadow only the red light: {slope_override:?}"
            );
        }

        // Per-light zero/small bias must also override a large renderer ShadowConfig bias.
        let dir_pixel = |config_depth_bias: f32, light_bias: Option<acacia_light3d::ShadowBias>| {
            super::face_pixel(&gpu, 1, extra, white(), |app| {
                let mut config = app.world.resource_mut::<acacia_light3d::ShadowConfig>();
                config.depth_bias = config_depth_bias;
                config.slope_bias = 0.0;
                config.normal_bias = 0.0;
                config.filter = acacia_light3d::ShadowFilter::Hard;
                let light = app.world.spawn();
                app.world.add_component(
                    light,
                    acacia_light3d::DirectionalLight3D::default()
                        .with_intensity(2.0)
                        .unwrap()
                        .with_casts_shadows(true)
                        .with_shadow_bias(light_bias)
                        .unwrap(),
                );
                app.world.add_component(
                    light,
                    acacia_ecs::Transform3D::identity()
                        .with_local_rotation(Quat::from_rotation_y(3.0 * std::f32::consts::FRAC_PI_4).to_script())
                        .to_world(),
                );
                super::shadow_occluder(app, FACE + Vec3::new(-8.0, 0.0, 8.0), 8.0);
            })
        };
        let sub_gap = dir_pixel(0.9, None);
        let leaked = dir_pixel(12.0, None);
        let restored = dir_pixel(12.0, Some(make_bias(0.005, 0.0, 0.0)));
        assert!(
            leaked[1] >= sub_gap[1].saturating_add(64),
            "0.9 m directional bias must stay shorter than the blocker gap and remain shadowed: \
             sub_gap={sub_gap:?}, leaked={leaked:?}"
        );
        assert!(
            leaked[1] >= restored[1].saturating_add(64),
            "per-light small bias must restore shadow over large ShadowConfig: leaked={leaked:?}, restored={restored:?}"
        );
    }
}
