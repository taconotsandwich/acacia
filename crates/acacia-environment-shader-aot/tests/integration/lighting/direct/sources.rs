//! Point, spot and directional lights with a source size shade a PBR wall
//! on the forward and deferred paths through the light clusters as the
//! light from every point of their disc does: the size widens and dims
//! their highlights. A point light of no size keeps the point highlight.

use acacia_core::engine::ToGlam;
use std::collections::HashMap;
use std::f64::consts::PI;

use acacia_core::Color;
use acacia_ecs::{Entity, WorldTransform3D};
use acacia_gpu::GpuDevice;
use acacia_light3d::{DirectionalLight3D, PointLight3D, SpotLight3D};
use acacia_material::{Anisotropy, PbrMaterial};
use glam::{DVec3, Quat, Vec3};

use super::compare::{Allowance, Tally, probes};
use super::cone::{Source, reflected};
use super::lamps::{FINISHES, Finish, POLISHED_METAL, placed};
use super::scene::{LitScene, configs, eye, shader_library, wall_point};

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
    /// radians across.
    Sun { illuminance: f32, diameter: f32 },
}

/// A light and where it hangs, or which way it shines.
#[derive(Clone, Copy, Debug)]
struct Bulb {
    name: &'static str,
    kind: Kind,
    color: Color,
    transform: WorldTransform3D,
}

impl Bulb {
    fn spawn(&self, scene: &mut LitScene) -> Entity {
        match self.kind {
            Kind::Sphere { power, radius } => scene.spawn(
                PointLight3D::default()
                    .with_color(self.color)
                    .unwrap()
                    .with_intensity(power)
                    .unwrap()
                    .with_range(RANGE)
                    .unwrap()
                    .with_casts_shadows(false)
                    .with_source_radius(radius)
                    .unwrap(),
                self.transform,
            ),
            Kind::Spot {
                power,
                radius,
                inner,
                outer,
            } => scene.spawn(
                SpotLight3D::default()
                    .with_color(self.color)
                    .unwrap()
                    .with_intensity(power)
                    .unwrap()
                    .with_range(RANGE)
                    .unwrap()
                    .with_outer_angle(outer)
                    .unwrap()
                    .with_inner_angle(inner)
                    .unwrap()
                    .with_casts_shadows(false)
                    .with_source_radius(radius)
                    .unwrap(),
                self.transform,
            ),
            Kind::Sun { illuminance, diameter } => scene.spawn(
                DirectionalLight3D::default()
                    .with_color(self.color)
                    .unwrap()
                    .with_intensity(illuminance)
                    .unwrap()
                    .with_casts_shadows(false)
                    .with_angular_diameter(diameter)
                    .unwrap(),
                self.transform,
            ),
        }
    }

    /// The light as `point` on the wall sees it, in the linear light of its
    /// color.
    fn source(&self, point: DVec3) -> Source {
        let color = self.color.to_linear().to_glam().truncate().as_dvec3();
        let facing = (self.transform.rotation().to_glam() * Vec3::Z).as_dvec3();
        let position = self.transform.position().to_glam().as_dvec3();
        let (intensity, radius) = match self.kind {
            Kind::Sun { illuminance, diameter } => {
                return Source {
                    direction: -facing,
                    sin: (f64::from(diameter) / 2.0).sin(),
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
        let window = (1.0 - (distance / f64::from(RANGE)).powi(4)).clamp(0.0, 1.0).powi(2);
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
            color: Color::new(1.0, 0.8, 0.6, 1.0),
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
            color: Color::new(0.6, 0.8, 1.0, 1.0),
            transform: placed(Vec3::new(-0.3, -0.2, 1.0), Quat::from_rotation_y(std::f32::consts::PI)),
        },
        Bulb {
            name: "sun",
            kind: Kind::Sun {
                illuminance: 20.0,
                diameter: 8.0_f32.to_radians(),
            },
            color: Color::new(1.0, 0.95, 0.9, 1.0),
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
        scene.without_temporal_accumulation();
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
                tally.check((bulb.name, finish.name), config, &lit, &unlit, want, allowance);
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

/// The sphere light shrunk to a point, including a polished metal whose
/// narrow highlight was formerly flattened by the denominator floor.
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
    compare(&gpu, &[point], &[FINISHES[0], FINISHES[1], POLISHED_METAL], POINT);
}

/// Align the light's mirror direction with one fully covered pixel. This
/// resolves even the minimum-roughness peak without spatial averaging.
fn peak_bulb(width: u32, height: u32, power: f32) -> Bulb {
    let point = wall_point(width / 2, height / 2, width, height);
    let view = (eye() - point).normalize();
    let direction = Vec3::new(-view.x, -view.y, view.z);
    Bulb {
        name: "point highlight",
        kind: Kind::Sphere { power, radius: 0.0 },
        color: Color::WHITE,
        transform: placed(point + direction, Quat::IDENTITY),
    }
}

#[test]
fn very_glossy_point_highlights_match_the_unclipped_reference() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = shader_library(&gpu);
    let mut failures = Vec::new();
    for config in configs() {
        let mut scene = LitScene::new(&gpu, &shaders, config);
        scene.without_temporal_accumulation();
        // Exact 8-bit values avoid roughness quantization differences;
        // 0.04 exercises the shared minimum on both paths.
        for roughness in [0.04, 20.0 / 255.0, 32.0 / 255.0, 0.2] {
            let mut material = POLISHED_METAL.material();
            material.set_roughness(roughness);
            scene.paint(material);
            let unlit = scene.render();
            let (x, y) = (unlit.width / 2, unlit.height / 2);
            let bulb = peak_bulb(unlit.width, unlit.height, 1.0);
            let light = bulb.spawn(&mut scene);
            let lit = scene.render();
            scene.despawn(light);
            let mut surface = POLISHED_METAL.surface();
            surface.roughness = f64::from(roughness);
            let point = wall_point(x, y, lit.width, lit.height).as_dvec3();
            let view = (eye().as_dvec3() - point).normalize();
            let want = reflected(&bulb.source(point), &surface, DVec3::Z, view);
            let got = super::compare::direct(&lit, &unlit, x, y).as_dvec3();
            let relative = ((got - want) / want).abs().max_element();
            println!("{config}, roughness {roughness:.6}: peak {got}, reference {want}, relative {relative:.6}");
            if !got.is_finite() || relative > 0.02 {
                failures.push(format!("{config}, roughness {roughness}: {got}, want {want}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn point_highlights_saturate_only_after_camera_pre_exposure() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = shader_library(&gpu);
    let mut failures = Vec::new();
    for config in configs() {
        let mut scene = LitScene::new(&gpu, &shaders, config);
        scene.without_temporal_accumulation();
        for roughness in [0.04, 0.2] {
            let mut material = POLISHED_METAL.material();
            material.set_roughness(roughness);
            scene.paint(material);
            for ev100 in [0.0, 20.0] {
                scene.expose(ev100);
                let unlit = scene.render();
                let (x, y) = (unlit.width / 2, unlit.height / 2);
                let bulb = peak_bulb(unlit.width, unlit.height, 10_000_000.0);
                let light = bulb.spawn(&mut scene);
                let lit = scene.render();
                scene.despawn(light);
                let mut surface = POLISHED_METAL.surface();
                surface.roughness = f64::from(roughness);
                let point = wall_point(x, y, lit.width, lit.height).as_dvec3();
                let view = (eye().as_dvec3() - point).normalize();
                let radiance = reflected(&bulb.source(point), &surface, DVec3::Z, view);
                let exposed = radiance * f64::from(lit.pre_exposure) + unlit.pixel(x, y).as_dvec3();
                if ev100 == 0.0 {
                    assert!(exposed.min_element() > 65504.0);
                } else {
                    assert!(exposed.max_element() < 65504.0);
                }
                let want = exposed.min(DVec3::splat(65504.0));
                let got = lit.pixel(x, y).as_dvec3();
                let finite = (0..lit.height).all(|y| (0..lit.width).all(|x| lit.pixel(x, y).is_finite()));
                let relative = ((got - want) / want).abs().max_element();
                println!(
                    "{config}, roughness {roughness}, EV {ev100}, pre-exposure {}: HDR {got}, reference {want}, all finite {finite}",
                    lit.pre_exposure
                );
                if !finite || !got.is_finite() || relative > 0.02 {
                    failures.push(format!(
                        "{config}, roughness {roughness}, EV {ev100}: {got}, want {want}, finite {finite}"
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// [`POLISHED_METAL`] at `roughness`, its highlight stretched by `strength`
/// along the tangents the wall's cube carries.
fn brushed(roughness: f32, strength: f32) -> PbrMaterial {
    let mut material = POLISHED_METAL.material();
    material.set_roughness(roughness);
    material.set_anisotropy(Anisotropy {
        strength,
        ..Default::default()
    });
    material
}

/// What [`brushed`] reflects from a [`peak_bulb`] at its pixel of a `width` x
/// `height` `hdr`. The half vector lies on the normal there, where the lobe's
/// D is 1 / (pi at ab) and its masking, like the round lobe's, is one: the
/// round lobe's peak over 1 - strength^2. A wall that fell back to the round
/// lobe misses this by a quarter at strength 0.5.
fn brushed_peak(bulb: &Bulb, roughness: f32, strength: f32, width: u32, height: u32) -> DVec3 {
    let mut surface = POLISHED_METAL.surface();
    surface.roughness = f64::from(roughness);
    let point = wall_point(width / 2, height / 2, width, height).as_dvec3();
    let view = (eye().as_dvec3() - point).normalize();
    reflected(&bulb.source(point), &surface, DVec3::Z, view) / (1.0 - f64::from(strength) * f64::from(strength))
}

#[test]
fn very_glossy_anisotropic_highlights_match_the_unclipped_reference() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = shader_library(&gpu);
    let mut failures = Vec::new();
    for config in configs() {
        let mut scene = LitScene::new(&gpu, &shaders, config);
        scene.without_temporal_accumulation();
        for roughness in [0.04, 20.0 / 255.0, 32.0 / 255.0, 0.2] {
            for strength in [0.01, 0.5] {
                scene.paint(brushed(roughness, strength));
                let unlit = scene.render();
                let (x, y) = (unlit.width / 2, unlit.height / 2);
                let bulb = peak_bulb(unlit.width, unlit.height, 1.0);
                let light = bulb.spawn(&mut scene);
                let lit = scene.render();
                scene.despawn(light);
                let want = brushed_peak(&bulb, roughness, strength, lit.width, lit.height);
                let got = super::compare::direct(&lit, &unlit, x, y).as_dvec3();
                let relative = ((got - want) / want).abs().max_element();
                println!(
                    "{config}, roughness {roughness:.6}, strength {strength}: peak {got}, reference {want}, relative {relative:.6}"
                );
                if !got.is_finite() || relative > 0.02 {
                    failures.push(format!(
                        "{config}, roughness {roughness}, strength {strength}: {got}, want {want}"
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn anisotropic_highlights_saturate_only_after_camera_pre_exposure() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = shader_library(&gpu);
    let strength = 0.5;
    let mut failures = Vec::new();
    for config in configs() {
        let mut scene = LitScene::new(&gpu, &shaders, config);
        scene.without_temporal_accumulation();
        for roughness in [0.04, 0.2] {
            scene.paint(brushed(roughness, strength));
            for ev100 in [0.0, 20.0] {
                scene.expose(ev100);
                let unlit = scene.render();
                let (x, y) = (unlit.width / 2, unlit.height / 2);
                let bulb = peak_bulb(unlit.width, unlit.height, 10_000_000.0);
                let light = bulb.spawn(&mut scene);
                let lit = scene.render();
                scene.despawn(light);
                let radiance = brushed_peak(&bulb, roughness, strength, lit.width, lit.height);
                let exposed = radiance * f64::from(lit.pre_exposure) + unlit.pixel(x, y).as_dvec3();
                if ev100 == 0.0 {
                    assert!(exposed.min_element() > 65504.0);
                } else {
                    assert!(exposed.max_element() < 65504.0);
                }
                let want = exposed.min(DVec3::splat(65504.0));
                let got = lit.pixel(x, y).as_dvec3();
                let finite = (0..lit.height).all(|y| (0..lit.width).all(|x| lit.pixel(x, y).is_finite()));
                let relative = ((got - want) / want).abs().max_element();
                println!(
                    "{config}, roughness {roughness}, EV {ev100}, pre-exposure {}: HDR {got}, reference {want}, all finite {finite}",
                    lit.pre_exposure
                );
                if !finite || !got.is_finite() || relative > 0.02 {
                    failures.push(format!(
                        "{config}, roughness {roughness}, EV {ev100}: {got}, want {want}, finite {finite}"
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
