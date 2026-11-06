//! Rect and disc lights shade a PBR wall on the forward and deferred paths
//! through the light clusters as the light integrated over their area
//! does, from in front of the camera and from behind it, and light nothing
//! behind them.

use std::collections::HashMap;

use glam::DVec3;

use super::compare::{Allowance, Tally, direct, probes};
use super::lamps::{FINISHES, Finish, Lamp, lamps, turned_away};
use super::reference::reflected;
use super::scene::{LitScene, SIZE, configs, eye, shader_library, wall_point};

/// How far the GPU may stray from the reference. The software adapter
/// strays under 2% of the reference; the rest is headroom for other
/// adapters' filtering of the LTC table.
const ALLOWANCE: Allowance = Allowance {
    relative: 0.05,
    of_peak: 0.01,
    floor: 0.05,
};

/// The most a light facing away from the wall may add to it, in nits.
const BEHIND: f32 = 1e-3;

/// What the reference says `lamp` adds at each of the probed pixels of a
/// `width` x `height` frame.
fn reference(lamp: &Lamp, finish: &Finish, width: u32, height: u32) -> Vec<DVec3> {
    let emitter = lamp.emitter();
    let surface = finish.surface();
    let eye = eye().as_dvec3();
    probes(width, height)
        .map(|(x, y)| {
            let point = wall_point(x, y, width, height).as_dvec3();
            reflected(
                &emitter,
                &surface,
                point,
                DVec3::Z,
                (eye - point).normalize(),
            )
        })
        .collect()
}

#[test]
fn rect_and_disc_lights_shade_pbr_surfaces_as_their_integrated_area() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = shader_library(&gpu);
    let lamps = lamps();
    let away = turned_away();
    let mut references = HashMap::new();
    let mut tally = Tally::default();
    for config in configs() {
        let mut scene = LitScene::new(&gpu, &shaders, config);
        scene.without_temporal_accumulation();
        for finish in &FINISHES {
            scene.paint(finish.material());
            let unlit = scene.render();
            let (width, height) = (unlit.width, unlit.height);
            let scaled = (SIZE as f32 * config.scale) as u32;
            assert_eq!(
                (width, height),
                (scaled, scaled),
                "{config}: hdr follows the render scale"
            );
            for (index, lamp) in lamps.iter().enumerate() {
                let light = lamp.spawn(&mut scene);
                let lit = scene.render();
                scene.despawn(light);
                let want = references
                    .entry((width, index, finish.name))
                    .or_insert_with(|| reference(lamp, finish, width, height));
                tally.check(
                    (lamp.name, finish.name),
                    config,
                    &lit,
                    &unlit,
                    want,
                    ALLOWANCE,
                );
            }
            let light = away.spawn(&mut scene);
            let lit = scene.render();
            scene.despawn(light);
            let behind = probes(width, height)
                .map(|(x, y)| direct(&lit, &unlit, x, y).abs().max_element())
                .fold(0.0, f32::max);
            if behind > BEHIND {
                tally.fail(format!(
                    "{} on {}, {config}: lights the wall by up to {behind} nits",
                    away.name, finish.name
                ));
            }
        }
    }
    tally.conclude();
}

fn iris_material(
    model: acacia_material::ShadingModel,
    tilted: bool,
    black: bool,
) -> acacia_material::PbrMaterial {
    use crate::render2d_frame::loaded;
    use acacia_image::{ImageFormat, Texture};

    let color = if black { 0.0 } else { 0.5 };
    acacia_material::PbrMaterial {
        base_color: [color, color, color, 1.0],
        roughness: 1.0,
        shading_model: model,
        clearcoat_normal_texture: tilted.then(|| {
            loaded(Texture {
                width: 1,
                height: 1,
                format: ImageFormat::Rgba8,
                data: vec![238, 128, 191, 255],
                mips: Vec::new(),
            })
        }),
        ..Default::default()
    }
}

/// The light alone at the wall's centre, in physical luminance. Subtracting
/// the unlit frame removes ambient lighting from the iris comparison.
fn centre_light(
    scene: &mut LitScene,
    lamp: &Lamp,
    material: acacia_material::PbrMaterial,
) -> glam::Vec3 {
    scene.paint(material);
    let unlit = scene.render();
    let entity = lamp.spawn(scene);
    let lit = scene.render();
    scene.despawn(entity);
    direct(&lit, &unlit, lit.width / 2, lit.height / 2)
}

/// An iris tilted sixty degrees gathers less light from these emitters,
/// while its cornea remains fixed. Black Eyes isolate cornea reflection;
/// Standard materials must ignore the unused iris normal texture.
#[test]
fn eye_iris_normal_changes_area_diffuse_without_changing_cornea() {
    use acacia_material::ShadingModel::{Eye, Standard};
    use acacia_render::RenderingPath;

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = shader_library(&gpu);
    let mut forward = HashMap::new();
    let mut failures = Vec::new();
    let mut least_reduction = 1.0_f32;
    for config in configs() {
        let mut scene = LitScene::new(&gpu, &shaders, config);
        scene.without_temporal_accumulation();
        for lamp in &lamps()[..2] {
            let values = [
                centre_light(&mut scene, lamp, iris_material(Eye, false, false)),
                centre_light(&mut scene, lamp, iris_material(Eye, true, false)),
                centre_light(&mut scene, lamp, iris_material(Eye, false, true)),
                centre_light(&mut scene, lamp, iris_material(Eye, true, true)),
                centre_light(&mut scene, lamp, iris_material(Standard, false, false)),
                centre_light(&mut scene, lamp, iris_material(Standard, true, false)),
            ];
            let [
                plain,
                tilted,
                cornea,
                tilted_cornea,
                standard,
                tilted_standard,
            ] = values;
            let plain_diffuse = plain.y - cornea.y;
            let tilted_diffuse = tilted.y - tilted_cornea.y;
            let reduction = (plain_diffuse - tilted_diffuse) / plain_diffuse;
            least_reduction = least_reduction.min(reduction);
            if plain_diffuse <= 1.0 || reduction < 0.15 {
                failures.push(format!(
                    "{} {config}: iris diffuse {plain_diffuse} -> {tilted_diffuse} nits, reduction {reduction}; want at least 15%",
                    lamp.name
                ));
            }
            for (label, actual, expected) in [
                ("cornea", tilted_cornea, cornea),
                ("Standard", tilted_standard, standard),
            ] {
                let tolerance = 0.002 + expected.abs().max_element() * 0.005;
                if (actual - expected).abs().max_element() > tolerance {
                    failures.push(format!(
                        "{} {config}: {label} changed from {expected:?} to {actual:?}",
                        lamp.name
                    ));
                }
            }
            let key = (config.samples, config.scale.to_bits(), lamp.name);
            if config.path == RenderingPath::Forward {
                forward.insert(key, values);
            } else {
                for (index, (actual, expected)) in values.iter().zip(forward[&key]).enumerate() {
                    let tolerance = 0.05 + expected.abs().max_element() * 0.05;
                    if (*actual - expected).abs().max_element() > tolerance {
                        failures.push(format!(
                            "{} {config}: material {index} is {actual:?}, forward {expected:?}",
                            lamp.name
                        ));
                    }
                }
            }
        }
    }
    eprintln!("least iris diffuse reduction: {least_reduction}");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn area_superposition_materials() -> [(&'static str, acacia_material::PbrMaterial); 3] {
    use acacia_material::{Clearcoat, Hair, ShadingModel};

    let mut coated = FINISHES[0].material();
    coated.set_clearcoat(Clearcoat {
        factor: 0.7,
        roughness: 0.2,
        ..Default::default()
    });
    let mut hair = FINISHES[0].material();
    hair.shading_model = ShadingModel::Hair;
    hair.set_hair(Hair {
        scatter: 0.5,
        ..Default::default()
    });
    [
        ("coat", coated),
        ("hair", hair),
        ("eye", iris_material(ShadingModel::Eye, true, false)),
    ]
}

#[test]
fn coat_hair_and_eye_area_lights_add_their_individual_hdr_contributions() {
    use acacia_ecs::GlobalTransform3D;
    use acacia_light3d::PointLight3D;
    use acacia_render::FrameTarget;
    use glam::Vec3;

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = shader_library(&gpu);
    let lamps = lamps();
    let materials = area_superposition_materials();
    let point = |scene: &mut LitScene| {
        scene.spawn(
            PointLight3D {
                color: Vec3::new(0.3, 0.6, 1.0),
                intensity: 100.0,
                casts_shadows: false,
                ..Default::default()
            },
            GlobalTransform3D {
                position: Vec3::new(0.1, 0.4, 1.2),
                ..Default::default()
            },
        )
    };
    let render = |scene: &mut LitScene| {
        let frame = scene.render();
        scene
            .world_mut()
            .resource::<FrameTarget>()
            .render_result()
            .expect("the superposition frame must actually render");
        frame
    };
    for config in configs() {
        let mut scene = LitScene::new(&gpu, &shaders, config);
        scene.without_temporal_accumulation();
        for (label, material) in &materials {
            scene.paint(material.clone());
            let unlit = render(&mut scene);
            for (x, y) in probes(unlit.width, unlit.height) {
                let rgba = unlit.rgba(x, y);
                assert!(rgba.is_finite(), "{config} {label}: finite baseline HDR");
                assert_eq!(rgba.w, 1.0, "{config} {label}: baseline foreground");
            }
            let mut individual = Vec::with_capacity(3);
            for lamp in &lamps[..2] {
                let entity = lamp.spawn(&mut scene);
                individual.push(render(&mut scene));
                scene.despawn(entity);
            }
            let entity = point(&mut scene);
            individual.push(render(&mut scene));
            scene.despawn(entity);
            let entities = [
                lamps[0].spawn(&mut scene),
                lamps[1].spawn(&mut scene),
                point(&mut scene),
            ];
            let combined = render(&mut scene);
            for entity in entities {
                scene.despawn(entity);
            }
            assert!(unlit.pre_exposure.is_finite() && unlit.pre_exposure > 0.0);
            for frame in individual.iter().chain(std::iter::once(&combined)) {
                assert_eq!((frame.width, frame.height), (unlit.width, unlit.height));
                assert_eq!(
                    frame.pre_exposure, unlit.pre_exposure,
                    "{config} {label}: fixed exposure"
                );
                let mut peak = 0.0_f32;
                for (x, y) in probes(frame.width, frame.height) {
                    assert_eq!(frame.rgba(x, y).w, 1.0, "{config} {label}: foreground");
                    let value = direct(frame, &unlit, x, y);
                    assert!(value.is_finite(), "{config} {label}: finite light");
                    peak = peak.max(value.max_element());
                }
                assert!(
                    peak > 0.01,
                    "{config} {label}: each real emitter must contribute"
                );
            }
            for (x, y) in probes(combined.width, combined.height) {
                let expected = individual
                    .iter()
                    .map(|frame| direct(frame, &unlit, x, y))
                    .sum::<Vec3>();
                let actual = direct(&combined, &unlit, x, y);
                let tolerance = Vec3::splat(0.002) + expected.abs() * 0.005;
                assert!(
                    (actual - expected).abs().cmple(tolerance).all(),
                    "{config} {label} ({x},{y}): combined {actual:?}, individual sum {expected:?}"
                );
            }
        }
    }
}

/// Isolate Lambert diffuse from the identical dielectric specular lobe,
/// then compare it with the independent area quadrature in world space.
fn rotated_diffuse_reference(lamp: &Lamp, rotation: glam::Quat) -> DVec3 {
    use super::reference::Surface;

    let point = (rotation * wall_point(SIZE / 2, SIZE / 2, SIZE, SIZE)).as_dvec3();
    let normal = (rotation * glam::Vec3::Z).as_dvec3();
    let view = ((rotation * eye()).as_dvec3() - point).normalize();
    let white = Surface {
        base: DVec3::splat(0.5),
        metallic: 0.0,
        roughness: 1.0,
    };
    let black = Surface {
        base: DVec3::ZERO,
        ..white
    };
    let emitter = lamp.emitter();
    let ratio = (emitter.position - point).length() / f64::from(lamp.range());
    let window = (1.0 - ratio.powi(4)).clamp(0.0, 1.0).powi(2);
    (reflected(&emitter, &white, point, normal, view)
        - reflected(&emitter, &black, point, normal, view))
        * window
}

#[test]
fn diffuse_area_integral_preserves_rotated_front_and_horizon_receivers() {
    use acacia_material::ShadingModel::Standard;
    use acacia_render::{FrameTarget, RenderingPath};
    use glam::{EulerRot, Quat, Vec3};

    for (backend, gpu) in [
        ("linked", acacia_gpu_test_support::linked_gpu()),
        (
            "portable",
            crate::render3d_bindings::render3d::portable_gpu(),
        ),
    ] {
        let Some(gpu) = gpu else { continue };
        let shaders = shader_library(&gpu);
        for config in configs().filter(|c| c.samples == 1 && c.scale == 1.0) {
            assert!(matches!(
                config.path,
                RenderingPath::Forward | RenderingPath::Deferred
            ));
            for (shape, source) in lamps()[..2].iter().enumerate() {
                let radius_y = if shape == 0 { 0.25 } else { 0.4 };
                let edge = radius_y * 0.7_f32.sin();
                let mut unrotated = Vec::new();
                for rotation in [
                    Quat::IDENTITY,
                    Quat::from_euler(EulerRot::XYZ, 0.4, -0.6, 0.2),
                ] {
                    let mut scene = LitScene::new(&gpu, &shaders, config);
                    scene.without_temporal_accumulation();
                    scene.orient_receiver(rotation, u32::MAX);
                    for (case, z) in [0.6, edge + 0.01, edge - 0.01, 0.0, -edge - 0.01]
                        .into_iter()
                        .enumerate()
                    {
                        let mut lamp = *source;
                        lamp.transform.position = rotation * Vec3::new(0.0, 1.0, z);
                        lamp.transform.rotation =
                            rotation * Quat::from_rotation_x(std::f32::consts::PI - 0.7);
                        let white =
                            centre_light(&mut scene, &lamp, iris_material(Standard, false, false));
                        let black =
                            centre_light(&mut scene, &lamp, iris_material(Standard, false, true));
                        scene
                            .world_mut()
                            .resource::<FrameTarget>()
                            .render_result()
                            .expect("the rotated receiver must actually render");
                        let actual = (white - black).as_dvec3();
                        let expected = rotated_diffuse_reference(&lamp, rotation);
                        assert!(actual.is_finite() && expected.is_finite());
                        let tolerance = expected.abs() * ALLOWANCE.relative
                            + DVec3::splat(
                                expected.max_element() * ALLOWANCE.of_peak + ALLOWANCE.floor,
                            );
                        if case != 3 {
                            assert!(
                                (actual - expected).abs().cmple(tolerance).all(),
                                "{backend} {config} {} case {case} rotation {rotation:?}: diffuse {actual:?}, integral {expected:?}",
                                lamp.name
                            );
                        } else {
                            eprintln!(
                                "{backend} {config} {}: preserved cap approximation at deep horizon: {actual:?}; exact rectangle/disc integral {expected:?}",
                                lamp.name
                            );
                        }
                        if case == 0 || case == 3 {
                            assert!(
                                expected.min_element() > 0.01 && actual.min_element() > 0.01,
                                "{backend} {config} {} case {case}: front/horizon must gather real light",
                                lamp.name
                            );
                        }
                        if rotation == Quat::IDENTITY {
                            unrotated.push(actual);
                        } else {
                            let prior = unrotated[case];
                            let tolerance = DVec3::splat(0.002) + prior.abs() * 0.005;
                            assert!(
                                (actual - prior).abs().cmple(tolerance).all(),
                                "{backend} {config} {} case {case}: rotation changed diffuse {prior:?} -> {actual:?}",
                                lamp.name
                            );
                        }
                    }
                }
            }
        }
    }
}
