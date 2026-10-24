//! The sky's irradiance, projected to L2 spherical harmonics after each
//! capture: the coefficients against a CPU projection of the captured cube,
//! and what they say a Lambertian surface reflects against the cube's own
//! light summed texel by texel.

use std::f64::consts::PI;

use acacia_app::App;
use acacia_gpu::api::Texture;
use acacia_gpu::GpuDevice;
use acacia_light3d::{
    AtmosphereLight, EnvironmentLighting, IblPrefilteredEnv, ENVIRONMENT_SH_COEFFICIENTS,
};
use acacia_render3d::skybox::Skybox;
use acacia_render3d::SkyEnvironmentUpdate;
use glam::{DVec3, Vec3};

use super::capture::{cube_direction, cube_size, cubemap, read_capture, FACES, SIZE, SKY};
use super::sky_view::{spawn_light, sun, towards};
use super::{read_texture, render, render_with, BUILD, CAPTURE};
use crate::Atmosphere;

/// The GPU's coefficients against the CPU's, relative to the largest
/// channel of the first: the GPU sums in f32 and takes each texel's solid
/// angle at its centre, which the whole cube sums 1.5e-5 over, where the
/// CPU sums in f64 and takes each texel's exact solid angle: 1.7e-5
/// measured under either sky.
const PROJECTION_TOLERANCE: f64 = 4e-5;
/// What the coefficients say a surface reflects against the cube's light,
/// relative to the brightest: L2 leaves out the irradiance's bands from
/// l = 4 on, which the atmosphere's sun and horizon need most. 0.027
/// measured facing up under the atmosphere, 0.0058 under the cubemap.
const ATMOSPHERE_IRRADIANCE_TOLERANCE: f64 = 0.06;
const CUBEMAP_IRRADIANCE_TOLERANCE: f64 = 0.012;
/// A uniform sky's coefficients: its radiance and nothing else, up to the
/// texel centres' solid angles (1.5e-5 measured).
const UNIFORM_TOLERANCE: f64 = 4e-5;

/// Each coefficient's basis constant squared times its band's share of the
/// cosine lobe, over pi: what `shaders/sky/capture_sh.wgsl` folds in.
const FOLD: [f64; ENVIRONMENT_SH_COEFFICIENTS] = [
    1.0 / (4.0 * PI),
    1.0 / (2.0 * PI),
    1.0 / (2.0 * PI),
    1.0 / (2.0 * PI),
    15.0 / (16.0 * PI),
    15.0 / (16.0 * PI),
    5.0 / (64.0 * PI),
    15.0 / (16.0 * PI),
    15.0 / (64.0 * PI),
];

/// The polynomials of `shaders/common/sh_l2.wgsl` along `d`.
fn basis(d: DVec3) -> [f64; ENVIRONMENT_SH_COEFFICIENTS] {
    [
        1.0,
        d.x,
        d.y,
        d.z,
        d.x * d.y,
        d.y * d.z,
        3.0 * d.z * d.z - 1.0,
        d.x * d.z,
        d.x * d.x - d.y * d.y,
    ]
}

/// The solid angle texel `(x, y)` of a face `SIZE` texels across subtends.
fn solid_angle(x: u32, y: u32) -> f64 {
    let edge = |texel: u32| f64::from(texel) / f64::from(SIZE) * 2.0 - 1.0;
    let corner = |u: f64, v: f64| (u * v).atan2((u * u + v * v + 1.0).sqrt());
    let (u0, u1, v0, v1) = (edge(x), edge(x + 1), edge(y), edge(y + 1));
    corner(u0, v0) - corner(u0, v1) - corner(u1, v0) + corner(u1, v1)
}

/// One texel of the captured cube: its radiance, direction and solid angle.
struct Texel {
    radiance: DVec3,
    direction: DVec3,
    solid_angle: f64,
}

fn texels(cube: &[Vec3]) -> Vec<Texel> {
    (0..6 * SIZE)
        .flat_map(|y| (0..SIZE).map(move |x| (x, y)))
        .map(|(x, y)| Texel {
            radiance: cube[(y * SIZE + x) as usize].as_dvec3(),
            direction: cube_direction(x, y).as_dvec3(),
            solid_angle: solid_angle(x, y % SIZE),
        })
        .collect()
}

/// The cube's irradiance projected on the CPU, folded as on the GPU.
fn project(texels: &[Texel]) -> [DVec3; ENVIRONMENT_SH_COEFFICIENTS] {
    let mut sums = [DVec3::ZERO; ENVIRONMENT_SH_COEFFICIENTS];
    for texel in texels {
        for (sum, polynomial) in sums.iter_mut().zip(basis(texel.direction)) {
            *sum += texel.radiance * polynomial * texel.solid_angle;
        }
    }
    std::array::from_fn(|k| sums[k] * FOLD[k])
}

/// What a white Lambertian surface facing `normal` reflects of the cube's
/// light: its irradiance over pi.
fn reflected(texels: &[Texel], normal: DVec3) -> DVec3 {
    texels
        .iter()
        .map(|texel| texel.radiance * normal.dot(texel.direction).max(0.0) * texel.solid_angle)
        .sum::<DVec3>()
        / PI
}

/// What the coefficients say that surface reflects.
fn evaluate(sh: &[DVec3; ENVIRONMENT_SH_COEFFICIENTS], normal: DVec3) -> DVec3 {
    sh.iter().zip(basis(normal)).map(|(c, p)| *c * p).sum()
}

/// The axes and the directions to the cube's corners.
fn normals() -> Vec<DVec3> {
    let sign = |bit: bool| if bit { -1.0 } else { 1.0 };
    let corners = (0..8)
        .map(|i| DVec3::new(sign(i & 1 != 0), sign(i & 2 != 0), sign(i & 4 != 0)).normalize());
    [
        DVec3::X,
        DVec3::NEG_X,
        DVec3::Y,
        DVec3::NEG_Y,
        DVec3::Z,
        DVec3::NEG_Z,
    ]
    .into_iter()
    .chain(corners)
    .collect()
}

fn version(app: &App) -> Option<u64> {
    app.world
        .get_resource::<EnvironmentLighting>()
        .map(|lighting| lighting.version)
}

/// The world's coefficients, read back.
fn read_sh(app: &App, gpu: &GpuDevice) -> [DVec3; ENVIRONMENT_SH_COEFFICIENTS] {
    let sh = &app.world.resource::<EnvironmentLighting>().sh;
    let bytes = pollster::block_on(gpu.read_buffer(sh, 0..sh.size(), None))
        .expect("read the coefficients back");
    let values: Vec<f32> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|bytes| f32::from_ne_bytes(*bytes))
        .collect();
    assert_eq!(values.len(), 4 * ENVIRONMENT_SH_COEFFICIENTS);
    std::array::from_fn(|k| Vec3::from_slice(&values[4 * k..]).as_dvec3())
}

/// The coefficients against the CPU projection of the captured cube.
fn project_capture(
    app: &App,
    gpu: &GpuDevice,
    what: &str,
) -> (Vec<Texel>, [DVec3; ENVIRONMENT_SH_COEFFICIENTS]) {
    let texels = texels(&read_capture(app, gpu));
    let sh = read_sh(app, gpu);
    let expected = project(&texels);
    let scale = expected[0].max_element();
    let (error, at) = sh
        .iter()
        .zip(&expected)
        .map(|(actual, expected)| ((*actual - *expected).abs() / scale).max_element())
        .zip(0..)
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .expect("coefficients to compare");
    eprintln!(
        "{what} projection: worst error {error} at coefficient {at}: GPU {:?}, CPU {:?}",
        sh[at], expected[at]
    );
    assert!(
        error <= PROJECTION_TOLERANCE,
        "{what} projection error {error} exceeds {PROJECTION_TOLERANCE} at coefficient {at}: \
         GPU {:?}, CPU {:?}",
        sh[at],
        expected[at]
    );

    (texels, sh)
}

pub(super) fn check_captured_coefficients(app: &App, gpu: &GpuDevice, what: &str) {
    let _ = project_capture(app, gpu, what);
}

fn check_projection(app: &App, gpu: &GpuDevice, what: &str, irradiance_tolerance: f64) {
    let (texels, sh) = project_capture(app, gpu, what);
    let pairs: Vec<(DVec3, DVec3, DVec3)> = normals()
        .into_iter()
        .map(|normal| (normal, evaluate(&sh, normal), reflected(&texels, normal)))
        .collect();
    let peak = pairs
        .iter()
        .map(|(_, _, summed)| summed.max_element())
        .fold(0.0, f64::max);
    let (error, (normal, actual, summed)) = pairs
        .iter()
        .map(|&(normal, actual, summed)| {
            (
                ((actual - summed).abs() / peak).max_element(),
                (normal, actual, summed),
            )
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .expect("normals to compare");
    eprintln!(
        "{what} irradiance: worst error {error} facing {normal:?}: SH {actual:?}, summed {summed:?}"
    );
    assert!(
        error <= irradiance_tolerance,
        "{what} irradiance error {error} exceeds {irradiance_tolerance} facing {normal:?}: \
         SH {actual:?}, summed {summed:?}"
    );
}

/// A uniform sky's coefficients: its radiance first, and nothing after.
fn check_uniform(app: &App, gpu: &GpuDevice) {
    let cube: Vec<DVec3> = read_capture(app, gpu)
        .iter()
        .map(|texel| texel.as_dvec3())
        .collect();
    let radiance = cube.iter().sum::<DVec3>() / cube.len() as f64;
    assert!(
        cube.iter()
            .all(|texel| ((*texel - radiance).abs() / radiance).max_element() < UNIFORM_TOLERANCE),
        "the captured sky is uniform"
    );
    let sh = read_sh(app, gpu);
    let (error, at) = sh
        .iter()
        .zip(0..)
        .map(|(actual, k)| {
            let expected = if k == 0 { radiance } else { DVec3::ZERO };
            (
                ((*actual - expected).abs() / radiance.max_element()).max_element(),
                k,
            )
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .expect("coefficients to compare");
    eprintln!("uniform sky: worst error {error} at coefficient {at}");
    assert!(
        error <= UNIFORM_TOLERANCE,
        "uniform sky error {error} exceeds {UNIFORM_TOLERANCE} at coefficient {at}: {:?} under \
         {radiance:?}",
        sh[at]
    );
}

/// The atmosphere's sky, captured, projects to the coefficients the world's
/// environment lighting holds once the capture ran.
pub(super) fn check_atmosphere_sh(gpu: &GpuDevice) {
    let mut app = super::app(gpu);
    let entity = app.world.spawn();
    app.world.insert(entity, Atmosphere::default());
    spawn_light(
        &mut app,
        sun(
            AtmosphereLight::Primary,
            Vec3::new(1.0, 0.96, 0.9),
            100_000.0,
        ),
        towards(20.0, 30.0),
    );
    assert_eq!(render(&mut app, gpu), [BUILD[0], BUILD[1], CAPTURE]);
    assert_eq!(version(&app), None, "the lighting waits for its capture");
    assert!(render(&mut app, gpu).is_empty());
    assert_eq!(version(&app), Some(1));
    check_projection(&app, gpu, "atmosphere", ATMOSPHERE_IRRADIANCE_TOLERANCE);
}

/// A cubemap sky projects as the atmosphere's does, and the world's
/// environment lighting holds the prefiltered cube, counts the captures
/// run before each frame and goes with the sky.
pub(super) fn check_cubemap_sh(gpu: &GpuDevice) {
    let mut app = super::app(gpu);
    let turned = cubemap(&mut app, gpu, 64, &[FACES]);
    app.world.insert_resource(Skybox {
        cubemap: turned,
        intensity: 2000.0,
        rotation: 90.0,
        enabled: true,
    });
    assert_eq!(render(&mut app, gpu), [CAPTURE]);
    assert_eq!(version(&app), None, "the lighting waits for its capture");
    assert!(render(&mut app, gpu).is_empty());
    assert_eq!(version(&app), Some(1));
    check_projection(
        &app,
        gpu,
        "cubemap turned 90 degrees",
        CUBEMAP_IRRADIANCE_TOLERANCE,
    );
    let cube = |texture: &Texture| read_texture(gpu, texture, 0, cube_size(SIZE));
    assert_eq!(
        cube(&app.world.resource::<EnvironmentLighting>().cube.texture),
        cube(&app.world.resource::<IblPrefilteredEnv>().texture),
        "the lighting holds the prefiltered environment"
    );

    app.world.resource_mut::<Skybox>().rotation = 0.0;
    assert_eq!(render(&mut app, gpu), [CAPTURE]);
    assert_eq!(version(&app), Some(1), "the captures run before the frame");
    assert!(render(&mut app, gpu).is_empty());
    assert_eq!(version(&app), Some(2));
    check_projection(&app, gpu, "cubemap", CUBEMAP_IRRADIANCE_TOLERANCE);
    for _ in 0..2 {
        assert_eq!(
            render_with(&mut app, gpu, SkyEnvironmentUpdate::EveryFrame),
            [CAPTURE]
        );
    }
    assert!(render(&mut app, gpu).is_empty());
    assert_eq!(version(&app), Some(4));

    app.world.resource_mut::<Skybox>().enabled = false;
    assert!(render(&mut app, gpu).is_empty(), "no sky");
    assert_eq!(version(&app), None, "without a sky, no light from one");
    app.world.resource_mut::<Skybox>().enabled = true;
    assert!(render(&mut app, gpu).is_empty(), "the cube still holds it");
    assert_eq!(version(&app), Some(4));

    let uniform = cubemap(&mut app, gpu, SIZE, &[[SKY; 6]]);
    app.world.resource_mut::<Skybox>().cubemap = uniform;
    assert_eq!(render(&mut app, gpu), [CAPTURE]);
    check_uniform(&app, gpu);
}
