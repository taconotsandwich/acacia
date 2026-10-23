//! Rect and disc lights shade a PBR wall on the forward and deferred paths
//! through the light clusters as the light integrated over their area
//! does, from in front of the camera and from behind it, and light nothing
//! behind them.

use std::collections::HashMap;

use glam::{DVec3, Vec3};

use super::lamps::{lamps, turned_away, Finish, Lamp, FINISHES};
use super::probe::Frame;
use super::reference::reflected;
use super::scene::{configs, eye, shader_library, wall_point, LitScene, SIZE};

/// How far the GPU may stray from the reference: this fraction of what the
/// reference wants at the pixel, plus [`OF_PEAK`] of the brightest the
/// light makes the wall, plus [`FLOOR`] nits for the half-float `hdr`.
/// The software adapter strays under 2% of the reference; the rest is
/// headroom for other adapters' filtering of the LTC table.
const RELATIVE: f64 = 0.05;
const OF_PEAK: f64 = 0.01;
const FLOOR: f64 = 0.05;

/// The most a light facing away from the wall may add to it, in nits.
const BEHIND: f32 = 1e-3;

/// The wall's pixels the test checks along each axis.
const PROBES: u32 = 16;

/// The pixels the test checks in a `width` x `height` frame.
fn probes(width: u32, height: u32) -> impl Iterator<Item = (u32, u32)> {
    let (step_x, step_y) = (width / PROBES, height / PROBES);
    (0..PROBES).flat_map(move |j| (0..PROBES).map(move |i| (i * step_x, j * step_y)))
}

/// The light `lit` shows that `unlit` does not, in nits.
fn direct(lit: &Frame, unlit: &Frame, x: u32, y: u32) -> Vec3 {
    (lit.pixel(x, y) - unlit.pixel(x, y)) / lit.pre_exposure
}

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

/// The worst a light and finish did over the configurations.
#[derive(Default)]
struct Worst {
    /// The largest error over its allowance.
    ratio: f64,
    /// The largest error relative to what the reference wants, where it
    /// wants more than a tenth of its peak.
    relative: f64,
    /// Where the ratio peaked, for the report.
    at: String,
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
    let mut worst: HashMap<(&str, &str), Worst> = HashMap::new();
    let mut failures = Vec::new();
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
                let peak = want
                    .iter()
                    .map(|want| want.max_element())
                    .fold(0.0, f64::max);
                let worst = worst.entry((lamp.name, finish.name)).or_default();
                for ((x, y), want) in probes(width, height).zip(want.iter()) {
                    let got = direct(&lit, &unlit, x, y).as_dvec3();
                    for channel in 0..3 {
                        let (got, want) = (got[channel], want[channel]);
                        let error = (got - want).abs();
                        let allowed = RELATIVE * want + OF_PEAK * peak + FLOOR;
                        let ratio = error / allowed;
                        if want > 0.1 * peak {
                            worst.relative = worst.relative.max(error / want);
                        }
                        if ratio > worst.ratio {
                            worst.ratio = ratio;
                            worst.at = format!(
                                "{config}, pixel ({x}, {y}) channel {channel}: \
                                 got {got:.4}, want {want:.4}, peak {peak:.3}"
                            );
                        }
                        if ratio > 1.0 && failures.len() < 24 {
                            failures.push(format!(
                                "{} on {}, {config}, pixel ({x}, {y}) channel {channel}: \
                                 got {got:.4}, want {want:.4}, peak {peak:.3}",
                                lamp.name, finish.name
                            ));
                        }
                    }
                }
            }
            let light = away.spawn(&mut scene);
            let lit = scene.render();
            scene.despawn(light);
            let behind = probes(width, height)
                .map(|(x, y)| direct(&lit, &unlit, x, y).abs().max_element())
                .fold(0.0, f32::max);
            if behind > BEHIND {
                failures.push(format!(
                    "{} on {}, {config}: lights the wall by up to {behind} nits",
                    away.name, finish.name
                ));
            }
        }
    }
    let mut report = worst.into_iter().collect::<Vec<_>>();
    report.sort_by_key(|((lamp, finish), _)| (*lamp, *finish));
    for ((lamp, finish), worst) in &report {
        println!(
            "{lamp} on {finish}: worst {:.3} of the allowance, worst relative error {:.4} \
             above a tenth of the peak, at {}",
            worst.ratio, worst.relative, worst.at
        );
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
