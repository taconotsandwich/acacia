use std::f32::consts::PI;

use glam::{Affine3A, Vec3};

use super::*;
use crate::backend::CpuBackend;
use crate::light::BakeLight;
use crate::scene::{BakeMaterial, MaterialId};

/// A cube of half-size `half` about the origin, its faces wound to face
/// inwards or outwards.
fn add_cube(scene: &mut BakeScene, half: f32, inward: bool, material: MaterialId) {
    let mut positions = Vec::new();
    let mut indices = Vec::new();
    for axis in 0..3 {
        for sign in [1.0f32, -1.0] {
            let normal = Vec3::AXES[axis] * sign;
            let u = Vec3::AXES[(axis + 1) % 3] * half;
            let v = Vec3::AXES[(axis + 2) % 3] * (half * sign);
            let center = normal * half;
            let first = positions.len() as u32;
            positions.extend([center - u - v, center + u - v, center + u + v, center - u + v]);
            let quad = if inward { [0, 2, 1, 0, 3, 2] } else { [0, 1, 2, 0, 2, 3] };
            indices.extend(quad.map(|index| first + index));
        }
    }
    scene
        .add_mesh(&positions, &indices, Affine3A::IDENTITY, material)
        .unwrap();
}

/// A square of half-size `half` at `height`, facing +Y.
fn add_floor(scene: &mut BakeScene, half: f32, height: f32, material: MaterialId) {
    let positions = [
        Vec3::new(-half, height, -half),
        Vec3::new(half, height, -half),
        Vec3::new(half, height, half),
        Vec3::new(-half, height, half),
    ];
    scene
        .add_mesh(&positions, &[0, 3, 2, 0, 2, 1], Affine3A::IDENTITY, material)
        .unwrap();
}

fn bake(scene: &BakeScene, positions: &[Vec3], settings: BakeSettings) -> Vec<ShL1> {
    bake_probes(
        scene,
        &CpuBackend::new(scene),
        positions,
        &settings,
        &crate::BakeControl::default(),
    )
    .unwrap()
}

fn settings(samples: u32, bounces: u32) -> BakeSettings {
    BakeSettings {
        samples,
        bounces,
        seed: 0,
        threads: 1,
    }
}

const SUN_ILLUMINANCE: f32 = 1000.0;

/// A grey floor under a sun shining straight down.
fn sunlit_floor() -> BakeScene {
    let mut scene = BakeScene::new();
    let grey = scene.add_material(BakeMaterial::diffuse(Vec3::splat(0.5))).unwrap();
    add_floor(&mut scene, 1.0e4, 0.0, grey);
    scene.lights.push(BakeLight::Directional {
        direction: Vec3::NEG_Y,
        color: Vec3::ONE,
        illuminance: SUN_ILLUMINANCE,
        angular_diameter: 0.0,
    });
    scene
}

#[test]
fn a_uniform_environment_projects_to_pi_times_its_radiance() {
    let mut scene = BakeScene::new();
    scene.environment = Vec3::new(1.0, 2.0, 3.0);

    let [probe] = bake(&scene, &[Vec3::ZERO], settings(128, 3))[..] else {
        panic!("one probe in, one probe out");
    };

    // Band 0 is exact; band 1 cancels over the evenly spread directions.
    assert!(probe.coefficients[0].abs_diff_eq(scene.environment * (4.0 * PI * 0.282_094_8), 1e-4));
    for normal in [Vec3::X, Vec3::NEG_Y, Vec3::Z] {
        assert!(probe.irradiance(normal).abs_diff_eq(scene.environment * PI, 0.05));
    }
}

#[test]
fn every_path_in_a_glowing_closed_box_gathers_the_same_geometric_series() {
    // Emission 1 seen directly, then after one and two reflections off
    // albedo 0.5: 1 + 0.5 + 0.25 on every path.
    let mut scene = BakeScene::new();
    scene.environment = Vec3::splat(100.0);
    let glow = scene
        .add_material(BakeMaterial {
            albedo: Vec3::splat(0.5),
            emission: Vec3::ONE,
            two_sided: false,
        })
        .unwrap();
    add_cube(&mut scene, 1.0, true, glow);

    let probes = bake(&scene, &[Vec3::ZERO, Vec3::new(0.5, -0.3, 0.7)], settings(256, 2));

    for probe in probes {
        assert!((probe.coefficients[0].x - 1.75 * 4.0 * PI * 0.282_094_8).abs() < 1e-3);
        assert!((probe.irradiance(Vec3::Y).x - 1.75 * PI).abs() < 0.05);
    }
}

#[test]
fn a_probe_sees_the_sun_only_through_the_floor_it_lights() {
    let scene = sunlit_floor();

    let [probe] = bake(&scene, &[Vec3::new(0.0, 1.0, 0.0)], settings(1024, 1))[..] else {
        panic!("one probe in, one probe out");
    };

    // The floor's radiance is albedo E / pi over the whole lower hemisphere,
    // so a surface facing down receives albedo E and one facing up nothing.
    let down = probe.irradiance(Vec3::NEG_Y).x;
    assert!((down - 0.5 * SUN_ILLUMINANCE).abs() < 0.01 * SUN_ILLUMINANCE, "{down}");
    assert!(probe.irradiance(Vec3::Y).x.abs() < 0.01 * SUN_ILLUMINANCE);
}

#[test]
fn an_occluder_shadows_the_floor() {
    let mut scene = sunlit_floor();
    let black = scene
        .add_material(BakeMaterial {
            two_sided: true,
            ..BakeMaterial::diffuse(Vec3::ZERO)
        })
        .unwrap();
    add_floor(&mut scene, 2.0e4, 2.0, black);

    let [probe] = bake(&scene, &[Vec3::new(0.0, 1.0, 0.0)], settings(256, 3))[..] else {
        panic!("one probe in, one probe out");
    };

    assert_eq!(probe, ShL1::default());
}

#[test]
fn lights_and_the_sun_are_never_seen_directly() {
    let mut scene = sunlit_floor();
    let no_bounce = bake(&scene, &[Vec3::new(0.0, 1.0, 0.0)], settings(64, 0));
    assert_eq!(no_bounce, vec![ShL1::default()]);

    scene = BakeScene::new();
    scene.lights.push(BakeLight::Point {
        position: Vec3::Y,
        color: Vec3::ONE,
        intensity: 1000.0,
        range: 0.0,
        radius: 0.5,
    });
    assert_eq!(bake(&scene, &[Vec3::ZERO], settings(64, 3)), vec![ShL1::default()]);
}

#[test]
fn single_sided_walls_seen_from_behind_are_black() {
    let mut scene = BakeScene::new();
    scene.environment = Vec3::ONE;
    let glow = scene
        .add_material(BakeMaterial {
            albedo: Vec3::splat(0.5),
            emission: Vec3::ONE,
            two_sided: false,
        })
        .unwrap();
    add_cube(&mut scene, 1.0, false, glow);

    let [inside] = bake(&scene, &[Vec3::ZERO], settings(256, 3))[..] else {
        panic!("one probe in, one probe out");
    };

    assert!(
        inside.coefficients.iter().all(|c| c.abs().max_element() < 1e-3),
        "{inside:?}"
    );
}

#[test]
fn one_seed_bakes_the_same_bits_on_any_number_of_threads() {
    let mut scene = sunlit_floor();
    let wall = scene
        .add_material(BakeMaterial::diffuse(Vec3::new(0.8, 0.4, 0.2)))
        .unwrap();
    add_cube(&mut scene, 3.0, false, wall);
    scene.lights.push(BakeLight::Point {
        position: Vec3::new(4.0, 2.0, 0.0),
        color: Vec3::ONE,
        intensity: 500.0,
        range: 20.0,
        radius: 0.2,
    });
    let positions: Vec<Vec3> = (0..40).map(|i| Vec3::new(-6.0 + 0.3 * i as f32, 1.0, 4.0)).collect();
    let seeded = |seed, threads| BakeSettings {
        samples: 32,
        bounces: 4,
        seed,
        threads,
    };

    let single = bake(&scene, &positions, seeded(7, 1));

    assert_eq!(bake(&scene, &positions, seeded(7, 4)), single);
    assert_eq!(bake(&scene, &positions, seeded(7, 0)), single);
    assert_ne!(bake(&scene, &positions, seeded(8, 1)), single);
    assert!(single.iter().all(|probe| probe.coefficients[0].x > 0.0));
}

#[test]
fn no_samples_or_no_probes_bake_nothing() {
    let scene = sunlit_floor();
    assert_eq!(bake(&scene, &[Vec3::Y], settings(0, 3)), vec![ShL1::default()]);
    assert!(bake(&scene, &[], settings(16, 3)).is_empty());
}

#[test]
fn baked_lights_project_direct_and_bounce_deterministically() {
    let mut scene = BakeScene::new();
    let grey = scene.add_material(BakeMaterial::diffuse(Vec3::splat(0.5))).unwrap();
    add_floor(&mut scene, 1.0e4, 0.0, grey);
    scene.baked_lights.push(BakeLight::Directional {
        direction: Vec3::NEG_Y,
        color: Vec3::ONE,
        illuminance: SUN_ILLUMINANCE,
        angular_diameter: 0.0,
    });

    let [direct_only] = bake(&scene, &[Vec3::new(0.0, 1.0, 0.0)], settings(64, 0))[..] else {
        panic!("one probe in, one probe out");
    };
    let up_direct = direct_only.irradiance(Vec3::Y).x;
    assert!(
        (up_direct - 0.75 * SUN_ILLUMINANCE).abs() < 1e-2,
        "direct L1 irradiance facing sun: {up_direct}"
    );

    let [with_bounce] = bake(&scene, &[Vec3::new(0.0, 1.0, 0.0)], settings(512, 1))[..] else {
        panic!("one probe in, one probe out");
    };
    assert!(
        with_bounce.coefficients[0].x > direct_only.coefficients[0].x,
        "Baked light must add bounce on top of direct light"
    );

    // Occluder blocks direct light from baked_lights as well as floor bounce.
    let mut blocked = scene.clone();
    let black = blocked
        .add_material(BakeMaterial {
            two_sided: true,
            ..BakeMaterial::diffuse(Vec3::ZERO)
        })
        .unwrap();
    add_floor(&mut blocked, 2.0e4, 2.0, black);
    let [shadowed] = bake(&blocked, &[Vec3::new(0.0, 1.0, 0.0)], settings(64, 1))[..] else {
        panic!("one probe in, one probe out");
    };
    assert_eq!(shadowed, ShL1::default());

    // Determinism across thread counts with a soft baked light.
    let mut soft = BakeScene::new();
    soft.baked_lights.push(BakeLight::Point {
        position: Vec3::new(0.0, 3.0, 0.0),
        color: Vec3::ONE,
        intensity: 800.0,
        range: 20.0,
        radius: 0.4,
    });
    let positions: Vec<Vec3> = (0..24).map(|i| Vec3::new(-3.0 + 0.25 * i as f32, 0.0, 0.0)).collect();
    let seeded = |threads| BakeSettings {
        samples: 32,
        bounces: 0,
        seed: 19,
        threads,
    };
    let single = bake(&soft, &positions, seeded(1));
    assert_eq!(bake(&soft, &positions, seeded(4)), single);
    assert_eq!(bake(&soft, &positions, seeded(0)), single);
}

mod cancellation;
