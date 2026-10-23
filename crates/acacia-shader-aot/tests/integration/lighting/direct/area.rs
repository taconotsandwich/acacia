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
