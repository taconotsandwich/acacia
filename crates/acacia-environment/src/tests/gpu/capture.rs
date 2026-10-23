//! The sky the scene is lit by, captured in the frame graph of a pipeline
//! that draws one and filtered into its image-based lighting: the
//! atmosphere's against the CPU model, a cubemap's against its faces.

use acacia_app::App;
use acacia_core::AssetId;
use acacia_ecs::GlobalTransform3D;
use acacia_gpu::api::{
    Extent3d, Origin3d, TexelCopyBufferLayout, TexelCopyTextureInfo, TextureAspect,
    TextureDimension, TextureFormat, TextureUsages,
};
use acacia_gpu::{GpuDevice, TextureHandle, TextureStore};
use acacia_light3d::{
    AtmosphereLight, DirectionalLight3D, IblBrdfLut, IblDiffuseIrradiance, IblPrefilteredEnv,
    IRRADIANCE_FACE_SIZE, PREFILTER_BASE_SIZE, PREFILTER_MIP_COUNT,
};
use acacia_render3d::skybox::Skybox;
use acacia_render3d::SkyEnvironmentUpdate;
use glam::{Quat, Vec3};

use super::sky_view::{set_output, spawn_light, sun, towards};
use super::{
    atmosphere, read_table, read_texture, reference, render, render_with, worst_error, BUILD,
    CAPTURE,
};
use crate::atmosphere_luts::{AtmosphereLuts, GpuSkyLight, GpuSkyView, MULTISCATTERING_SIZE};
use crate::environment_capture::EnvironmentCapture;
use crate::{Atmosphere, SkyCubemap};

/// The texels across each face of the captured cube.
pub(super) const SIZE: u32 = PREFILTER_BASE_SIZE;
/// The columns and rows compared on each face: both edges, the quarters,
/// and both sides of the middle, where the side faces cross the horizon.
const SAMPLED: [u32; 8] = [0, 21, 42, 63, 64, 85, 106, 127];
/// Directions this close to the horizon, in the cosine of their zenith
/// angle, are held apart: those below it meet the ground a kilometre or so
/// away, at a distance that turns on the last digits of the cosine, which
/// the GPU and the CPU round differently.
const GRAZING: f32 = 0.02;
/// The capture marches the sky as the sky-view table does and reads the
/// lights' transmittance from the table, filtered, where the CPU twin
/// integrates it. Twice the worst error measured, rounded up: 0.0020 away
/// from the horizon and 0.017 near it, on both device paths.
const TOLERANCE: f32 = 0.004;
const GRAZING_TOLERANCE: f32 = 0.04;
/// The capture of a cubemap is a filtered read of it, stored in half floats:
/// 0.00072 measured.
const CUBEMAP_TOLERANCE: f32 = 0.002;
/// How far from a face's edge, from 0 there to 1 at its centre, the read of
/// a source face must be to stay on that face: filtering across the edge
/// blends in the face beside it. Some three texels of the 64 across the
/// test's faces.
const EDGE: f32 = 0.1;
/// Mip 0 of the prefiltered environment is a filtered read of the cube at
/// each texel's centre, which the read's sub-texel rounding moves: 0.00098
/// measured away from the horizon. Near it the read blends in a little of
/// the far brighter sky above, 23% at a texel just below it, so the cube
/// itself is held to the CPU model there.
const MIRROR_TOLERANCE: f32 = 0.002;
/// Each prefiltered mip of a uniform sky is a weighted mean of it, which
/// only rounding moves: 0.00072 measured.
const FILTER_TOLERANCE: f32 = 0.002;
/// The irradiance sums the cosine lobe in fixed angular steps, which comes
/// out some 0.3% low: 0.0034 measured.
const IRRADIANCE_TOLERANCE: f32 = 0.007;

/// One colour per face of the turned sky, from +X to -Z, each channel lit
/// so that no texel is held to the error floor.
pub(super) const FACES: [[u8; 4]; 6] = [
    [255, 40, 40, 255],
    [40, 255, 40, 255],
    [40, 40, 255, 255],
    [255, 255, 40, 255],
    [40, 255, 255, 255],
    [255, 40, 255, 255],
];
/// The large sky's first mip and its second, which the capture reads.
pub(super) const SKY: [u8; 4] = [200, 150, 100, 255];
const MIP_SKY: [u8; 4] = [60, 120, 240, 255];

/// The direction through the centre of texel `(x, y)` of `face` of a cube
/// `size` texels across, as `shaders/common/cube_face.wgsl` places it.
fn texel_direction(face: u32, x: u32, y: u32, size: u32) -> Vec3 {
    let s = (x as f32 + 0.5) / size as f32 * 2.0 - 1.0;
    let t = (y as f32 + 0.5) / size as f32 * 2.0 - 1.0;
    match face {
        0 => Vec3::new(1.0, -t, -s),
        1 => Vec3::new(-1.0, -t, s),
        2 => Vec3::new(s, 1.0, t),
        3 => Vec3::new(s, -1.0, -t),
        4 => Vec3::new(s, -t, 1.0),
        _ => Vec3::new(-s, -t, -1.0),
    }
    .normalize()
}

/// The direction texel `(x, y)` of the captured cube points in, its faces
/// stacked one above the other from +X to -Z as they are read back.
pub(super) fn cube_direction(x: u32, y: u32) -> Vec3 {
    texel_direction(y / SIZE, x, y % SIZE, SIZE)
}

pub(super) fn cube_size(size: u32) -> Extent3d {
    Extent3d {
        width: size,
        height: size,
        depth_or_array_layers: 6,
    }
}

/// The cube the capture stored the sky into, before its filtering.
pub(super) fn read_capture(app: &App, gpu: &GpuDevice) -> Vec<Vec3> {
    let cube = app
        .world
        .resource::<EnvironmentCapture>()
        .cube()
        .expect("the capture is made");
    read_texture(gpu, &cube, 0, cube_size(SIZE))
}

/// Mip `mip` of the world's prefiltered environment. The first holds the
/// captured cube, which a mirror reflects unfiltered.
fn read_prefiltered(app: &App, gpu: &GpuDevice, mip: u32) -> Vec<Vec3> {
    let texture = app.world.resource::<IblPrefilteredEnv>().texture.clone();
    read_texture(gpu, &texture, mip, cube_size(SIZE >> mip))
}

fn read_irradiance(app: &App, gpu: &GpuDevice) -> Vec<Vec3> {
    let texture = app.world.resource::<IblDiffuseIrradiance>().texture.clone();
    read_texture(gpu, &texture, 0, cube_size(IRRADIANCE_FACE_SIZE))
}

fn captures(app: &App) -> u64 {
    app.world.resource::<EnvironmentCapture>().count()
}

/// Whether the world holds the capture's lighting: the prefiltered
/// environment and the irradiance, which come and go together.
fn has_lighting(app: &App) -> bool {
    let prefiltered = app.world.get_resource::<IblPrefilteredEnv>().is_some();
    let irradiance = app.world.get_resource::<IblDiffuseIrradiance>().is_some();
    assert_eq!(prefiltered, irradiance, "the lighting comes whole");
    prefiltered
}

fn has_brdf(app: &App) -> bool {
    app.world.get_resource::<IblBrdfLut>().is_some()
}

/// The view the scene's atmosphere is captured from.
fn capture_view(app: &App) -> GpuSkyView {
    let luts = app.world.resource::<AtmosphereLuts>();
    let (_, view, _) = luts
        .capture(&app.world)
        .expect("the atmosphere is captured");
    view
}

fn assert_capture_view(view: &GpuSkyView, radius: f32, lights: [GpuSkyLight; 2]) {
    assert!(
        (view.radius - radius).abs() < 1e-4,
        "radius {} is not {radius}",
        view.radius
    );
    for (actual, expected) in view.lights.iter().zip(lights) {
        assert_eq!(actual.disc(), (1.0, 0.0), "the capture leaves discs out");
        assert!(
            actual.direction().abs_diff_eq(expected.direction(), 1e-5)
                && actual.illuminance().abs_diff_eq(
                    expected.illuminance(),
                    1e-5 * expected.illuminance().max_element()
                ),
            "light {actual:?} is not {expected:?}"
        );
    }
}

/// The sampled texels of the captured cube near the horizon, or away from
/// it.
fn sampled(grazing: bool) -> Vec<[u32; 2]> {
    (0..6)
        .flat_map(|face| {
            SAMPLED
                .iter()
                .flat_map(move |&y| SAMPLED.map(|x| [x, face * SIZE + y]))
        })
        .filter(|&[x, y]| (cube_direction(x, y).y.abs() < GRAZING) == grazing)
        .collect()
}

/// The captured cube against the CPU model of the sky seen from `view`, at
/// the sampled texels, and mip 0 of the prefiltered environment against the
/// cube away from the horizon.
fn check_sky(app: &App, gpu: &GpuDevice, view: &GpuSkyView) {
    let [_, multiscattering] = app
        .world
        .resource::<AtmosphereLuts>()
        .textures()
        .expect("the tables are made");
    let multiscattering = read_table(app, gpu, multiscattering, MULTISCATTERING_SIZE);
    let multiscattering_size = [MULTISCATTERING_SIZE.width, MULTISCATTERING_SIZE.height];
    let cube = read_capture(app, gpu);
    let medium = Atmosphere::default().medium();
    for (grazing, tolerance) in [(false, TOLERANCE), (true, GRAZING_TOLERANCE)] {
        let (error, at) = worst_error(&cube, SIZE, &sampled(grazing), |x, y| {
            reference::sky_luminance(
                &medium,
                view,
                &multiscattering,
                multiscattering_size,
                cube_direction(x, y),
            )
        });
        eprintln!("atmosphere capture (grazing {grazing}): worst error {error} at {at}");
        assert!(
            error <= tolerance,
            "atmosphere capture (grazing {grazing}) error {error} exceeds {tolerance} at {at}"
        );
    }
    let mirror = read_prefiltered(app, gpu, 0);
    let (error, at) = worst_error(&mirror, SIZE, &sampled(false), |x, y| {
        cube[(y * SIZE + x) as usize]
    });
    eprintln!("atmosphere mirror: worst error {error} at {at}");
    assert!(
        error <= MIRROR_TOLERANCE,
        "atmosphere mirror error {error} exceeds {MIRROR_TOLERANCE} at {at}"
    );
}

/// The capture holds the atmosphere's sky seen from the world's origin, lit
/// by the atmosphere lights without their discs or any view's pre-exposure,
/// and runs again only when that sky changes, or every frame for a pipeline
/// that asks; the world's lighting follows the scene's sky.
pub(super) fn check_atmosphere_capture(gpu: &GpuDevice) {
    let mut app = super::app(gpu);
    assert!(render(&mut app, gpu).is_empty(), "no sky");
    assert!(!has_brdf(&app));
    assert!(!has_lighting(&app));
    // A view's pre-exposure is not the capture's.
    set_output(&mut app, None, 1.0e-4);

    let entity = app.world.spawn();
    app.world.insert(entity, Atmosphere::default());
    let sun_color = Vec3::new(1.0, 0.96, 0.9);
    let sun_towards = towards(20.0, 30.0);
    let primary = spawn_light(
        &mut app,
        DirectionalLight3D {
            angular_diameter: 5.0,
            ..sun(AtmosphereLight::Primary, sun_color, 100_000.0)
        },
        sun_towards,
    );
    let moon_color = Vec3::new(0.8, 0.85, 1.0);
    let moon_towards = towards(60.0, 200.0);
    spawn_light(
        &mut app,
        sun(AtmosphereLight::Secondary, moon_color, 50.0),
        moon_towards,
    );
    assert_eq!(render(&mut app, gpu), [BUILD[0], BUILD[1], CAPTURE]);
    assert_eq!(captures(&app), 1);
    assert!(has_brdf(&app));
    assert!(!has_lighting(&app), "the lighting waits for its capture");
    assert!(render(&mut app, gpu).is_empty(), "the sky is unchanged");
    assert!(has_lighting(&app));

    let view = capture_view(&app);
    // A little above the ground at the origin, which is at sea level.
    let radius = Atmosphere::default().planet_radius + 0.01;
    assert_capture_view(
        &view,
        radius,
        [
            GpuSkyLight::new(sun_towards, sun_color * 100_000.0),
            GpuSkyLight::new(moon_towards, moon_color * 50.0),
        ],
    );
    check_sky(&app, gpu, &view);
    assert!(read_irradiance(&app, gpu)
        .iter()
        .all(|texel| texel.is_finite() && texel.min_element() >= 0.0));

    // The sun moves: the sky changes, but not the medium the tables hold.
    app.world
        .get_component_mut::<GlobalTransform3D>(primary)
        .expect("the sun's transform")
        .rotation = Quat::from_rotation_arc(Vec3::Z, -towards(40.0, 120.0));
    assert_eq!(render(&mut app, gpu), [CAPTURE]);
    assert!(render(&mut app, gpu).is_empty());

    atmosphere(&mut app, entity).haze = 4.0;
    assert_eq!(render(&mut app, gpu), [BUILD[0], BUILD[1], CAPTURE]);
    assert!(render(&mut app, gpu).is_empty());
    for _ in 0..2 {
        assert_eq!(
            render_with(&mut app, gpu, SkyEnvironmentUpdate::EveryFrame),
            [CAPTURE]
        );
    }
    assert_eq!(captures(&app), 5);

    app.world.set_component_enabled::<Atmosphere>(entity, false);
    assert!(render_with(&mut app, gpu, SkyEnvironmentUpdate::EveryFrame).is_empty());
    assert!(!has_lighting(&app), "without a sky, no light from one");
    assert!(has_brdf(&app));
    app.world.set_component_enabled::<Atmosphere>(entity, true);
    assert!(render(&mut app, gpu).is_empty(), "the cube still holds it");
    assert!(has_lighting(&app));
    assert_eq!(captures(&app), 5);
}

/// A cubemap sky in the world's store, `size` texels across: mip `mip` of
/// face `face` all `colors[mip][face]`.
pub(super) fn cubemap(
    app: &mut App,
    gpu: &GpuDevice,
    size: u32,
    colors: &[[[u8; 4]; 6]],
) -> TextureHandle {
    let textures = app.world.resource_mut::<TextureStore>();
    let handle = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: "environment capture test sky",
            size: cube_size(size),
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::COPY_DST | TextureUsages::TEXTURE_BINDING,
            mip_level_count: colors.len() as u32,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    );
    let texture = textures.texture(handle).expect("the sky's texture").clone();
    for (mip, faces) in (0..).zip(colors) {
        let side = size >> mip;
        let data: Vec<u8> = faces
            .iter()
            .flat_map(|color| color.repeat((side * side) as usize))
            .collect();
        let submission = gpu
            .write_texture(
                TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: mip,
                    origin: Origin3d::default(),
                    aspect: TextureAspect::All,
                },
                &data,
                TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(side * 4),
                    rows_per_image: Some(side),
                },
                cube_size(side),
            )
            .expect("upload the sky");
        gpu.wait_for(submission).expect("upload the sky");
    }
    handle
}

fn color(texel: [u8; 4]) -> Vec3 {
    Vec3::new(texel[0].into(), texel[1].into(), texel[2].into()) / 255.0
}

/// The direction a cubemap sky turned `degrees` about +Y is read along for
/// `direction`, as the sky drawn reads it.
fn inverse_yaw(direction: Vec3, degrees: f32) -> Vec3 {
    Quat::from_rotation_y(-degrees.to_radians()) * direction
}

/// The face of a cube a read along `direction` lands on, as cube sampling
/// picks it, and how far from the face's edge: 0 there, 1 at its centre.
fn source_face(direction: Vec3) -> (usize, f32) {
    let size = direction.abs();
    let (face, major, minor) = if size.x >= size.y && size.x >= size.z {
        (usize::from(direction.x < 0.0), size.x, size.y.max(size.z))
    } else if size.y >= size.z {
        (
            2 + usize::from(direction.y < 0.0),
            size.y,
            size.x.max(size.z),
        )
    } else {
        (
            4 + usize::from(direction.z < 0.0),
            size.z,
            size.x.max(size.y),
        )
    };
    (face, 1.0 - minor / major)
}

/// The captured cube against the faces of the turned sky, turned by
/// `rotation` and scaled by `luminance`, at every texel whose read stays
/// clear of a face's edge.
fn check_turned(app: &App, gpu: &GpuDevice, rotation: f32, luminance: f32) {
    let cube = read_capture(app, gpu);
    let read = |x, y| source_face(inverse_yaw(cube_direction(x, y), rotation));
    let texels: Vec<[u32; 2]> = (0..6 * SIZE)
        .flat_map(|y| (0..SIZE).map(move |x| [x, y]))
        .filter(|&[x, y]| read(x, y).1 >= EDGE)
        .collect();
    let (error, at) = worst_error(&cube, SIZE, &texels, |x, y| {
        color(FACES[read(x, y).0]) * luminance
    });
    let what = format!("cubemap capture ({rotation} degrees, {luminance} cd/m^2)");
    eprintln!("{what}: worst error {error} at {at}");
    assert!(
        error <= CUBEMAP_TOLERANCE,
        "{what} error {error} exceeds {CUBEMAP_TOLERANCE} at {at}"
    );
}

/// Every texel of `texels` against `expected`, relative to it.
fn assert_uniform(texels: &[Vec3], expected: Vec3, tolerance: f32, what: &str) {
    let (error, at) = texels
        .iter()
        .zip(0..)
        .map(|(texel, index)| {
            let error = if texel.is_finite() {
                ((*texel - expected).abs() / expected).max_element()
            } else {
                f32::INFINITY
            };
            (error, index)
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .expect("texels to compare");
    eprintln!("{what}: worst error {error} at texel {at}");
    assert!(
        error <= tolerance,
        "{what} error {error} exceeds {tolerance} at texel {at}: {:?}, not {expected:?}",
        texels[at]
    );
}

/// A uniform sky filters to itself: in every prefiltered mip, and in the
/// irradiance up to its fixed steps.
fn check_uniform(app: &App, gpu: &GpuDevice, expected: Vec3) {
    for mip in 0..PREFILTER_MIP_COUNT {
        assert_uniform(
            &read_prefiltered(app, gpu, mip),
            expected,
            FILTER_TOLERANCE,
            &format!("prefiltered mip {mip}"),
        );
    }
    assert_uniform(
        &read_irradiance(app, gpu),
        expected,
        IRRADIANCE_TOLERANCE,
        "irradiance",
    );
}

fn is_black(app: &App, gpu: &GpuDevice) -> bool {
    read_prefiltered(app, gpu, 0)
        .iter()
        .all(|texel| *texel == Vec3::ZERO)
}

/// The capture holds the enabled, loaded skybox turned by its rotation and
/// scaled by its luminance, read from the source mip of the capture's size,
/// and runs again when one of those changes. The scene's atmosphere comes
/// before it, unless the scene authors a cubemap sky.
pub(super) fn check_cubemap_capture(gpu: &GpuDevice) {
    let mut app = super::app(gpu);
    app.world.insert_resource(Skybox {
        enabled: true,
        ..Skybox::default()
    });
    assert!(render(&mut app, gpu).is_empty(), "no cubemap loaded");

    let turned = cubemap(&mut app, gpu, 64, &[FACES]);
    app.world.insert_resource(Skybox {
        cubemap: turned,
        intensity: 2000.0,
        rotation: 90.0,
        enabled: true,
    });
    assert_eq!(render(&mut app, gpu), [CAPTURE]);
    assert!(has_brdf(&app));
    assert!(!has_lighting(&app), "the lighting waits for its capture");
    assert!(render(&mut app, gpu).is_empty(), "the sky is unchanged");
    assert!(has_lighting(&app));
    check_turned(&app, gpu, 90.0, 2000.0);
    app.world.resource_mut::<Skybox>().rotation = 0.0;
    assert_eq!(render(&mut app, gpu), [CAPTURE]);
    check_turned(&app, gpu, 0.0, 2000.0);
    app.world.resource_mut::<Skybox>().intensity = 500.0;
    assert_eq!(render(&mut app, gpu), [CAPTURE]);
    check_turned(&app, gpu, 0.0, 500.0);
    assert!(render(&mut app, gpu).is_empty(), "the sky is unchanged");

    app.world.resource_mut::<Skybox>().enabled = false;
    assert!(render(&mut app, gpu).is_empty(), "no sky");
    assert!(!has_lighting(&app), "without a sky, no light from one");
    app.world.resource_mut::<Skybox>().enabled = true;
    assert!(render(&mut app, gpu).is_empty(), "the cube still holds it");
    assert!(has_lighting(&app));
    assert_eq!(captures(&app), 3);

    // Twice the capture's size: the capture reads the second mip.
    let large = cubemap(&mut app, gpu, 2 * SIZE, &[[SKY; 6], [MIP_SKY; 6]]);
    app.world.resource_mut::<Skybox>().cubemap = large;
    assert_eq!(render(&mut app, gpu), [CAPTURE]);
    let uniform = color(MIP_SKY) * 500.0;
    check_uniform(&app, gpu, uniform);

    // Lit by no light, the atmosphere's sky is black.
    let entity = app.world.spawn();
    app.world.insert(entity, Atmosphere::default());
    assert_eq!(render(&mut app, gpu), [BUILD[0], BUILD[1], CAPTURE]);
    assert!(is_black(&app, gpu), "the atmosphere comes first");
    let authored = app.world.spawn();
    app.world.insert(
        authored,
        SkyCubemap {
            positive_x: AssetId::new(),
            negative_x: AssetId::new(),
            positive_y: AssetId::new(),
            negative_y: AssetId::new(),
            positive_z: AssetId::new(),
            negative_z: AssetId::new(),
            ..SkyCubemap::default()
        },
    );
    assert_eq!(render(&mut app, gpu), [CAPTURE]);
    assert_uniform(
        &read_prefiltered(&app, gpu, 0),
        uniform,
        FILTER_TOLERANCE,
        "an authored cubemap sky",
    );
    app.world.remove::<SkyCubemap>(authored);
    assert_eq!(render(&mut app, gpu), [CAPTURE]);
    assert!(is_black(&app, gpu), "the atmosphere again");
}
