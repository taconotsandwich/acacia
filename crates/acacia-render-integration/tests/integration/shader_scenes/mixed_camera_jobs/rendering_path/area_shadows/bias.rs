use super::*;
use acacia_core::Color;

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
                transform.position().with_z(FACE.z - 0.01),
                transform.rotation(),
                transform.scale().with_z(0.02),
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
            transform.position(),
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_4),
            transform.scale(),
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
                .with_local_position(FACE + Vec3::new(-8.0, 0.0, 8.0))
                .with_local_rotation(Quat::from_rotation_y(3.0 * std::f32::consts::FRAC_PI_4))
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
