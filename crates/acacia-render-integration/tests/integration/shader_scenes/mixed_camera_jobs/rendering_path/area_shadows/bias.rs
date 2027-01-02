use super::*;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Color, Vector3};

use acacia_ecs::Active;
use acacia_light3d::SpotLight3D;
use acacia_render3d::MeshRenderer;

pub(super) fn authored_slope(app: &mut acacia_app::App, slope_bias: f32) {
    (FORWARD.setup)(app);
    let gpu = app.world.resource::<GpuDevice>().clone();
    let mut config = app.world.resource::<ShadowConfig>().clone();
    config.slope_bias = slope_bias;
    let model_layout = app.world.resource::<ShadowDepthPipelineRes>().model_bg_layout;
    let shaders = app
        .world
        .resource::<acacia_shader::ShaderVariantCache>()
        .library()
        .clone();
    let mut buffers = app.world.remove_resource::<acacia_gpu::BufferStore>().unwrap();
    let pipeline = ShadowDepthPipelineRes::new(
        &gpu,
        &shaders,
        &mut buffers,
        &app.world.resource::<acacia_gpu::BindGroupStore>(),
        model_layout,
        &config,
    )
    .unwrap();
    app.world.insert_resource(acacia_light3d::shadow::ShadowUniformBuffer {
        buffer: pipeline.shadow_uniform_buffer,
    });
    app.world.insert_resource(pipeline);
    app.world.insert_resource(buffers);
    app.world.insert_resource(config);
}

fn thin_pixels(
    gpu: &GpuDevice,
    extra: Extra,
    shape: Shape,
    filter: ShadowFilter,
    layered: bool,
    casts_shadows: bool,
) -> Vec<[u8; 4]> {
    let (mut app, target, camera, _) = world_space_app(gpu, 1, white(), extra);
    face_view(&mut app, camera, 12.0);
    let mut receivers = 0;
    app.world
        .query_each_mut::<(&MeshRenderer, &mut WorldTransform3D), Active, ()>(|(_, mut transform)| {
            *transform = acacia_ecs::engine::world_transform_3d(
                transform.position().to_glam().with_z(FACE.z - 0.01),
                transform.rotation().to_glam(),
                transform.scale().to_glam().with_z(0.02),
            );
            receivers += 1;
        });
    assert_eq!(receivers, 1);
    let mut config = app.world.resource_mut::<ShadowConfig>();
    config.filter = filter;
    if layered {
        app.world.resource_mut::<ShadowDepthPipelineRes>().point_cube_pipeline = None;
    }
    area_light(
        &mut app,
        Scene {
            shape,
            casts_shadows,
            blocker: None,
            filter,
            layered,
            yaw: 0.0,
            power: 4000.0,
        },
    );
    let pixels = render(&mut app, &target, gpu);
    [24, 28, 31, 32, 35, 39]
        .into_iter()
        .map(|x| pixel(&pixels, x))
        .collect()
}

#[test]
fn area_bias_keeps_thin_oblique_receivers_lit() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for extra in [FORWARD, NO_EXTRA] {
        for layered in [false, true] {
            for shape in [
                Shape::Rect(Vec2::new(6.0, 0.2)),
                Shape::Rect(Vec2::new(0.2, 6.0)),
                Shape::Disc(3.0),
            ] {
                for filter in [ShadowFilter::Hard, ShadowFilter::Pcf, ShadowFilter::Pcss] {
                    let unshadowed = thin_pixels(&gpu, extra, shape, filter, layered, false);
                    let mapped = thin_pixels(&gpu, extra, shape, filter, layered, true);
                    for (index, (lit, shadow)) in unshadowed.into_iter().zip(mapped).enumerate() {
                        assert_eq!(lit[3], 255);
                        assert_eq!(shadow[3], 255);
                        assert!(lit[1] >= 128, "unobstructed receiver must draw lit: {lit:?}");
                        assert!(
                            lit.iter().zip(shadow).all(|(a, b)| a.abs_diff(b) <= 4),
                            "thin receiver self-shadow {shape:?} {filter:?} layered={layered} pixel={index}: lit={lit:?}, mapped={shadow:?}"
                        );
                    }
                }
            }
        }
    }
}

fn sloped_blocker_pixel(gpu: &GpuDevice, slope_bias: f32) -> [u8; 4] {
    let extra = Extra {
        registries: &[],
        setup: |app| (FORWARD.setup)(app),
    };
    let (mut app, target, camera, _) = world_space_app(gpu, 1, white(), extra);
    authored_slope(&mut app, slope_bias);
    face_view(&mut app, camera, 12.0);
    app.world.resource_mut::<ShadowConfig>().filter = ShadowFilter::Pcss;
    area_light(
        &mut app,
        Scene {
            shape: Shape::Rect(Vec2::new(6.0, 0.2)),
            casts_shadows: true,
            blocker: None,
            filter: ShadowFilter::Pcss,
            layered: false,
            yaw: 0.0,
            power: 4000.0,
        },
    );
    // Rotate the blocker 45 degrees so its faces are oblique to the axis-aligned
    // cube shadow map faces and carry a nonzero hardware depth slope.
    let blocker = shadow_occluder(&mut app, FACE + Vec3::new(-1.0, 0.0, 1.0), 1.0);
    {
        let mut transform = app.world.get_component_mut::<WorldTransform3D>(blocker).unwrap();
        *transform = acacia_ecs::engine::world_transform_3d(
            transform.position().to_glam(),
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_4),
            transform.scale().to_glam(),
        );
    }
    let rgba = pixel(&render(&mut app, &target, gpu), SIZE / 2);
    assert_eq!(
        rgba[3], 255,
        "authored slope {slope_bias} must draw the receiver: {rgba:?}"
    );
    rgba
}

#[test]
fn area_bias_preserves_authored_slope_control() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let pixels = [0.0_f32, 1.5, 40.0]
        .into_iter()
        .map(|slope| (slope, sloped_blocker_pixel(&gpu, slope)))
        .collect::<Vec<_>>();
    let zero = pixels[0].1;
    let default = pixels[1].1;
    let high = pixels[2].1;
    assert!(
        zero[1].abs_diff(default[1]) <= 4,
        "default preserves the close blocker: {pixels:?}"
    );
    assert!(
        high[1] >= default[1].saturating_add(8),
        "authored slope still moves the shadow: {pixels:?}"
    );
}

fn mixed_pixel(gpu: &GpuDevice, extra: Extra, layered: bool, spot: bool, area: bool, blocked: bool) -> [u8; 4] {
    let (mut app, target, camera, _) = world_space_app(gpu, 1, white(), extra);
    face_view(&mut app, camera, 12.0);
    let mut config = app.world.resource_mut::<ShadowConfig>();
    config.filter = ShadowFilter::Pcss;
    if layered {
        let mut pipeline = app.world.resource_mut::<ShadowDepthPipelineRes>();
        pipeline.spot_pipeline = None;
        pipeline.point_cube_pipeline = None;
    }
    if spot {
        let entity = app.world.spawn();
        app.world.add_component(
            entity,
            SpotLight3D::default()
                .with_color(Color::RED)
                .unwrap()
                .with_intensity(4000.0)
                .unwrap()
                .with_range(30.0)
                .unwrap()
                .with_source_radius(0.0)
                .unwrap()
                .with_casts_shadows(true),
        );
        app.world.add_component(
            entity,
            acacia_ecs::Transform3D::identity()
                .with_local_position((FACE + Vec3::new(-8.0, 0.0, 8.0)).to_script())
                .with_local_rotation(Quat::from_rotation_y(3.0 * std::f32::consts::FRAC_PI_4).to_script())
                .to_world(),
        );
    }
    if area {
        let entity = area_light(
            &mut app,
            Scene {
                shape: Shape::Rect(Vec2::new(6.0, 0.2)),
                casts_shadows: true,
                blocker: None,
                filter: ShadowFilter::Pcss,
                layered,
                yaw: 0.0,
                power: 4000.0,
            },
        );
        app.world
            .get_component_mut::<RectLight>(entity)
            .unwrap()
            .set_color(Color::GREEN)
            .unwrap();
    }
    if blocked {
        shadow_occluder(&mut app, FACE + Vec3::new(-1.0, 0.0, 1.0), 1.0);
    }
    let result = pixel(&render(&mut app, &target, gpu), SIZE / 2);
    assert_eq!(result[3], 255);
    result
}

#[test]
fn mixed_spot_area_windows_preserve_each_light_shadow() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for extra in [FORWARD, NO_EXTRA] {
        for layered in [false, true] {
            let mut lit = [0; 4];
            for blocked in [false, true] {
                let spot = mixed_pixel(&gpu, extra, layered, true, false, blocked);
                let area = mixed_pixel(&gpu, extra, layered, false, true, blocked);
                let both = mixed_pixel(&gpu, extra, layered, true, true, blocked);
                assert!(
                    both[0].abs_diff(spot[0]) <= 4 && both[1].abs_diff(area[1]) <= 4,
                    "mixed window changed a light layered={layered} blocked={blocked}: spot={spot:?}, area={area:?}, both={both:?}"
                );
                if blocked {
                    assert!(
                        lit[0] >= both[0].saturating_add(64) && lit[1] >= both[1].saturating_add(64),
                        "both lights retain close shadows: lit={lit:?}, blocked={both:?}"
                    );
                } else {
                    assert!(both[0] >= 128 && both[1] >= 128, "both lights draw: {both:?}");
                    lit = both;
                }
            }
        }
    }
}

fn look_at_rotation(from: Vec3, to: Vec3, up_hint: Vec3) -> Quat {
    let forward = (to - from).normalize();
    let right = forward.cross(up_hint).normalize();
    let up = right.cross(forward);
    Quat::from_mat3(&glam::Mat3::from_cols(-right, up, forward))
}

fn rgba_at(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
    let start = ((y * SIZE + x) * 4) as usize;
    pixels[start..start + 4].try_into().unwrap()
}

fn despawn_default_objects(app: &mut acacia_app::App, sprite: acacia_core::Entity) {
    let mut box_entity = None;
    app.world
        .query_each::<(acacia_core::Entity, &WorldTransform3D, &MeshRenderer), Active, ()>(|(entity, transform, _)| {
            if (transform.position().to_glam() - Vec3::new(-16.0, 0.0, 10.0)).length() < 0.01 {
                box_entity = Some(entity);
            }
        });
    if let Some(entity) = box_entity {
        app.world.despawn(entity);
    }
    app.world.despawn(sprite);
}

fn spawn_area_bias_light(
    app: &mut acacia_app::App,
    shape: Shape,
    position: Vec3,
    target: Vec3,
    distance: f32,
) -> acacia_core::Entity {
    let entity = app.world.spawn();
    let dir = (target - position).normalize();
    let rot = Quat::from_rotation_arc(Vec3::Z, dir);
    match shape {
        Shape::Rect(size) => {
            let area = (size.x * size.y).max(0.01);
            let nits = (0.25 * distance * distance / area).max(20.0);
            app.world.add_component(
                entity,
                RectLight::default()
                    .with_intensity(nits)
                    .unwrap()
                    .with_size(size.to_script())
                    .unwrap()
                    .with_casts_shadows(true),
            );
        }
        Shape::Disc(radius) => {
            let area = (std::f32::consts::PI * radius * radius).max(0.01);
            let nits = (0.25 * distance * distance / area).max(20.0);
            app.world.add_component(
                entity,
                DiscLight::default()
                    .with_intensity(nits)
                    .unwrap()
                    .with_radius(radius)
                    .unwrap()
                    .with_casts_shadows(true),
            );
        }
    }
    app.world.add_component(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(position.to_script())
            .with_local_rotation(rot.to_script())
            .to_world(),
    );
    entity
}

#[test]
fn area_shadow_bias_keeps_contact_edge_tight_and_lit_side_acne_free_across_distances_and_filters() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shapes = [Shape::Rect(Vec2::splat(0.16)), Shape::Disc(0.08)];
    let distances = [2.5_f32, 6.0, 12.0];
    let filters = [ShadowFilter::Hard, ShadowFilter::Pcf, ShadowFilter::Pcss];

    for shape in shapes {
        for distance in distances {
            for filter in filters {
                let (mut app, target, camera, sprite) = world_space_app(&gpu, 1, white(), NO_EXTRA);
                despawn_default_objects(&mut app, sprite);
                {
                    let mut cam = app
                        .world
                        .get_component_mut::<acacia_render3d::Camera3D>(camera)
                        .unwrap();
                    let mut exposure = cam.exposure();
                    exposure.ev100 = 0.0;
                    cam.set_exposure(exposure).unwrap();
                }
                // Keep ShadowConfig::default() biases untouched; vary only filter.
                app.world.resource_mut::<ShadowConfig>().filter = filter;

                let mat = acacia_render3d::MaterialId(acacia_core::AssetId::new());
                app.world
                    .resource_mut::<acacia_material::MaterialStore>()
                    .insert(mat, white());

                let floor = app.world.spawn();
                app.world.add_component(
                    floor,
                    acacia_render3d::engine::mesh_filter_from_handle(super::super::super::loaded(
                        acacia_mesh::primitives::plane_mesh(),
                    )),
                );
                app.world.add_component(
                    floor,
                    MeshRenderer::default()
                        .with_material(mat.into())
                        .with_shadow_casting_mode(acacia_core::ShadowCastingMode::Off),
                );
                app.world.add_component(
                    floor,
                    acacia_ecs::Transform3D::identity()
                        .with_local_position(Vector3::ZERO)
                        .with_local_scale(Vector3::splat(128.0))
                        .to_world(),
                );

                // Closed 1 m cube resting flush on y = 0 (x in [-0.5, 0.5], y in [0, 1]).
                let box_entity = app.world.spawn();
                app.world.add_component(
                    box_entity,
                    acacia_render3d::engine::mesh_filter_from_handle(super::super::super::loaded(
                        acacia_mesh::primitives::cube_mesh(),
                    )),
                );
                app.world.add_component(
                    box_entity,
                    MeshRenderer::default()
                        .with_material(mat.into())
                        .with_shadow_casting_mode(acacia_core::ShadowCastingMode::Off),
                );
                app.world.add_component(
                    box_entity,
                    acacia_ecs::Transform3D::identity()
                        .with_local_position(Vector3::new(0.0, 0.5, 0.0))
                        .with_local_scale(Vector3::ONE)
                        .to_world(),
                );

                let box_center = Vec3::new(0.0, 0.5, 0.0);
                let light_pos = box_center + Vec3::new(-0.8 * distance, 0.6 * distance, 0.0);
                spawn_area_bias_light(&mut app, shape, light_pos, box_center, distance);

                // 1. Lit -X face of the closed box: zero shadow acne at default biases.
                let lit_cam_pos = Vec3::new(-2.2, 0.6, 0.8);
                *app.world.get_component_mut::<WorldTransform3D>(camera).unwrap() = acacia_ecs::Transform3D::identity()
                    .with_local_position(lit_cam_pos.to_script())
                    .with_local_rotation(look_at_rotation(lit_cam_pos, Vec3::new(-0.5, 0.5, 0.0), Vec3::Y).to_script())
                    .to_world();
                let lit_face_off = render(&mut app, &target, &gpu);
                let lit_face_center = pixel(&lit_face_off, SIZE / 2);
                assert!(
                    lit_face_center[1] >= 80,
                    "{shape:?} d={distance} {filter:?}: lit face must be bright: {lit_face_center:?}"
                );

                app.world
                    .get_component_mut::<MeshRenderer>(box_entity)
                    .unwrap()
                    .set_shadow_casting_mode(acacia_core::ShadowCastingMode::On);
                let lit_face_on = render(&mut app, &target, &gpu);
                for dy in -2i32..=2 {
                    for dx in -2i32..=2 {
                        let x = (SIZE as i32 / 2 + dx * 3) as u32;
                        let y = (SIZE as i32 / 2 + dy * 3) as u32;
                        let expected = rgba_at(&lit_face_off, x, y);
                        let actual = rgba_at(&lit_face_on, x, y);
                        assert!(
                            expected[1].abs_diff(actual[1]) <= 4,
                            "{shape:?} d={distance} {filter:?}: lit box face showed acne at ({x},{y}): \
                             On={actual:?} Off={expected:?}"
                        );
                    }
                }

                // 2. Contact edge and full shadow behind x = +0.5.
                *app.world.get_component_mut::<WorldTransform3D>(camera).unwrap() = acacia_ecs::Transform3D::identity()
                    .with_local_position(Vector3::new(0.5, 4.0, 0.0))
                    .with_local_rotation(
                        (Quat::from_rotation_y(std::f32::consts::PI)
                            * Quat::from_rotation_x(std::f32::consts::FRAC_PI_2))
                        .to_script(),
                    )
                    .to_world();
                app.world
                    .get_component_mut::<MeshRenderer>(box_entity)
                    .unwrap()
                    .set_shadow_casting_mode(acacia_core::ShadowCastingMode::Off);
                let floor_lit = render(&mut app, &target, &gpu);

                app.world
                    .get_component_mut::<MeshRenderer>(box_entity)
                    .unwrap()
                    .set_shadow_casting_mode(acacia_core::ShadowCastingMode::On);
                let floor_shadowed = render(&mut app, &target, &gpu);

                let edge_x = 32;
                let edge_lit = pixel(&floor_lit, edge_x)[1];
                let edge_dark = pixel(&floor_shadowed, edge_x)[1];
                let pcf_radius_px = ((2.0 * (2.0 * distance / 256.0)) / 0.6 / 0.072).ceil() as u32;
                let umbra_x = edge_x + pcf_radius_px;
                let umbra_lit = pixel(&floor_lit, umbra_x)[1];
                let umbra_dark = pixel(&floor_shadowed, umbra_x)[1];
                let mid_lit = pixel(&floor_lit, 40)[1];
                let mid_dark = pixel(&floor_shadowed, 40)[1];
                assert!(
                    edge_lit >= 80,
                    "{shape:?} d={distance} {filter:?}: floor at x={edge_x} must be lit: {edge_lit}"
                );
                if filter == ShadowFilter::Pcf {
                    assert!(
                        edge_lit.saturating_sub(edge_dark) >= 36,
                        "{shape:?} d={distance} {filter:?}: PCF contact edge at x={edge_x} leaked light: \
                         lit={edge_lit}, shadowed={edge_dark}"
                    );
                    assert!(
                        umbra_lit.saturating_sub(umbra_dark) >= 80 && umbra_dark <= 16,
                        "{shape:?} d={distance} {filter:?}: PCF umbra at x={umbra_x} leaked light: \
                         lit={umbra_lit}, shadowed={umbra_dark}"
                    );
                } else {
                    assert!(
                        edge_lit.saturating_sub(edge_dark) >= 80 && edge_dark <= 16,
                        "{shape:?} d={distance} {filter:?}: contact edge at x={edge_x} leaked light: \
                         lit={edge_lit}, shadowed={edge_dark}"
                    );
                }
                assert!(
                    mid_lit.saturating_sub(mid_dark) >= 80 && mid_dark <= 16,
                    "{shape:?} d={distance} {filter:?}: shadow body at x=40 missing: \
                     lit={mid_lit}, shadowed={mid_dark}"
                );
            }
        }
    }
}

#[test]
fn area_shadow_bias_has_no_acne_on_grazing_angle_floor_across_distances_and_filters() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shapes = [Shape::Rect(Vec2::splat(0.16)), Shape::Disc(0.08)];
    let distances = [2.5_f32, 6.0, 12.0];
    let filters = [ShadowFilter::Hard, ShadowFilter::Pcf, ShadowFilter::Pcss];
    let elevation = 12.0_f32.to_radians();

    for shape in shapes {
        for distance in distances {
            for filter in filters {
                for two_sided in [false, true] {
                    let (mut app, target, camera, sprite) = world_space_app(&gpu, 1, white(), NO_EXTRA);
                    despawn_default_objects(&mut app, sprite);
                    {
                        let mut cam = app
                            .world
                            .get_component_mut::<acacia_render3d::Camera3D>(camera)
                            .unwrap();
                        let mut exposure = cam.exposure();
                        exposure.ev100 = 0.0;
                        cam.set_exposure(exposure).unwrap();
                    }
                    app.world.resource_mut::<ShadowConfig>().filter = filter;

                    let mat = acacia_render3d::MaterialId(acacia_core::AssetId::new());
                    app.world
                        .resource_mut::<acacia_material::MaterialStore>()
                        .insert(mat, white());

                    let floor = app.world.spawn();
                    if two_sided {
                        app.world.add_component(
                            floor,
                            acacia_render3d::engine::mesh_filter_from_handle(super::super::super::loaded(
                                acacia_mesh::primitives::plane_mesh(),
                            )),
                        );
                        app.world.add_component(
                            floor,
                            acacia_ecs::Transform3D::identity()
                                .with_local_position(Vector3::ZERO)
                                .with_local_scale(Vector3::splat(64.0))
                                .to_world(),
                        );
                    } else {
                        app.world.add_component(
                            floor,
                            acacia_render3d::engine::mesh_filter_from_handle(super::super::super::loaded(
                                acacia_mesh::primitives::cube_mesh(),
                            )),
                        );
                        app.world.add_component(
                            floor,
                            acacia_ecs::Transform3D::identity()
                                .with_local_position(Vector3::new(0.0, -0.01, 0.0))
                                .with_local_scale(Vector3::new(64.0, 0.02, 64.0))
                                .to_world(),
                        );
                    }
                    app.world.add_component(
                        floor,
                        MeshRenderer::default()
                            .with_material(mat.into())
                            .with_shadow_casting_mode(acacia_core::ShadowCastingMode::Off),
                    );

                    let light_pos = Vec3::new(-distance * elevation.cos(), distance * elevation.sin(), 0.0);
                    spawn_area_bias_light(&mut app, shape, light_pos, Vec3::ZERO, distance * 2.0);

                    *app.world.get_component_mut::<WorldTransform3D>(camera).unwrap() =
                        acacia_ecs::Transform3D::identity()
                            .with_local_position(Vector3::new(0.0, 3.0, 0.0))
                            .with_local_rotation(
                                (Quat::from_rotation_y(std::f32::consts::PI)
                                    * Quat::from_rotation_x(std::f32::consts::FRAC_PI_2))
                                .to_script(),
                            )
                            .to_world();

                    let unshadowed = render(&mut app, &target, &gpu);
                    let center = pixel(&unshadowed, SIZE / 2);
                    assert!(
                        center[1] >= 64,
                        "{shape:?} d={distance} {filter:?} two_sided={two_sided}: floor must be lit: {center:?}"
                    );

                    let mode = if two_sided {
                        acacia_core::ShadowCastingMode::TwoSided
                    } else {
                        acacia_core::ShadowCastingMode::On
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
                                "{shape:?} d={distance} {filter:?} two_sided={two_sided}: \
                                 grazing floor showed acne at ({x},{y}): shadowed={actual:?} expected={expected:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}
