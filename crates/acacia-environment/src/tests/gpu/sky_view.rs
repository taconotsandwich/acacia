//! The sky-view table each view that draws a sky builds in its graph, from
//! its camera and the scene's atmosphere lights, against the CPU model.

use acacia_core::engine::{ToGlam, ToScript};
use acacia_zone::engine::ZoneProfileHandle;
use std::sync::Arc;

use acacia_app::App;
use acacia_core::{Color, Entity, Vector3};
use acacia_ecs::WorldTransform3D;
use acacia_gpu::{GpuDevice, TexturePool};
use acacia_light3d::{AtmosphereLight, DirectionalLight3D};
use acacia_render::camera::CurrentRenderCameraOutput;
use acacia_render::{CurrentRenderCamera, engine::RhiRenderGraph};
use acacia_render3d::EnvironmentPasses;
use glam::{Quat, Vec3};

use super::{execute, read_table, reference, render, worst_error};
use crate::Atmosphere;
use crate::atmosphere_luts::{
    AtmosphereLuts, GpuSkyLight, GpuSkyView, MULTISCATTERING_SIZE, SKY_VIEW_LUT, SKY_VIEW_SIZE, prepare_sky_view,
};

/// The columns and rows compared: the longitudes on both sides of the wrap
/// and around the sun, and the zenith angles from the zenith to the nadir,
/// most of them around the horizon between the two middle rows.
const COLUMNS: [u32; 10] = [0, 16, 24, 48, 72, 95, 96, 120, 144, 191];
const ROWS: [u32; 12] = [0, 13, 27, 40, 48, 52, 53, 54, 55, 60, 80, 107];
/// The first rows below the horizon, whose rays graze the ground: their
/// distance to it turns on the last digits of the ray's zenith cosine, which
/// the GPU's trigonometry and the CPU's round differently.
const GRAZING_ROWS: [u32; 2] = [54, 55];
/// The sky-view shader reads the sun's transmittance from the table,
/// filtered, where the CPU twin integrates it: twice the worst error
/// measured away from the grazing rows (0.0055, at 20 km), rounded up.
const TOLERANCE: f32 = 0.012;
/// Twice the worst error measured in the grazing rows (0.036, near the
/// ground), rounded up.
const GRAZING_TOLERANCE: f32 = 0.08;

/// The direction towards a light `elevation` degrees above the horizon and
/// `azimuth` degrees from +x towards +z.
pub(super) fn towards(elevation: f32, azimuth: f32) -> Vec3 {
    let (elevation, azimuth) = (elevation.to_radians(), azimuth.to_radians());
    Vec3::new(
        elevation.cos() * azimuth.cos(),
        elevation.sin(),
        elevation.cos() * azimuth.sin(),
    )
}

/// A directional light shining from `towards`.
pub(super) fn spawn_light(app: &mut App, light: DirectionalLight3D, towards: Vec3) -> Entity {
    let entity = app.world.spawn();
    app.world.insert(entity, light);
    app.world.insert(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_rotation(Quat::from_rotation_arc(Vec3::Z, -towards).to_script())
            .to_world(),
    );
    entity
}

pub(super) fn sun(atmosphere_light: AtmosphereLight, color: Vec3, intensity: f32) -> DirectionalLight3D {
    DirectionalLight3D::default()
        .with_atmosphere_light(atmosphere_light)
        .with_color(Color::new(color.x, color.y, color.z, 1.0))
        .unwrap()
        .with_intensity(intensity)
        .unwrap()
}

/// The linear light of a light's `color`.
pub(super) fn linear(color: Vec3) -> Vec3 {
    Color::new(color.x, color.y, color.z, 1.0)
        .to_linear()
        .to_glam()
        .truncate()
}

/// Render `camera`'s output at `pre_exposure`, as the renderer does for a
/// view that draws a sky.
pub(super) fn set_output(app: &mut App, camera: Option<Entity>, pre_exposure: f32) {
    app.world.insert_resource(CurrentRenderCamera {
        entity: camera,
        is_main: true,
        target_texture: None,
        kind: None,
        culling_mask: u32::MAX,
    });
    app.world.insert_resource(CurrentRenderCameraOutput {
        clear_mode: acacia_render::camera::CameraClearMode::Sky,
        clears_color: true,
        clears_depth: true,
        draws_sky: true,
        environment_effects: acacia_render::EnvironmentEffects::ALL,
        pre_exposure,
        capture: false,
        jitters: false,
        motion_vectors: false,
    });
}

/// Run a frame, then prepare and build the view's share of its graph,
/// returning its sky-view table if it built one.
fn render_view(app: &mut App, gpu: &GpuDevice) -> Option<Vec<Vec3>> {
    render(app, gpu);
    prepare_sky_view(&mut app.world);
    let mut graph = RhiRenderGraph::frame_scoped(64, 64);
    graph.set_sample_count(1);
    graph.set_color_load();
    graph.set_depth_clear(true);
    let passes = Arc::clone(&app.world.resource::<EnvironmentPasses>().0);
    passes.build_view(&mut graph, &app.world);
    if graph.pass_count() == 0 {
        return None;
    }
    assert_eq!(
        acacia_render::debug::pass_names(&graph).last(),
        Some(&"atmosphere_sky_view")
    );
    graph.keep_texture(SKY_VIEW_LUT);
    let mut pool = TexturePool::new();
    execute(app, gpu, &mut graph, &mut pool);
    let (_, handle) = graph
        .take_kept_textures()
        .into_iter()
        .find(|(name, _)| name == SKY_VIEW_LUT)
        .expect("the sky-view table is kept");
    Some(read_table(app, gpu, handle, SKY_VIEW_SIZE))
}

fn assert_view(app: &App, radius: f32, lights: [GpuSkyLight; 2]) -> GpuSkyView {
    let view = app
        .world
        .resource::<AtmosphereLuts>()
        .view()
        .expect("the view has sky-view inputs");
    assert!(
        (view.radius - radius).abs() < 1e-4,
        "radius {} is not {radius}",
        view.radius
    );
    for (actual, expected) in view.lights.iter().zip(lights) {
        assert!(
            actual.direction().abs_diff_eq(expected.direction(), 1e-5)
                && actual
                    .illuminance()
                    .abs_diff_eq(expected.illuminance(), 1e-5 * expected.illuminance().max_element()),
            "light {actual:?} is not {expected:?}"
        );
    }
    view
}

fn check_table(app: &App, gpu: &GpuDevice, table: &[Vec3], view: &GpuSkyView, scene: &str) {
    let [_, multiscattering] = app
        .world
        .resource::<AtmosphereLuts>()
        .textures()
        .expect("the tables are made");
    let multiscattering = read_table(app, gpu, multiscattering, MULTISCATTERING_SIZE);
    let multiscattering_size = [MULTISCATTERING_SIZE.width, MULTISCATTERING_SIZE.height];
    let size = [SKY_VIEW_SIZE.width, SKY_VIEW_SIZE.height];
    let medium = Atmosphere::default().medium();
    for (grazing, tolerance) in [(false, TOLERANCE), (true, GRAZING_TOLERANCE)] {
        let texels: Vec<[u32; 2]> = ROWS
            .iter()
            .filter(|row| GRAZING_ROWS.contains(row) == grazing)
            .flat_map(|&y| COLUMNS.map(|x| [x, y]))
            .collect();
        let (error, at) = worst_error(table, size[0], &texels, |x, y| {
            reference::sky_view(&medium, view, &multiscattering, multiscattering_size, x, y, size)
        });
        eprintln!("sky view ({scene}, grazing {grazing}): worst error {error} at {at}");
        assert!(
            error <= tolerance,
            "sky view ({scene}, grazing {grazing}) error {error} exceeds {tolerance} at {at}"
        );
    }
}

/// The view builds its sky-view table from its camera's altitude and the
/// scene's atmosphere lights in its pre-exposed luminance, and builds none
/// without an atmosphere or a camera in the world.
pub(super) fn check_sky_view(gpu: &GpuDevice) {
    let mut app = super::app(gpu);
    super::sky::add_view(&mut app, gpu);
    let camera = app.world.spawn();
    app.world.insert(
        camera,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(30.0, 100.0, -70.0))
            .to_world(),
    );
    set_output(&mut app, Some(camera), 1.0e-4);
    assert!(render_view(&mut app, gpu).is_none(), "no atmosphere");

    let atmosphere = Atmosphere::default();
    let entity = app.world.spawn();
    app.world.insert(entity, atmosphere.clone());
    let disabled = spawn_light(
        &mut app,
        sun(AtmosphereLight::Primary, Vec3::ONE, 1.0e6),
        towards(70.0, 0.0),
    );
    app.world.set_component_enabled::<DirectionalLight3D>(disabled, false);
    let sun_color = Vec3::new(1.0, 0.96, 0.9);
    let sun_towards = towards(20.0, 30.0);
    let primary = spawn_light(
        &mut app,
        sun(AtmosphereLight::Primary, sun_color, 100_000.0),
        sun_towards,
    );
    spawn_light(
        &mut app,
        sun(AtmosphereLight::Primary, Vec3::ONE, 1.0e6),
        towards(45.0, 90.0),
    );
    spawn_light(
        &mut app,
        sun(AtmosphereLight::None, Vec3::ONE, 1.0e9),
        towards(10.0, 200.0),
    );
    let table = render_view(&mut app, gpu).expect("the view builds its sky-view table");
    let ground_radius = atmosphere.planet_radius + (100.0 - atmosphere.sea_level) * 1.0e-3;
    let view = assert_view(
        &app,
        ground_radius,
        [
            GpuSkyLight::new(sun_towards, linear(sun_color) * 100_000.0 * 1.0e-4),
            GpuSkyLight::default(),
        ],
    );
    check_table(&app, gpu, &table, &view, "near the ground, by day");

    set_output(&mut app, None, 1.0e-4);
    assert!(render_view(&mut app, gpu).is_none(), "no camera");
    app.world.remove::<WorldTransform3D>(camera);
    set_output(&mut app, Some(camera), 1.0e-4);
    assert!(render_view(&mut app, gpu).is_none(), "no camera transform");

    let high = app.world.spawn();
    app.world.insert(
        high,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(0.0, 20_000.0, 0.0))
            .to_world(),
    );
    set_output(&mut app, Some(high), 0.02);
    // Below the horizon, but above the planet's edge seen from 20 km.
    let sun_towards = towards(-3.0, 30.0);
    let mut sun_wt = app
        .world
        .get_component_mut::<WorldTransform3D>(primary)
        .expect("the sun's transform");
    *sun_wt = acacia_ecs::engine::world_transform_3d(
        sun_wt.position().to_glam(),
        Quat::from_rotation_arc(Vec3::Z, -sun_towards),
        sun_wt.scale().to_glam(),
    );
    let moon_color = Vec3::new(0.8, 0.85, 1.0);
    let moon_towards = towards(60.0, 200.0);
    spawn_light(
        &mut app,
        sun(AtmosphereLight::Secondary, moon_color, 50.0),
        moon_towards,
    );
    let table = render_view(&mut app, gpu).expect("the view builds its sky-view table");
    let high_radius = atmosphere.planet_radius + (20_000.0 - atmosphere.sea_level) * 1.0e-3;
    let view = assert_view(
        &app,
        high_radius,
        [
            GpuSkyLight::new(sun_towards, linear(sun_color) * 100_000.0 * 0.02),
            GpuSkyLight::new(moon_towards, linear(moon_color) * 50.0 * 0.02),
        ],
    );
    check_table(&app, gpu, &table, &view, "at 20 km, at sunset, two lights");

    app.world.remove::<Atmosphere>(entity);
    assert!(render_view(&mut app, gpu).is_none(), "atmosphere removed");
}

pub(super) fn check_zoned_views(gpu: &GpuDevice) {
    use crate::atmosphere_zone::AtmosphereOverride;
    use acacia_core::{AssetId, SettingOverride};
    use acacia_loader::Handle;
    use acacia_render::CurrentRenderZones;
    use acacia_zone::engine::{insert_zone_override, prepare_zones, query_zones_3d};
    use acacia_zone::{Zone3D, ZoneLayerMask, ZoneProfile, ZoneQuery, ZoneShape3D};
    let make = |haze| {
        let mut app = super::app(gpu);
        acacia_zone::engine::install_zones(&mut app.world);
        super::sky::add_view(&mut app, gpu);
        let camera = app.world.spawn();
        app.world.insert(
            camera,
            acacia_ecs::Transform3D::identity()
                .with_local_position(Vector3::new(1000.0, 100.0, 0.0))
                .to_world(),
        );
        set_output(&mut app, Some(camera), 1e-4);
        let entity = app.world.spawn();
        app.world.insert(
            entity,
            Atmosphere {
                haze,
                ..Default::default()
            },
        );
        spawn_light(
            &mut app,
            sun(AtmosphereLight::Primary, Vec3::ONE, 100_000.0),
            towards(20.0, 30.0),
        );
        app
    };
    let mut reference = make(4.0);
    let expected = render_view(&mut reference, gpu).unwrap();
    let mut app = make(1.0);
    let clear = render_view(&mut app, gpu).unwrap();
    let mut authored = ZoneProfile::default();
    insert_zone_override(
        &mut authored,
        &app.world
            .resource::<acacia_zone::ZoneOverrideRegistry>()
            .register()
            .unwrap(),
        AtmosphereOverride {
            haze: SettingOverride::set(4.0),
            ..Default::default()
        },
    )
    .unwrap();
    let profile = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&profile));
    assert!(acacia_loader::engine::handle_set_loaded(&profile, authored));
    let zone = app.world.spawn();
    app.world.insert(
        zone,
        Zone3D::default()
            .with_shape(ZoneShape3D::cuboid(Vector3::splat(10.0)))
            .unwrap()
            .with_layers(acacia_zone::ZoneLayerMask::new(1))
            .with_profile_handle(profile),
    );
    app.world.insert(
        zone,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(1000.0, 100.0, 0.0))
            .to_world(),
    );
    let initial_capture = app
        .world
        .resource::<crate::environment_capture::EnvironmentCapture>()
        .count();
    prepare_zones(&mut app.world);
    for layers in [1, 2, 1, 2] {
        let query = ZoneQuery::Query3D(
            query_zones_3d(&app.world, Vec3::new(1000.0, 100.0, 0.0), ZoneLayerMask::new(layers)).unwrap(),
        );
        app.world.insert_resource(CurrentRenderZones { query, anchor: None });
        let actual = render_view(&mut app, gpu).unwrap();
        let wanted = if layers == 1 { &expected } else { &clear };
        let worst = actual
            .iter()
            .zip(wanted)
            .map(|(a, b)| ((a - b).abs() / b.max(Vec3::splat(0.001))).max_element())
            .fold(0.0_f32, f32::max);
        eprintln!("zoned sky layers={layers}: error={worst}");
        assert!(worst == 0.0, "each view must use its zone medium, error {worst}");
        assert_eq!(
            app.world
                .resource::<crate::environment_capture::EnvironmentCapture>()
                .count(),
            initial_capture,
            "view zones must not recapture the origin sky"
        );
    }
    let mut zone_wt = app.world.get_component_mut::<WorldTransform3D>(zone).unwrap();
    *zone_wt =
        acacia_ecs::engine::world_transform_3d(Vec3::ZERO, zone_wt.rotation().to_glam(), zone_wt.scale().to_glam());
    render(&mut app, gpu);
    assert_eq!(
        app.world
            .resource::<crate::environment_capture::EnvironmentCapture>()
            .count(),
        initial_capture + 1
    );
    super::check_tables(
        &app,
        gpu,
        &Atmosphere {
            haze: 4.0,
            ..Default::default()
        }
        .medium(),
    );
    let actual = render_view(&mut app, gpu).unwrap();
    assert!(
        actual.iter().zip(&clear).all(|(a, b)| a == b),
        "origin capture must not change a camera outside the zone"
    );
}
