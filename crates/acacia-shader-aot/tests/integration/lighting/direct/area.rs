//! Rect and disc lights shade a PBR wall on the forward and deferred paths
//! as the light integrated over their area does, and light nothing behind
//! them.

use std::collections::HashMap;
use std::f32::consts::PI;

use acacia_ecs::{Entity, GlobalTransform3D};
use acacia_light3d::{DiscLight, RectLight};
use acacia_material::PbrMaterial;
use glam::{DVec3, Quat, Vec2, Vec3};

use super::reference::{reflected, Emitter, Shape, Surface};
use super::scene::{configs, eye, shader_library, wall_point, Frame, LitScene, SIZE};

/// Every light's luminous power, in lumens.
const POWER: f32 = 300.0;

/// How far the GPU may stray from the reference: this fraction of what the
/// reference wants at the pixel, plus [`OF_PEAK`] of the brightest the
/// light makes the wall, plus [`FLOOR`] nits for the half-float `hdr`.
/// The software adapter strays at most 1.5% of the reference; the rest is
/// headroom for other adapters' filtering of the LTC table.
const RELATIVE: f64 = 0.05;
const OF_PEAK: f64 = 0.01;
const FLOOR: f64 = 0.05;

/// The most a light facing away from the wall may add to it, in nits.
const BEHIND: f32 = 1e-3;

/// The wall's pixels the test checks along each axis.
const PROBES: u32 = 16;

#[derive(Clone, Copy, Debug)]
enum Kind {
    Rect { size: Vec2 },
    Disc { radius: f32 },
}

/// An area light and where it hangs.
#[derive(Clone, Copy, Debug)]
struct Lamp {
    name: &'static str,
    kind: Kind,
    color: Vec3,
    transform: GlobalTransform3D,
}

impl Lamp {
    fn spawn(&self, scene: &mut LitScene) -> Entity {
        match self.kind {
            Kind::Rect { size } => scene.spawn(
                RectLight {
                    color: self.color,
                    intensity: POWER,
                    size,
                    casts_shadows: false,
                    ..Default::default()
                },
                self.transform,
            ),
            Kind::Disc { radius } => scene.spawn(
                DiscLight {
                    color: self.color,
                    intensity: POWER,
                    radius,
                    casts_shadows: false,
                    ..Default::default()
                },
                self.transform,
            ),
        }
    }

    /// The lamp as the reference sees it: a Lambertian emitter of its power
    /// over its area.
    fn emitter(&self) -> Emitter {
        let shape = match self.kind {
            Kind::Rect { size } => Shape::Rect {
                width: f64::from(size.x),
                height: f64::from(size.y),
            },
            Kind::Disc { radius } => Shape::Disc {
                radius: f64::from(radius),
            },
        };
        Emitter {
            shape,
            position: self.transform.position.as_dvec3(),
            rotation: self.transform.rotation.as_dquat(),
            radiance: self.color.as_dvec3() * f64::from(POWER)
                / (std::f64::consts::PI * shape.area()),
        }
    }
}

fn placed(position: Vec3, rotation: Quat) -> GlobalTransform3D {
    GlobalTransform3D {
        position,
        rotation,
        scale: Vec3::ONE,
    }
}

/// A warm rect tilted down toward the wall and a cool disc turned to the
/// side, both in front of it and facing it.
fn lamps() -> [Lamp; 2] {
    [
        Lamp {
            name: "rect",
            kind: Kind::Rect {
                size: Vec2::new(1.0, 0.5),
            },
            color: Vec3::new(1.0, 0.8, 0.6),
            transform: placed(
                Vec3::new(0.3, 0.2, 1.0),
                Quat::from_rotation_x(0.3) * Quat::from_rotation_y(PI),
            ),
        },
        Lamp {
            name: "disc",
            kind: Kind::Disc { radius: 0.4 },
            color: Vec3::new(0.6, 0.8, 1.0),
            transform: placed(Vec3::new(-0.4, -0.3, 0.8), Quat::from_rotation_y(PI + 0.4)),
        },
    ]
}

/// A rect in front of the wall facing the camera.
fn turned_away() -> Lamp {
    Lamp {
        name: "rect facing away",
        kind: Kind::Rect {
            size: Vec2::new(1.0, 0.5),
        },
        color: Vec3::ONE,
        transform: placed(Vec3::new(0.0, 0.0, 1.0), Quat::IDENTITY),
    }
}

/// What the wall is made of.
#[derive(Clone, Copy, Debug)]
struct Finish {
    name: &'static str,
    base: [f32; 3],
    metallic: f32,
    roughness: f32,
}

const FINISHES: [Finish; 2] = [
    Finish {
        name: "rough dielectric",
        base: [0.8, 0.6, 0.4],
        metallic: 0.0,
        roughness: 0.5,
    },
    Finish {
        name: "glossy metal",
        base: [0.95, 0.75, 0.5],
        metallic: 1.0,
        roughness: 0.3,
    },
];

impl Finish {
    fn material(&self) -> PbrMaterial {
        let [r, g, b] = self.base;
        PbrMaterial {
            base_color: [r, g, b, 1.0],
            metallic: self.metallic,
            roughness: self.roughness,
            ..Default::default()
        }
    }

    fn surface(&self) -> Surface {
        Surface {
            base: Vec3::from_array(self.base).as_dvec3(),
            metallic: f64::from(self.metallic),
            roughness: f64::from(self.roughness),
        }
    }
}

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
