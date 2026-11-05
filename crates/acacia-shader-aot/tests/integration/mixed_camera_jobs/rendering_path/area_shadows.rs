//! Rect and disc map shadows through the shared forward/deferred lighting.

use acacia_ecs::GlobalTransform3D;
use acacia_gpu::GpuDevice;
use acacia_light3d::{DiscLight, RectLight, ShadowConfig, ShadowFilter};
use acacia_material::shadow_feature::ShadowDepthPipelineRes;
use glam::{Quat, Vec2, Vec3};

use super::super::{Extra, NO_EXTRA, SIZE, pixel, render, world_space_app};
use super::{FACE, FORWARD, face_view, shadow_occluder, white};

mod bias;
mod lifetime;

use bias::authored_slope;

#[derive(Clone, Copy, Debug)]
enum Shape {
    Rect(Vec2),
    Disc(f32),
}

fn area_light(app: &mut acacia_app::App, scene: Scene) -> acacia_ecs::Entity {
    let entity = app.world.spawn();
    match scene.shape {
        Shape::Rect(size) => app.world.add_component(
            entity,
            RectLight {
                intensity: scene.power,
                size,
                casts_shadows: scene.casts_shadows,
                ..Default::default()
            },
        ),
        Shape::Disc(radius) => app.world.add_component(
            entity,
            DiscLight {
                intensity: scene.power,
                radius,
                casts_shadows: scene.casts_shadows,
                ..Default::default()
            },
        ),
    }
    app.world.add_component(
        entity,
        GlobalTransform3D {
            position: FACE + Vec3::new(-8.0, 0.0, 8.0),
            rotation: Quat::from_rotation_y(3.0 * std::f32::consts::FRAC_PI_4 + scene.yaw),
            ..Default::default()
        },
    );
    entity
}

#[derive(Clone, Copy)]
struct Scene {
    shape: Shape,
    casts_shadows: bool,
    blocker: Option<(f32, f32)>,
    filter: ShadowFilter,
    layered: bool,
    yaw: f32,
    power: f32,
}

fn area_pixel(gpu: &GpuDevice, samples: u32, scale: f32, extra: Extra, scene: Scene) -> [u8; 4] {
    let (mut app, target, camera, _) = world_space_app(gpu, samples, white(), extra);
    face_view(&mut app, camera, 12.0);
    app.world
        .resource_mut::<acacia_render::RenderTargetSettings>()
        .render_scale = scale;
    let config = app.world.resource_mut::<ShadowConfig>();
    config.filter = scene.filter;
    config.depth_bias = 0.0001;
    if scene.layered {
        app.world
            .resource_mut::<ShadowDepthPipelineRes>()
            .spot_pipeline = None;
    }
    area_light(&mut app, scene);
    if let Some((distance, size)) = scene.blocker {
        shadow_occluder(&mut app, FACE + Vec3::new(-distance, 0.0, distance), size);
    }
    let rgba = pixel(&render(&mut app, &target, gpu), SIZE / 2);
    assert_eq!(rgba[3], 255, "the area-lit receiver must draw");
    rgba
}

fn configs() -> impl Iterator<Item = (u32, f32, Extra, bool)> {
    [1, 4].into_iter().flat_map(|samples| {
        [
            (FORWARD, 1.0),
            (FORWARD, 0.5),
            (NO_EXTRA, 1.0),
            (NO_EXTRA, 0.5),
        ]
        .into_iter()
        .flat_map(move |(extra, scale)| {
            [false, true]
                .into_iter()
                .map(move |layered| (samples, scale, extra, layered))
        })
    })
}

#[test]
fn rect_and_disc_maps_occlude_and_obey_casts_shadows() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for (samples, scale, extra, layered) in configs() {
        for shape in [Shape::Rect(Vec2::new(0.5, 0.25)), Shape::Disc(0.25)] {
            let scene = Scene {
                shape,
                casts_shadows: true,
                blocker: None,
                filter: ShadowFilter::Hard,
                layered,
                yaw: 0.0,
                power: 4000.0,
            };
            let lit = area_pixel(&gpu, samples, scale, extra, scene);
            let blocked = Scene {
                blocker: Some((4.0, 4.0)),
                ..scene
            };
            let shadow = area_pixel(&gpu, samples, scale, extra, blocked);
            let disabled = area_pixel(
                &gpu,
                samples,
                scale,
                extra,
                Scene {
                    casts_shadows: false,
                    ..blocked
                },
            );
            assert!(
                lit[1] >= shadow[1].saturating_add(64),
                "samples={samples} scale={scale} layered={layered} {shape:?}: lit={lit:?}, shadow={shadow:?}"
            );
            assert!(
                lit[1].abs_diff(disabled[1]) <= 4,
                "disabling map casting restores the lit receiver: lit={lit:?}, disabled={disabled:?}"
            );
        }
    }
}

#[test]
fn area_pcss_uses_both_rect_dimensions_and_disc_radius() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for (samples, scale, extra, layered) in configs() {
        for (small, large) in [
            (
                Shape::Rect(Vec2::splat(0.2)),
                Shape::Rect(Vec2::new(6.0, 0.2)),
            ),
            (
                Shape::Rect(Vec2::splat(0.2)),
                Shape::Rect(Vec2::new(0.2, 6.0)),
            ),
            (Shape::Disc(0.1), Shape::Disc(3.0)),
        ] {
            let scene = Scene {
                shape: small,
                casts_shadows: true,
                blocker: Some((4.0, 1.0)),
                filter: ShadowFilter::Pcss,
                layered,
                yaw: 0.0,
                power: 4000.0,
            };
            let sharp = area_pixel(&gpu, samples, scale, extra, scene);
            let sharp_lit = area_pixel(
                &gpu,
                samples,
                scale,
                extra,
                Scene {
                    blocker: None,
                    ..scene
                },
            );
            let broad = Scene {
                shape: large,
                ..scene
            };
            let soft = area_pixel(&gpu, samples, scale, extra, broad);
            let broad_lit = area_pixel(
                &gpu,
                samples,
                scale,
                extra,
                Scene {
                    blocker: None,
                    ..broad
                },
            );
            let close = area_pixel(
                &gpu,
                samples,
                scale,
                extra,
                Scene {
                    blocker: Some((1.0, 1.0)),
                    ..broad
                },
            );
            let visibility =
                |pixel: [u8; 4], lit: [u8; 4]| f32::from(pixel[1]) / f32::from(lit[1].max(1));
            assert!(
                visibility(soft, broad_lit) >= visibility(sharp, sharp_lit) + 0.15,
                "samples={samples} scale={scale} layered={layered} {small:?}->{large:?}: sharp={sharp:?}/{sharp_lit:?}, soft={soft:?}/{broad_lit:?}"
            );
            assert!(
                soft[1] >= close[1].saturating_add(8),
                "samples={samples} scale={scale} layered={layered} {large:?}: close={close:?}, far={soft:?}"
            );
            assert!(
                sharp_lit[1] >= 128 && broad_lit[1] >= 128,
                "unobstructed receivers stay lit: {sharp_lit:?}, {broad_lit:?}"
            );
        }
    }
}

#[test]
fn area_pcss_near_blocker_slope_bias_diagnostic() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let scene = Scene {
        shape: Shape::Rect(Vec2::new(6.0, 0.2)),
        casts_shadows: true,
        blocker: Some((1.0, 1.0)),
        filter: ShadowFilter::Pcss,
        layered: false,
        yaw: 0.0,
        power: 4000.0,
    };
    let mut observations = Vec::new();
    for (slope, extra) in [
        (
            1.5_f32,
            Extra {
                registries: &[],
                setup: |app| authored_slope(app, 1.5),
            },
        ),
        (
            0.0_f32,
            Extra {
                registries: &[],
                setup: |app| authored_slope(app, 0.0),
            },
        ),
    ] {
        let close = area_pixel(&gpu, 1, 1.0, extra, scene);
        let far = area_pixel(
            &gpu,
            1,
            1.0,
            extra,
            Scene {
                blocker: Some((4.0, 1.0)),
                ..scene
            },
        );
        observations.push((slope, close, far));
    }
    eprintln!("authored slope / close / far: {observations:?}");
    let (_, close, far) = observations[1];
    assert!(
        far[1] >= close[1].saturating_add(8),
        "zero-slope control retains the original near/far threshold: close={close:?}, far={far:?}"
    );
}

#[test]
fn a_central_one_metre_blocker_survives_the_default_area_projection() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for shape in [Shape::Rect(Vec2::splat(0.2)), Shape::Disc(0.1)] {
        let scene = Scene {
            shape,
            casts_shadows: true,
            blocker: None,
            filter: ShadowFilter::Hard,
            layered: true,
            yaw: 0.0,
            power: 4000.0,
        };
        let lit = area_pixel(&gpu, 1, 1.0, NO_EXTRA, scene);
        let shadow = area_pixel(
            &gpu,
            1,
            1.0,
            NO_EXTRA,
            Scene {
                blocker: Some((4.0, 1.0)),
                ..scene
            },
        );
        assert!(
            lit[1] >= shadow[1].saturating_add(64),
            "default resolution central {shape:?}: lit={lit:?}, shadow={shadow:?}"
        );
    }
}

#[test]
fn area_receivers_89_degrees_from_the_emitter_normal_keep_unshadowed_radiance() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for extra in [FORWARD, NO_EXTRA] {
        for shape in [Shape::Rect(Vec2::splat(0.2)), Shape::Disc(0.1)] {
            let scene = Scene {
                shape,
                casts_shadows: true,
                blocker: None,
                filter: ShadowFilter::Hard,
                layered: true,
                yaw: 89.0_f32.to_radians(),
                power: 40_000.0,
            };
            let lit = area_pixel(&gpu, 1, 1.0, extra, scene);
            let shadow = area_pixel(
                &gpu,
                1,
                1.0,
                extra,
                Scene {
                    blocker: Some((4.0, 1.0)),
                    ..scene
                },
            );
            // The accepted one-layer policy covers 99% of Lambertian flux.
            // This receiver is outside map coverage, while LTC emission stays.
            let unshadowed = area_pixel(
                &gpu,
                1,
                1.0,
                extra,
                Scene {
                    casts_shadows: false,
                    blocker: Some((4.0, 1.0)),
                    ..scene
                },
            );
            assert!(
                lit[1] >= 64,
                "grazing emission must remain visible: {lit:?}"
            );
            assert!(
                shadow
                    .iter()
                    .zip(unshadowed)
                    .all(|(a, b)| a.abs_diff(b) <= 4),
                "outside shadow coverage {shape:?}: mapped={shadow:?}, unshadowed={unshadowed:?}"
            );
        }
    }
}

// Aim a new coverage fixture at the actual middle pixel's biased shadow
// lookup, rather than the optical axis between the four central pixels.
fn yaw_for_sample_angle(angle: f32) -> f32 {
    let pixel_offset = 12.0 * (std::f32::consts::PI / 6.0).tan() / SIZE as f32;
    let receiver = Vec3::new(
        8.0 + pixel_offset,
        -pixel_offset,
        -8.0 + ShadowConfig::default().normal_bias,
    );
    let horizontal = Vec2::new(receiver.x, receiver.z).length();
    let offset = (angle.cos() * receiver.length() / horizontal)
        .clamp(-1.0, 1.0)
        .acos();
    receiver.x.atan2(receiver.z) + offset - 3.0 * std::f32::consts::FRAC_PI_4
}

#[test]
fn area_shadow_cone_shadows_inside_and_preserves_outside_emission() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let half_angle = 99.0_f32.sqrt().atan();
    for extra in [FORWARD, NO_EXTRA] {
        for shape in [Shape::Rect(Vec2::splat(0.2)), Shape::Disc(0.1)] {
            let scene = Scene {
                shape,
                casts_shadows: true,
                blocker: Some((4.0, 4.0)),
                filter: ShadowFilter::Hard,
                layered: true,
                yaw: yaw_for_sample_angle(half_angle - 0.35_f32.to_radians()),
                power: 4000.0,
            };
            let inside = area_pixel(&gpu, 1, 1.0, extra, scene);
            let lit = area_pixel(
                &gpu,
                1,
                1.0,
                extra,
                Scene {
                    casts_shadows: false,
                    ..scene
                },
            );
            assert!(
                lit[1] >= inside[1].saturating_add(32),
                "inside coverage {shape:?}: lit={lit:?}, shadow={inside:?}"
            );
            for filter in [ShadowFilter::Hard, ShadowFilter::Pcf, ShadowFilter::Pcss] {
                let outside = Scene {
                    filter,
                    yaw: yaw_for_sample_angle(half_angle + 0.2_f32.to_radians()),
                    ..scene
                };
                let mapped = area_pixel(&gpu, 1, 1.0, extra, outside);
                let unshadowed = area_pixel(
                    &gpu,
                    1,
                    1.0,
                    extra,
                    Scene {
                        casts_shadows: false,
                        ..outside
                    },
                );
                assert!(
                    mapped
                        .iter()
                        .zip(unshadowed)
                        .all(|(a, b)| a.abs_diff(b) <= 4),
                    "outside cone {shape:?} {filter:?}: mapped={mapped:?}, unshadowed={unshadowed:?}"
                );
            }
        }
    }
}

#[test]
fn area_filter_taps_crossing_coverage_are_lit_instead_of_clamped() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let half_angle = 99.0_f32.sqrt().atan();
    for extra in [FORWARD, NO_EXTRA] {
        for shape in [Shape::Rect(Vec2::splat(0.2)), Shape::Disc(0.1)] {
            let scene = Scene {
                shape,
                casts_shadows: true,
                blocker: Some((4.0, 4.0)),
                filter: ShadowFilter::Hard,
                layered: true,
                yaw: yaw_for_sample_angle(half_angle - 0.01_f32.to_radians()),
                power: 4000.0,
            };
            let hard = area_pixel(&gpu, 1, 1.0, extra, scene);
            let lit = area_pixel(
                &gpu,
                1,
                1.0,
                extra,
                Scene {
                    casts_shadows: false,
                    ..scene
                },
            );
            assert!(
                lit[1] >= hard[1].saturating_add(32),
                "known edge receiver must be blocked {shape:?}: lit={lit:?}, hard={hard:?}"
            );
            for filter in [ShadowFilter::Pcf, ShadowFilter::Pcss] {
                let filtered = area_pixel(&gpu, 1, 1.0, extra, Scene { filter, ..scene });
                assert!(
                    filtered[1] >= hard[1].saturating_add(8),
                    "unmapped taps must add visibility {shape:?} {filter:?}: hard={hard:?}, filtered={filtered:?}"
                );
                assert!(
                    filtered[1] <= lit[1].saturating_add(4),
                    "unmapped taps cannot exceed unshadowed radiance: filtered={filtered:?}, lit={lit:?}"
                );
            }
        }
    }
}
