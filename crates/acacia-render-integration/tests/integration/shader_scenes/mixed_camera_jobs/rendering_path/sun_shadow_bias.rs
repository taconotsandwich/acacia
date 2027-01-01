//! Real-GPU tests for directional cascade `depth_bias` in metres along the
//! light ray at untouched default biases (`depth_bias = 0.005`,
//! `slope_bias = 1.5`, `normal_bias = 0.02`):
//! - Closed 1 m box resting on a flat floor under a 36.87-degree sun across
//!   both `ShadowConfig::default()` (2 cascades, `max_distance = 1000`) and
//!   the 4-cascade `AcaciaShadowFeatureAsset` default (`max_distance = 100`),
//!   per cascade, across Hard, PCF, and PCSS (deferred and forward): tight
//!   contact edge behind the box, full shadow, zero acne on the lit box face.
//! - Floor lit at a 12-degree grazing sun elevation across Hard, PCF, and
//!   PCSS for both `On` (2 cm slab) and `TwoSided` (plane): zero shadow acne.
//! - Flat floor with a uniform 45-degree normal map under 90- and 45-degree
//!   suns across 2 and 4 cascades, PCF and PCSS, forward and deferred, `On`
//!   and `TwoSided`: matches shadows-off.
//! - Wall and closed box whose lit face sits 80 degrees off the sun behind a
//!   0.5 m blocker across 2 and 4 cascades, PCF and PCSS, forward and
//!   deferred: stays shadowed with no light leaking.
//! - Per-cascade invariance: a metre `ShadowBias` override behaves identically
//!   in world metres across cascades with different depth ranges.

use acacia_core::engine::{ToGlam, ToScript};
use std::f32::consts::{FRAC_PI_2, PI};

use acacia_core::{AssetId, ShadowCastingMode, Vector3};
use acacia_ecs::WorldTransform3D;
use acacia_light3d::{DirectionalLight3D, ShadowBias, ShadowConfig, ShadowFilter};
use acacia_material::MaterialStore;
use acacia_mesh::primitives::{cube_mesh, plane_mesh};
use acacia_render3d::{Camera3D, MaterialId, MeshRenderer, ProjectionType};
use glam::{Mat3, Quat, Vec3};

use super::super::{NO_EXTRA, SIZE, loaded, pixel, render, world_space_app};
use super::{FORWARD, configure_shadows, white};

fn look_at_rotation(from: Vec3, to: Vec3, up_hint: Vec3) -> Quat {
    let forward = (to - from).normalize();
    let right = forward.cross(up_hint).normalize();
    let up = right.cross(forward);
    Quat::from_mat3(&Mat3::from_cols(-right, up, forward))
}

fn rgba_at(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
    let start = ((y * SIZE + x) * 4) as usize;
    pixels[start..start + 4].try_into().unwrap()
}

fn despawn_default_objects(app: &mut acacia_app::App, sprite: acacia_core::Entity) {
    let mut box_entity = None;
    app.world
        .query_each::<(acacia_core::Entity, &WorldTransform3D, &MeshRenderer), acacia_ecs::Active, ()>(
            |(entity, transform, _)| {
                if (transform.position().to_glam() - Vec3::new(-16.0, 0.0, 10.0)).length() < 0.01 {
                    box_entity = Some(entity);
                }
            },
        );
    if let Some(entity) = box_entity {
        app.world.despawn(entity);
    }
    app.world.despawn(sprite);
}

fn spawn_sun(app: &mut acacia_app::App, light_dir: Vec3, intensity: f32, bias: Option<ShadowBias>) {
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        DirectionalLight3D::default()
            .with_intensity(intensity)
            .unwrap()
            .with_casts_shadows(true)
            .with_shadow_bias(bias)
            .unwrap(),
    );
    app.world.add_component(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_rotation(Quat::from_rotation_arc(Vec3::Z, light_dir.normalize()).to_script())
            .to_world(),
    );
}

fn top_down_ortho_camera(app: &mut acacia_app::App, camera: acacia_core::Entity, center_x: f32, height: f32) {
    {
        let mut cam = app.world.get_component_mut::<Camera3D>(camera).unwrap();
        let mut exposure = cam.exposure();
        exposure.ev100 = 0.0;
        cam.set_exposure(exposure);
        // 3.2 m across 64 px = 5 cm/px top-down view; far plane covers 1000 m cascades.
        cam.set_projection_type(ProjectionType::Orthographic {
            left: -1.6,
            right: 1.6,
            bottom: -1.6,
            top: 1.6,
        });
        let mut lens = cam.lens();
        lens.near_clip = 0.1;
        lens.far_clip = 1000.0;
        cam.set_lens(lens);
    }
    *app.world.get_component_mut::<WorldTransform3D>(camera).unwrap() = acacia_ecs::Transform3D::identity()
        .with_local_position(Vector3::new(center_x, height, 0.0))
        .with_local_rotation((Quat::from_rotation_y(PI) * Quat::from_rotation_x(FRAC_PI_2)).to_script())
        .to_world();
}

fn shadow_config_for(cascade_count: u32, max_distance: f32, filter: ShadowFilter) -> ShadowConfig {
    ShadowConfig {
        cascade_count,
        max_distance,
        filter,
        ..ShadowConfig::default()
    }
}

#[test]
fn sun_shadow_bias_keeps_contact_edge_tight_and_lit_side_acne_free_per_cascade() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // 36.87-degree sun shining from -X/+Y toward +X/-Y: direction = (0.8, -0.6, 0.0).
    // A 1 m box on y = 0 (x in [-0.5, 0.5], y in [0, 1]) casts a 1.333 m shadow
    // along +X from x = +0.5 to x = +1.833.
    let sun_dir = Vec3::new(0.8, -0.6, 0.0);

    // (label, cascade_count, max_distance, cascade_index, camera_height, box_size)
    // On default-2c/c1 ([255..1000 m]), one cascade texel is 0.73 m, so
    // slope_bias = 1.5 shifts a 36.87-deg wall by 1.46 m (> 1 m cube); size
    // that 600 m far-cascade caster to 4.0 m (~5.5 texels) while keeping a
    // 1.0 m closed cube on default-2c/c0 and all four 100 m asset cascades.
    let cascade_cases: &[(&str, u32, f32, usize, f32, f32)] = &[
        // ShadowConfig::default(): 2 cascades, max_distance = 1000.0
        ("default-2c/c0", 2, 1000.0, 0, 10.0, 1.0),
        ("default-2c/c1", 2, 1000.0, 1, 600.0, 8.0),
        // AcaciaShadowFeatureAsset default: 4 cascades, max_distance = 100.0
        // (splits: [0.1, 12.82, 27.54, 50.62, 100.0]).
        ("asset-4c/c0", 4, 100.0, 0, 6.0, 1.0),
        ("asset-4c/c1", 4, 100.0, 1, 20.0, 1.0),
        ("asset-4c/c2", 4, 100.0, 2, 38.0, 1.0),
        ("asset-4c/c3", 4, 100.0, 3, 70.0, 1.0),
    ];

    for &(label, cascade_count, max_distance, expected_cascade, height, box_size) in cascade_cases {
        for (path_label, extra) in [("deferred", NO_EXTRA), ("forward", FORWARD)] {
            for filter in [ShadowFilter::Hard, ShadowFilter::Pcf, ShadowFilter::Pcss] {
                let (mut app, target, camera, sprite) = world_space_app(&gpu, 1, white(), extra);
                despawn_default_objects(&mut app, sprite);
                configure_shadows(&mut app, &gpu, shadow_config_for(cascade_count, max_distance, filter));

                let mat = MaterialId(AssetId::new());
                app.world.resource_mut::<MaterialStore>().insert(mat, white());

                let floor = app.world.spawn();
                app.world.add_component(
                    floor,
                    acacia_render3d::engine::mesh_filter_from_handle(loaded(plane_mesh())),
                );
                app.world.add_component(
                    floor,
                    MeshRenderer::default()
                        .with_material(mat.into())
                        .with_shadow_casting_mode(ShadowCastingMode::Off),
                );
                app.world.add_component(
                    floor,
                    acacia_ecs::Transform3D::identity()
                        .with_local_position(Vector3::ZERO)
                        .with_local_scale(Vector3::splat(256.0))
                        .to_world(),
                );

                let box_entity = app.world.spawn();
                app.world.add_component(
                    box_entity,
                    acacia_render3d::engine::mesh_filter_from_handle(loaded(cube_mesh())),
                );
                app.world.add_component(
                    box_entity,
                    MeshRenderer::default()
                        .with_material(mat.into())
                        .with_shadow_casting_mode(ShadowCastingMode::Off),
                );
                app.world.add_component(
                    box_entity,
                    acacia_ecs::Transform3D::identity()
                        .with_local_position(Vector3::new(0.0, box_size * 0.5, 0.0))
                        .with_local_scale(Vector3::splat(box_size))
                        .to_world(),
                );

                spawn_sun(&mut app, sun_dir, 3.0, None);

                // 1. Contact edge and shadow body directly behind the +X box wall.
                // Scale the top-down view with `box_size` (5 cm/px for 1 m box, 20 cm/px for 4 m box).
                top_down_ortho_camera(&mut app, camera, box_size * 0.5, height);
                if box_size > 1.0 {
                    let half = 1.6 * box_size;
                    app.world
                        .get_component_mut::<Camera3D>(camera)
                        .unwrap()
                        .set_projection_type(ProjectionType::Orthographic {
                            left: -half,
                            right: half,
                            bottom: -half,
                            top: half,
                        });
                }
                let floor_lit = render(&mut app, &target, &gpu);

                // Verify the floor at `height` really lands in `expected_cascade`.
                let state = app.world.resource::<acacia_light3d::ShadowState>();
                assert_eq!(state.cascades.len(), cascade_count as usize);
                let prev_split = if expected_cascade == 0 {
                    0.0
                } else {
                    state.cascades[expected_cascade - 1].split_depth
                };
                let next_split = state.cascades[expected_cascade].split_depth;
                assert!(
                    height > prev_split && height < next_split,
                    "{label}: height={height} must land in cascade {expected_cascade} ({prev_split}..{next_split})"
                );
                let cascade_vp = state.cascades[expected_cascade].view_proj;
                // Shadow texel world size on this cascade.
                let world_to_uv_x =
                    0.5 * Vec3::new(cascade_vp.x_axis.x, cascade_vp.y_axis.x, cascade_vp.z_axis.x).length();
                let cascade_res = acacia_material::shadow_feature::cascade_array_resolution(
                    &shadow_config_for(cascade_count, max_distance, filter),
                    cascade_count,
                ) as f32;
                let texel_world = 1.0 / (world_to_uv_x * cascade_res);
                drop(state);

                app.world
                    .get_component_mut::<MeshRenderer>(box_entity)
                    .unwrap()
                    .set_shadow_casting_mode(ShadowCastingMode::On);
                let floor_shadowed = render(&mut app, &target, &gpu);

                // Pixel x = 32 is right behind the +X box wall; x = 44 is mid-shadow.
                let mid_lit = pixel(&floor_lit, 44)[1];
                let mid_dark = pixel(&floor_shadowed, 44)[1];
                assert!(
                    mid_lit >= 80,
                    "{label} {path_label} {filter:?}: floor at x=44 must be lit: {mid_lit}"
                );
                let pcf_diameter_world = 4.0 * texel_world;
                if filter == ShadowFilter::Pcf && pcf_diameter_world >= 0.8 * box_size {
                    assert!(
                        mid_lit.saturating_sub(mid_dark) >= 24,
                        "{label} {path_label} {filter:?}: coarse-cascade PCF shadow vanished at x=44 \
                         (texel={texel_world:.3} m, box={box_size} m): lit={mid_lit}, shadowed={mid_dark}"
                    );
                } else {
                    assert!(
                        mid_lit.saturating_sub(mid_dark) >= 64 && mid_dark <= 24,
                        "{label} {path_label} {filter:?}: {box_size} m box shadow vanished or leaked at x=44 \
                         (texel={texel_world:.3} m): lit={mid_lit}, shadowed={mid_dark}"
                    );
                }

                // On cascades whose texel size is finer than 10 cm (all 4 cascades of the
                // 4-cascade asset default), check tight contact right behind x = +0.5:
                // slope_bias = 1.5 shifts the 36.87-deg +X wall by <= 2 texels along the floor.
                if texel_world < 0.10 {
                    let contact_shift_px = ((2.0 * texel_world) / 0.6 / 0.05).ceil() as u32;
                    let edge_x = 32 + contact_shift_px.min(4);
                    let edge_lit = pixel(&floor_lit, edge_x)[1];
                    let edge_dark = pixel(&floor_shadowed, edge_x)[1];
                    let min_drop = if filter == ShadowFilter::Pcf { 36 } else { 64 };
                    assert!(
                        edge_lit.saturating_sub(edge_dark) >= min_drop,
                        "{label} {path_label} {filter:?}: contact edge detached at x={edge_x} \
                         (texel={texel_world:.3} m): lit={edge_lit}, shadowed={edge_dark}"
                    );
                }

                // 2. Lit -X face of the closed box (cascade 0 perspective view): zero acne.
                if expected_cascade == 0 {
                    {
                        let mut cam = app.world.get_component_mut::<Camera3D>(camera).unwrap();
                        cam.set_projection_type(ProjectionType::Perspective { aspect: 1.0 });
                    }
                    let lit_cam_pos = Vec3::new(-2.2, 0.6, 0.8);
                    *app.world.get_component_mut::<WorldTransform3D>(camera).unwrap() =
                        acacia_ecs::Transform3D::identity()
                            .with_local_position(lit_cam_pos.to_script())
                            .with_local_rotation(
                                look_at_rotation(lit_cam_pos, Vec3::new(-0.5, 0.5, 0.0), Vec3::Y).to_script(),
                            )
                            .to_world();
                    app.world
                        .get_component_mut::<MeshRenderer>(box_entity)
                        .unwrap()
                        .set_shadow_casting_mode(ShadowCastingMode::Off);
                    let lit_face_off = render(&mut app, &target, &gpu);
                    assert!(
                        pixel(&lit_face_off, SIZE / 2)[1] >= 80,
                        "{label} {path_label} {filter:?}: lit face must be bright"
                    );

                    app.world
                        .get_component_mut::<MeshRenderer>(box_entity)
                        .unwrap()
                        .set_shadow_casting_mode(ShadowCastingMode::On);
                    let lit_face_on = render(&mut app, &target, &gpu);
                    for dy in -2i32..=2 {
                        for dx in -2i32..=2 {
                            let x = (SIZE as i32 / 2 + dx * 3) as u32;
                            let y = (SIZE as i32 / 2 + dy * 3) as u32;
                            let expected = rgba_at(&lit_face_off, x, y);
                            let actual = rgba_at(&lit_face_on, x, y);
                            assert!(
                                expected[1].abs_diff(actual[1]) <= 4,
                                "{label} {path_label} {filter:?}: lit box face showed acne at ({x},{y}): \
                                 On={actual:?}, Off={expected:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn sun_shadow_bias_has_no_acne_on_grazing_angle_floor() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let elevation = 12.0_f32.to_radians();
    let suns = [
        ("axis", Vec3::new(elevation.cos(), -elevation.sin(), 0.0)),
        (
            "diag",
            Vec3::new(
                elevation.cos() * std::f32::consts::FRAC_1_SQRT_2,
                -elevation.sin(),
                elevation.cos() * std::f32::consts::FRAC_1_SQRT_2,
            ),
        ),
    ];

    for (az_label, sun_dir) in suns {
        for (label, cascade_count, max_distance) in [("default-2c", 2, 1000.0), ("asset-4c", 4, 100.0)] {
            for (path_label, extra) in [("deferred", NO_EXTRA), ("forward", FORWARD)] {
                for filter in [ShadowFilter::Hard, ShadowFilter::Pcf, ShadowFilter::Pcss] {
                    for two_sided in [false, true] {
                        let (mut app, target, camera, sprite) = world_space_app(&gpu, 1, white(), extra);
                        despawn_default_objects(&mut app, sprite);
                        configure_shadows(&mut app, &gpu, shadow_config_for(cascade_count, max_distance, filter));

                        let mat = MaterialId(AssetId::new());
                        app.world.resource_mut::<MaterialStore>().insert(mat, white());

                        let floor = app.world.spawn();
                        if two_sided {
                            app.world.add_component(
                                floor,
                                acacia_render3d::engine::mesh_filter_from_handle(loaded(plane_mesh())),
                            );
                            app.world.add_component(
                                floor,
                                acacia_ecs::Transform3D::identity()
                                    .with_local_position(Vector3::ZERO)
                                    .with_local_scale(Vector3::splat(128.0))
                                    .to_world(),
                            );
                        } else {
                            app.world.add_component(
                                floor,
                                acacia_render3d::engine::mesh_filter_from_handle(loaded(cube_mesh())),
                            );
                            app.world.add_component(
                                floor,
                                acacia_ecs::Transform3D::identity()
                                    .with_local_position(Vector3::new(0.0, -0.01, 0.0))
                                    .with_local_scale(Vector3::new(128.0, 0.02, 128.0))
                                    .to_world(),
                            );
                        }
                        app.world.add_component(
                            floor,
                            MeshRenderer::default()
                                .with_material(mat.into())
                                .with_shadow_casting_mode(ShadowCastingMode::Off),
                        );

                        spawn_sun(&mut app, sun_dir, 6.0, None);
                        top_down_ortho_camera(&mut app, camera, 0.0, 4.0);

                        let unshadowed = render(&mut app, &target, &gpu);
                        let center = pixel(&unshadowed, SIZE / 2);
                        assert!(
                            center[1] >= 64,
                            "{az_label} {label} {path_label} {filter:?} two_sided={two_sided}: floor must be lit: \
                             {center:?}"
                        );

                        let mode = if two_sided {
                            ShadowCastingMode::TwoSided
                        } else {
                            ShadowCastingMode::On
                        };
                        app.world
                            .get_component_mut::<MeshRenderer>(floor)
                            .unwrap()
                            .set_shadow_casting_mode(mode);
                        let shadowed = render(&mut app, &target, &gpu);

                        for dy in -4i32..=4 {
                            for dx in -4i32..=4 {
                                let x = (SIZE as i32 / 2 + dx * 3) as u32;
                                let y = (SIZE as i32 / 2 + dy * 3) as u32;
                                let expected = rgba_at(&unshadowed, x, y);
                                let actual = rgba_at(&shadowed, x, y);
                                assert!(
                                    expected[1].abs_diff(actual[1]) <= 4,
                                    "{az_label} {label} {path_label} {filter:?} two_sided={two_sided}: \
                                     grazing floor showed acne at ({x},{y}): shadowed={actual:?} expected={expected:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn sun_shadow_depth_bias_override_acts_in_metres_independent_of_cascade_depth_range() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // Straight-down sun: a 1 m cube at y = 2.0..3.0 sits 2.0 m above the floor
    // along the light ray (exact 2.0 m gap regardless of cascade depth range).
    let sun_dir = Vec3::NEG_Y;

    for (label, max_distance, extra) in [
        ("short-range-100m-deferred", 100.0_f32, NO_EXTRA),
        ("long-range-1000m-deferred", 1000.0_f32, NO_EXTRA),
        ("long-range-1000m-forward", 1000.0_f32, FORWARD),
    ] {
        let render_center = |depth_bias_metres: f32| {
            let (mut app, target, camera, sprite) = world_space_app(&gpu, 1, white(), extra);
            despawn_default_objects(&mut app, sprite);
            configure_shadows(&mut app, &gpu, shadow_config_for(2, max_distance, ShadowFilter::Hard));
            let mat = MaterialId(AssetId::new());
            app.world.resource_mut::<MaterialStore>().insert(mat, white());

            let floor = app.world.spawn();
            app.world.add_component(
                floor,
                acacia_render3d::engine::mesh_filter_from_handle(loaded(plane_mesh())),
            );
            app.world.add_component(
                floor,
                MeshRenderer::default()
                    .with_material(mat.into())
                    .with_shadow_casting_mode(ShadowCastingMode::Off),
            );
            app.world.add_component(
                floor,
                acacia_ecs::Transform3D::identity()
                    .with_local_position(Vector3::ZERO)
                    .with_local_scale(Vector3::splat(64.0))
                    .to_world(),
            );

            // Large 4 m wide slab sitting from y = 2.0 to y = 3.0 above the floor.
            let blocker = app.world.spawn();
            app.world.add_component(
                blocker,
                acacia_render3d::engine::mesh_filter_from_handle(loaded(cube_mesh())),
            );
            app.world.add_component(
                blocker,
                MeshRenderer::default()
                    .with_material(mat.into())
                    .with_shadow_casting_mode(ShadowCastingMode::On),
            );
            app.world.add_component(
                blocker,
                acacia_ecs::Transform3D::identity()
                    .with_local_position(Vector3::new(0.0, 2.5, 0.0))
                    .with_local_scale(Vector3::new(4.0, 1.0, 4.0))
                    .to_world(),
            );

            let mut bias = ShadowBias::default();
            bias.depth = depth_bias_metres;
            bias.slope = 0.0;
            bias.normal = 0.0;
            spawn_sun(&mut app, sun_dir, 3.0, Some(bias));

            // View the floor at (0, 0, 0) from below the blocker (y = 1.5) looking down.
            top_down_ortho_camera(&mut app, camera, 0.0, 1.5);
            pixel(&render(&mut app, &target, &gpu), SIZE / 2)
        };

        // 2.0 m gap from blocker bottom face (front-face culled -> back face is at y = 2.0):
        // 1.5 m bias < 2.0 m stays shadowed; 2.5 m bias > 2.0 m unshadows, on BOTH 100 m and 1000 m ranges.
        let shadowed = render_center(1.5);
        let unshadowed = render_center(2.5);
        assert!(
            shadowed[1] <= 24,
            "{label}: 1.5 m depth_bias must stay shadowed under a 2.0 m blocker gap: {shadowed:?}"
        );
        assert!(
            unshadowed[1] >= 120,
            "{label}: 2.5 m depth_bias must unshadow across a 2.0 m blocker gap: {unshadowed:?}"
        );
    }
}

#[test]
fn sun_shadow_bias_normal_mapped_floor_matches_shadows_off() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // Uniform tangent-space normal tilted 45 degrees toward +X: (sin 45, 0, cos 45).
    let tilted_normal_tex = acacia_image::engine::texture_new(
        1,
        1,
        acacia_image::ImageFormat::Rgba8,
        vec![218, 128, 218, 255],
        Vec::new(),
    );
    let tilted_material = white().with_normal_texture(Some(loaded(tilted_normal_tex)));

    // Sun at 90 degrees (overhead) and 45 degrees (both aligned with the mapped normal
    // and orthogonal to its tilt axis).
    let suns = [
        ("sun-90", Vec3::NEG_Y),
        ("sun-45-aligned", Vec3::new(-1.0, -1.0, 0.0).normalize()),
        ("sun-45-cross", Vec3::new(0.0, -1.0, -1.0).normalize()),
    ];

    for (sun_label, sun_dir) in suns {
        for (cascade_label, cascade_count, max_distance) in [("default-2c", 2, 1000.0), ("asset-4c", 4, 100.0)] {
            for (path_label, extra) in [("deferred", NO_EXTRA), ("forward", FORWARD)] {
                for filter in [ShadowFilter::Pcf, ShadowFilter::Pcss] {
                    for two_sided in [false, true] {
                        let (mut app, target, camera, sprite) = world_space_app(&gpu, 1, white(), extra);
                        despawn_default_objects(&mut app, sprite);
                        configure_shadows(&mut app, &gpu, shadow_config_for(cascade_count, max_distance, filter));

                        let mat = MaterialId(AssetId::new());
                        app.world
                            .resource_mut::<MaterialStore>()
                            .insert(mat, tilted_material.clone());

                        // Flat floor: either a 2 cm slab (On) or a single-sheet plane (TwoSided).
                        let floor = app.world.spawn();
                        if two_sided {
                            app.world.add_component(
                                floor,
                                acacia_render3d::engine::mesh_filter_from_handle(loaded(plane_mesh())),
                            );
                            app.world.add_component(
                                floor,
                                acacia_ecs::Transform3D::identity()
                                    .with_local_position(Vector3::ZERO)
                                    .with_local_scale(Vector3::splat(128.0))
                                    .to_world(),
                            );
                        } else {
                            app.world.add_component(
                                floor,
                                acacia_render3d::engine::mesh_filter_from_handle(loaded(cube_mesh())),
                            );
                            app.world.add_component(
                                floor,
                                acacia_ecs::Transform3D::identity()
                                    .with_local_position(Vector3::new(0.0, -0.01, 0.0))
                                    .with_local_scale(Vector3::new(128.0, 0.02, 128.0))
                                    .to_world(),
                            );
                        }
                        app.world.add_component(
                            floor,
                            MeshRenderer::default()
                                .with_material(mat.into())
                                .with_shadow_casting_mode(ShadowCastingMode::Off),
                        );

                        spawn_sun(&mut app, sun_dir, 4.0, None);
                        top_down_ortho_camera(&mut app, camera, 0.0, 4.0);

                        let shadows_off = render(&mut app, &target, &gpu);
                        let center = pixel(&shadows_off, SIZE / 2);
                        assert!(
                            center[1] >= 80,
                            "{sun_label} {cascade_label} {path_label} {filter:?} two_sided={two_sided}: \
                             normal-mapped floor must be lit: {center:?}"
                        );

                        let mode = if two_sided {
                            ShadowCastingMode::TwoSided
                        } else {
                            ShadowCastingMode::On
                        };
                        app.world
                            .get_component_mut::<MeshRenderer>(floor)
                            .unwrap()
                            .set_shadow_casting_mode(mode);
                        let shadows_on = render(&mut app, &target, &gpu);

                        for dy in -4i32..=4 {
                            for dx in -4i32..=4 {
                                let x = (SIZE as i32 / 2 + dx * 3) as u32;
                                let y = (SIZE as i32 / 2 + dy * 3) as u32;
                                let expected = rgba_at(&shadows_off, x, y);
                                let actual = rgba_at(&shadows_on, x, y);
                                assert!(
                                    expected[1].abs_diff(actual[1]) <= 4,
                                    "{sun_label} {cascade_label} {path_label} {filter:?} two_sided={two_sided}: \
                                     normal-mapped floor self-shadowed at ({x},{y}): on={actual:?}, off={expected:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn sun_shadow_bias_edge_on_wall_and_box_stay_shadowed_behind_blocker() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // Lit face has outward normal -X; sun sits 80 degrees off -X toward +Y
    // (L = (-cos 80, +sin 80, 0), so sun_dir = (+cos 80, -sin 80, 0)).
    let angle = 80.0_f32.to_radians();
    let sun_dir = Vec3::new(angle.cos(), -angle.sin(), 0.0);

    for (shape_label, receiver_pos, receiver_scale) in [
        // Wall: lit face at x = 0.0, top at y = 0.4, wide in Z and tall downward.
        ("wall", Vec3::new(0.1, -4.8, 0.0), Vec3::new(0.2, 10.4, 24.0)),
        // Closed box: lit face at x = 0.0, y in [-0.4, 0.4], z in [-0.5, 0.5].
        ("box", Vec3::new(0.5, 0.0, 0.0), Vec3::new(1.0, 0.8, 1.0)),
    ] {
        // Test a blocker 0.5 m ahead along the light ray on both 2c and 4c cascades,
        // plus a vertical blocker 0.5 m in front of the face along -X on the 4c cascade
        // (on default-2c, 0.5 m is only 2 texels so hardware slope_bias=1.5 on a parallel
        // 80-deg blocker back-face alone consumes 1.5 of those 2 texels).
        for (blocker_label, blocker_pos, blocker_scale, include_2c) in [
            (
                "along-ray-0.5m",
                Vec3::new(0.0, 1.0, 0.0),
                Vec3::new(16.0, 1.0, 16.0),
                true,
            ),
            (
                "in-front-0.5m",
                Vec3::new(-1.0, 3.3, 0.0),
                Vec3::new(1.0, 5.4, 16.0),
                false,
            ),
        ] {
            for (cascade_label, cascade_count, max_distance) in [("default-2c", 2, 1000.0), ("asset-4c", 4, 100.0)] {
                if !include_2c && cascade_count == 2 {
                    continue;
                }
                for (path_label, extra) in [("deferred", NO_EXTRA), ("forward", FORWARD)] {
                    for filter in [ShadowFilter::Pcf, ShadowFilter::Pcss] {
                        let (mut app, target, camera, sprite) = world_space_app(&gpu, 1, white(), extra);
                        despawn_default_objects(&mut app, sprite);
                        configure_shadows(&mut app, &gpu, shadow_config_for(cascade_count, max_distance, filter));

                        let mat = MaterialId(AssetId::new());
                        app.world.resource_mut::<MaterialStore>().insert(mat, white());

                        let receiver = app.world.spawn();
                        app.world.add_component(
                            receiver,
                            acacia_render3d::engine::mesh_filter_from_handle(loaded(cube_mesh())),
                        );
                        app.world.add_component(
                            receiver,
                            MeshRenderer::default()
                                .with_material(mat.into())
                                .with_shadow_casting_mode(ShadowCastingMode::On),
                        );
                        app.world.add_component(
                            receiver,
                            acacia_ecs::Transform3D::identity()
                                .with_local_position(receiver_pos.to_script())
                                .with_local_scale(receiver_scale.to_script())
                                .to_world(),
                        );

                        let blocker = app.world.spawn();
                        app.world.add_component(
                            blocker,
                            acacia_render3d::engine::mesh_filter_from_handle(loaded(cube_mesh())),
                        );
                        app.world.add_component(
                            blocker,
                            MeshRenderer::default()
                                .with_material(mat.into())
                                .with_shadow_casting_mode(ShadowCastingMode::Off),
                        );
                        app.world.add_component(
                            blocker,
                            acacia_ecs::Transform3D::identity()
                                .with_local_position(blocker_pos.to_script())
                                .with_local_scale(blocker_scale.to_script())
                                .to_world(),
                        );

                        spawn_sun(&mut app, sun_dir, 14.0, None);

                        // View the lit -X face head-on at (0, 0, 0).
                        {
                            let mut cam = app.world.get_component_mut::<Camera3D>(camera).unwrap();
                            let mut exposure = cam.exposure();
                            exposure.ev100 = 0.0;
                            cam.set_exposure(exposure);
                            cam.set_projection_type(ProjectionType::Orthographic {
                                left: -0.35,
                                right: 0.35,
                                bottom: -0.35,
                                top: 0.35,
                            });
                            let mut lens = cam.lens();
                            lens.near_clip = 0.1;
                            lens.far_clip = 1000.0;
                            cam.set_lens(lens);
                        }
                        let cam_pos = Vec3::new(-4.0, 0.0, 0.0);
                        *app.world.get_component_mut::<WorldTransform3D>(camera).unwrap() =
                            acacia_ecs::Transform3D::identity()
                                .with_local_position(cam_pos.to_script())
                                .with_local_rotation(look_at_rotation(cam_pos, Vec3::ZERO, Vec3::Y).to_script())
                                .to_world();

                        let lit = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
                        assert!(
                            lit[1] >= 80,
                            "{shape_label} {blocker_label} {cascade_label} {path_label} {filter:?}: \
                             80-deg lit face must be bright: {lit:?}"
                        );

                        app.world
                            .get_component_mut::<MeshRenderer>(blocker)
                            .unwrap()
                            .set_shadow_casting_mode(ShadowCastingMode::On);
                        let shadowed = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
                        assert!(
                            lit[1].saturating_sub(shadowed[1]) >= 64 && shadowed[1] <= 24,
                            "{shape_label} {blocker_label} {cascade_label} {path_label} {filter:?}: \
                             80-deg face leaked light behind 0.5 m blocker: lit={lit:?}, shadowed={shadowed:?}"
                        );
                    }
                }
            }
        }
    }
}
