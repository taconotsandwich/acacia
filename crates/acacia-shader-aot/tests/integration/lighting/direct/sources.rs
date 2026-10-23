//! Point, spot and directional lights with a source size shade a PBR wall
//! on the forward and deferred paths through the light clusters as the
//! light from every point of their disc does: the size widens and dims
//! their highlights. A point light of no size keeps the point highlight.

use std::collections::HashMap;
use std::f64::consts::PI;

use acacia_ecs::{Entity, GlobalTransform3D};
use acacia_gpu::GpuDevice;
use acacia_light3d::{DirectionalLight3D, PointLight3D, SpotLight3D};
use glam::{DVec3, Quat, Vec3};

use super::compare::{probes, Allowance, Tally};
use super::cone::{reflected, Source};
use super::lamps::{placed, Finish, FINISHES, POLISHED_METAL};
use super::scene::{configs, eye, shader_library, wall_point, LitScene};

/// How far the GPU may stray from the light over a source's disc. The
/// shader averages GGX over the slopes the disc covers around the centre's
/// half vector and keeps Fresnel and masking at the centre, which uses up
/// to 0.61 of this on the sun over the polished metal and under 0.35
/// elsewhere on the software adapter.
const SIZED: Allowance = Allowance {
    relative: 0.05,
    of_peak: 0.03,
    floor: 0.05,
};

/// How far the GPU may stray from the point light's highlight: the G-buffer
/// stores roughness in 8 bits, which moves the peak by up to 3%.
const POINT: Allowance = Allowance {
    relative: 0.02,
    of_peak: 0.02,
    floor: 0.05,
};

/// How far point and spot lights reach, in metres.
const RANGE: f32 = 20.0;

/// What a light is.
#[derive(Clone, Copy, Debug)]
enum Kind {
    /// A point light of `power` lumens from a sphere of `radius` metres.
    Sphere { power: f32, radius: f32 },
    /// A spot light of `power` lumens from a sphere of `radius` metres, its
    /// cone's inner and outer half angles in radians.
    Spot {
        power: f32,
        radius: f32,
        inner: f32,
        outer: f32,
    },
    /// A directional light of `illuminance` lux from a disc `diameter`
    /// degrees across.
    Sun { illuminance: f32, diameter: f32 },
}

/// A light and where it hangs, or which way it shines.
#[derive(Clone, Copy, Debug)]
struct Bulb {
    name: &'static str,
    kind: Kind,
    color: Vec3,
    transform: GlobalTransform3D,
}

impl Bulb {
    fn spawn(&self, scene: &mut LitScene) -> Entity {
        let color = self.color;
        match self.kind {
            Kind::Sphere { power, radius } => scene.spawn(
                PointLight3D {
                    color,
                    intensity: power,
                    range: RANGE,
                    casts_shadows: false,
                    source_radius: radius,
                    ..Default::default()
                },
                self.transform,
            ),
            Kind::Spot {
                power,
                radius,
                inner,
                outer,
            } => scene.spawn(
                SpotLight3D {
                    color,
                    intensity: power,
                    range: RANGE,
                    inner_angle: inner,
                    outer_angle: outer,
                    casts_shadows: false,
                    source_radius: radius,
                    ..Default::default()
                },
                self.transform,
            ),
            Kind::Sun {
                illuminance,
                diameter,
            } => scene.spawn(
                DirectionalLight3D {
                    color,
                    intensity: illuminance,
                    casts_shadows: false,
                    angular_diameter: diameter,
                    ..Default::default()
                },
                self.transform,
            ),
        }
    }

    /// The light as `point` on the wall sees it.
    fn source(&self, point: DVec3) -> Source {
        let color = self.color.as_dvec3();
        let facing = (self.transform.rotation * Vec3::Z).as_dvec3();
        let position = self.transform.position.as_dvec3();
        let (intensity, radius) = match self.kind {
            Kind::Sun {
                illuminance,
                diameter,
            } => {
                return Source {
                    direction: -facing,
                    sin: (f64::from(diameter) / 2.0).to_radians().sin(),
                    illuminance: color * f64::from(illuminance),
                };
            }
            Kind::Sphere { power, radius } => (f64::from(power) / (4.0 * PI), radius),
            Kind::Spot {
                power,
                radius,
                inner,
                outer,
            } => {
                // Inside the inner cone the spot lights at full intensity,
                // so the reference leaves its falloff out.
                let cos_angle = (point - position).normalize().dot(facing);
                assert!(
                    cos_angle >= f64::from(inner).cos(),
                    "the wall at {point} lies outside the {}'s inner cone",
                    self.name
                );
                let solid_angle = 2.0 * PI * (1.0 - f64::from(outer).cos());
                (f64::from(power) / solid_angle, radius)
            }
        };
        let to_light = position - point;
        let distance = to_light.length();
        let window = (1.0 - (distance / f64::from(RANGE)).powi(4))
            .clamp(0.0, 1.0)
            .powi(2);
        Source {
            direction: to_light / distance,
            sin: (f64::from(radius) / distance).min(1.0),
            illuminance: color * intensity * window / (distance * distance),
        }
    }
}

/// A warm sphere and a cool spot light in front of the wall, and a sun
/// shining on it from about 20 degrees off its normal with a disc 8 degrees
/// across.
fn round() -> [Bulb; 3] {
    [
        Bulb {
            name: "sphere light",
            kind: Kind::Sphere {
                power: 300.0,
                radius: 0.25,
            },
            color: Vec3::new(1.0, 0.8, 0.6),
            transform: placed(Vec3::new(0.2, 0.1, 1.2), Quat::IDENTITY),
        },
        Bulb {
            name: "spot light",
            kind: Kind::Spot {
                power: 300.0,
                radius: 0.2,
                inner: 1.3,
                outer: 1.45,
            },
            color: Vec3::new(0.6, 0.8, 1.0),
            transform: placed(
                Vec3::new(-0.3, -0.2, 1.0),
                Quat::from_rotation_y(std::f32::consts::PI),
            ),
        },
        Bulb {
            name: "sun",
            kind: Kind::Sun {
                illuminance: 20.0,
                diameter: 8.0,
            },
            color: Vec3::new(1.0, 0.95, 0.9),
            transform: placed(
                Vec3::ZERO,
                Quat::from_rotation_arc(Vec3::Z, -Vec3::new(0.3, 0.2, 1.0).normalize()),
            ),
        },
    ]
}

/// What the reference says `bulb` adds at each of the probed pixels of a
/// `width` x `height` frame.
fn reference(bulb: &Bulb, finish: &Finish, width: u32, height: u32) -> Vec<DVec3> {
    let surface = finish.surface();
    let eye = eye().as_dvec3();
    probes(width, height)
        .map(|(x, y)| {
            let point = wall_point(x, y, width, height).as_dvec3();
            let view = (eye - point).normalize();
            reflected(&bulb.source(point), &surface, DVec3::Z, view)
        })
        .collect()
}

/// Checks what each of `bulbs` adds to the wall in each of `finishes`, on
/// every configuration, against the light over its disc.
fn compare(gpu: &GpuDevice, bulbs: &[Bulb], finishes: &[Finish], allowance: Allowance) {
    let shaders = shader_library(gpu);
    let mut references = HashMap::new();
    let mut tally = Tally::default();
    for config in configs() {
        let mut scene = LitScene::new(gpu, &shaders, config);
        for finish in finishes {
            scene.paint(finish.material());
            let unlit = scene.render();
            let (width, height) = (unlit.width, unlit.height);
            for (index, bulb) in bulbs.iter().enumerate() {
                let light = bulb.spawn(&mut scene);
                let lit = scene.render();
                scene.despawn(light);
                let want = references
                    .entry((width, index, finish.name))
                    .or_insert_with(|| reference(bulb, finish, width, height));
                tally.check(
                    (bulb.name, finish.name),
                    config,
                    &lit,
                    &unlit,
                    want,
                    allowance,
                );
            }
        }
    }
    tally.conclude();
}

#[test]
fn sized_lights_shade_pbr_surfaces_as_the_light_over_their_disc() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let [rough, glossy] = FINISHES;
    compare(&gpu, &round(), &[rough, glossy, POLISHED_METAL], SIZED);
}

/// The sphere light shrunk to a point, on the finishes rough enough that
/// GGX's floor on its denominator, EPSILON in `distribution_ggx`, leaves
/// the peak alone: below roughness 0.18 it caps a point highlight.
#[test]
fn point_lights_keep_the_point_highlight() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let [sphere, ..] = round();
    let point = Bulb {
        name: "point light",
        kind: Kind::Sphere {
            power: 300.0,
            radius: 0.0,
        },
        ..sphere
    };
    compare(&gpu, &[point], &FINISHES, POINT);
}
