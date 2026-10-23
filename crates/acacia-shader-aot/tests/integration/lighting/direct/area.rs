//! Rect and disc lights shade a PBR wall on the forward and deferred paths
//! through the light clusters as the light integrated over their area
//! does, from in front of the camera and from behind it, and light nothing
//! behind them.

use std::collections::HashMap;

use glam::DVec3;

use super::compare::{direct, probes, Allowance, Tally};
use super::lamps::{lamps, turned_away, Finish, Lamp, FINISHES};
use super::reference::reflected;
use super::scene::{configs, eye, shader_library, wall_point, LitScene, SIZE};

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
        for lamp in &lamps()[..2] {
            let values = [
                centre_light(&mut scene, lamp, iris_material(Eye, false, false)),
                centre_light(&mut scene, lamp, iris_material(Eye, true, false)),
                centre_light(&mut scene, lamp, iris_material(Eye, false, true)),
                centre_light(&mut scene, lamp, iris_material(Eye, true, true)),
                centre_light(&mut scene, lamp, iris_material(Standard, false, false)),
                centre_light(&mut scene, lamp, iris_material(Standard, true, false)),
            ];
            let [plain, tilted, cornea, tilted_cornea, standard, tilted_standard] = values;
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
