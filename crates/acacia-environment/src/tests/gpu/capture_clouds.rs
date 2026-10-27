use std::sync::Arc;

use acacia_gpu::GpuDevice;
use acacia_light3d::EnvironmentLighting;
use acacia_render::{camera::CurrentRenderCameraOutput, EnvironmentEffects};
use acacia_render3d::{skybox::Skybox, SkyEnvironmentUpdate};
use glam::Vec3;

use super::capture::{cube_direction, cubemap, read_capture, SIZE};
use super::clouds::{aim, fixture};
use super::sky_view::set_output;
use super::{render, render_with, CAPTURE};
use crate::environment_capture::EnvironmentCapture;
use crate::{cloud_noise_upload::CloudNoiseState, cloud_render, VolumetricClouds};

fn check_cube(actual: &[Vec3], clear: &[Vec3], albedo: f32) {
    let mut error = 0.0f32;
    for y in 0..6 * SIZE {
        for x in 0..SIZE {
            let index = (y * SIZE + x) as usize;
            let direction = cube_direction(x, y);
            if direction.y < 0.0 {
                assert_eq!(actual[index], clear[index], "no layer below the origin");
            } else if direction.y > 0.2 {
                // The two smoothstep ramps integrate to half their width:
                // 0.05 + 0.55 + 0.175 = 0.775 of this unit-density layer.
                let transmission = (-0.0005 * 2000.0 * 0.775 / direction.y).exp();
                let expected = clear[index] * (transmission + albedo * (1.0 - transmission));
                error = error.max(((actual[index] - expected).abs() / expected).max_element());
            }
        }
    }
    eprintln!("cloud capture albedo {albedo}: relative error {error}");
    assert!(error < 0.002, "cloud capture transport error {error}");
}

pub(super) fn qualify(gpu: &GpuDevice) {
    let (mut app, camera, cloud, uniform) = fixture(gpu);
    app.world
        .get_component_mut::<VolumetricClouds>(cloud)
        .unwrap()
        .coverage = 0.0;
    let sky = cubemap(&mut app, gpu, 16, &[[[128, 192, 255, 255]; 6]]);
    app.world.insert_resource(Skybox {
        cubemap: sky,
        intensity: 100.0,
        rotation: 0.0,
        enabled: true,
    });
    assert_eq!(render(&mut app, gpu), [CAPTURE]);
    assert!(render(&mut app, gpu).is_empty());
    let clear = read_capture(&app, gpu);
    let clear_version = app.world.resource::<EnvironmentLighting>().version;
    app.world.insert(
        cloud,
        VolumetricClouds {
            extinction: 0.0005,
            ..uniform.clone()
        },
    );
    assert_eq!(
        render(&mut app, gpu),
        [CAPTURE],
        "cloud changes must invalidate the sky capture"
    );
    let absorbing = read_capture(&app, gpu);
    check_cube(&absorbing, &clear, 0.0);
    assert!(render(&mut app, gpu).is_empty());
    assert!(app.world.resource::<EnvironmentLighting>().version > clear_version);
    super::capture_sh::check_captured_coefficients(&app, gpu, "absorbing clouds");

    {
        let original = cloud_render::capture_field(&mut app.world).unwrap();
        let count = app.world.resource::<EnvironmentCapture>().count();
        let version = app.world.resource::<EnvironmentLighting>().version;
        super::clouds::noise(&mut app, gpu, [0; 2]);
        let replacement = cloud_render::capture_field(&mut app.world).unwrap();
        assert_eq!(replacement.key, original.key);
        assert!(!Arc::ptr_eq(&replacement.noise, &original.noise));
        assert_eq!(
            render(&mut app, gpu),
            [CAPTURE],
            "replacing noise on the same device must invalidate OnChange capture"
        );
        assert_eq!(
            app.world.resource::<EnvironmentCapture>().count(),
            count + 1
        );
        assert_eq!(read_capture(&app, gpu), clear);
        assert!(render(&mut app, gpu).is_empty());
        assert!(app.world.resource::<EnvironmentLighting>().version > version);

        app.world.resource_mut::<CloudNoiseState>().textures = Some(Arc::clone(&original.noise));
        let restored = cloud_render::capture_field(&mut app.world).unwrap();
        assert_eq!(restored.key, replacement.key);
        assert!(Arc::ptr_eq(&restored.noise, &original.noise));
        assert_eq!(render(&mut app, gpu), [CAPTURE]);
        assert_eq!(
            app.world.resource::<EnvironmentCapture>().count(),
            count + 2
        );
        assert_eq!(read_capture(&app, gpu), absorbing);
        assert!(render(&mut app, gpu).is_empty());
    }

    app.world
        .get_component_mut::<VolumetricClouds>(cloud)
        .unwrap()
        .scattering_albedo = 0.9;
    assert_eq!(render(&mut app, gpu), [CAPTURE]);
    let scattering = read_capture(&app, gpu);
    check_cube(&scattering, &clear, 0.9);
    assert!(render(&mut app, gpu).is_empty());
    super::capture_sh::check_captured_coefficients(&app, gpu, "scattering clouds");

    let count = app.world.resource::<EnvironmentCapture>().count();
    set_output(&mut app, Some(camera), 0.01);
    aim(
        &mut app,
        gpu,
        camera,
        Vec3::new(4500.0, 2000.0, -3000.0),
        Vec3::X,
    );
    app.world
        .resource_mut::<CurrentRenderCameraOutput>()
        .environment_effects = EnvironmentEffects::SKY;
    assert!(
        render(&mut app, gpu).is_empty(),
        "capture is independent of view state"
    );
    assert_eq!(app.world.resource::<EnvironmentCapture>().count(), count);
    assert_eq!(read_capture(&app, gpu), scattering);
    for _ in 0..2 {
        assert_eq!(
            render_with(&mut app, gpu, SkyEnvironmentUpdate::EveryFrame),
            [CAPTURE]
        );
        assert_eq!(
            read_capture(&app, gpu),
            scattering,
            "cloud ambient cannot feed back"
        );
    }
    app.world
        .get_component_mut::<VolumetricClouds>(cloud)
        .unwrap()
        .coverage = 0.0;
    assert_eq!(render(&mut app, gpu), [CAPTURE]);
    assert_eq!(
        read_capture(&app, gpu),
        clear,
        "zero coverage restores the sky"
    );
    app.world.insert(
        cloud,
        VolumetricClouds {
            extinction: 0.0005,
            ..uniform.clone()
        },
    );
    assert_eq!(render(&mut app, gpu), [CAPTURE]);
    assert_eq!(read_capture(&app, gpu), absorbing);
    app.world.remove::<VolumetricClouds>(cloud);
    assert_eq!(render(&mut app, gpu), [CAPTURE]);
    assert_eq!(
        read_capture(&app, gpu),
        clear,
        "removal cannot retain cloud lighting"
    );

    let mut server = acacia_loader::AssetServer::new();
    server.register_loader(super::clouds::WeatherLoader);
    let id = acacia_core::AssetId::new();
    let map = server.load_from_bytes::<acacia_image::Texture>(id, &[255; 4]);
    app.world.insert_resource(server);
    app.world.insert(
        cloud,
        VolumetricClouds {
            extinction: 0.0005,
            weather_map: id,
            ..uniform.clone()
        },
    );
    assert_eq!(render(&mut app, gpu), [CAPTURE]);
    assert_eq!(read_capture(&app, gpu), absorbing);
    assert!(map.reload_with(super::clouds::weather(&[0, 255, 255, 255])));
    assert_eq!(render(&mut app, gpu), [CAPTURE]);
    assert_eq!(
        read_capture(&app, gpu),
        clear,
        "weather reload changes capture"
    );
    assert!(map.reload_with(super::clouds::weather(&[])));
    assert_eq!(render(&mut app, gpu), [CAPTURE]);
    assert_eq!(
        read_capture(&app, gpu),
        clear,
        "invalid weather cannot retain clouds"
    );
    assert!(map.reload_with(super::clouds::weather(&[255; 4])));
    assert_eq!(render(&mut app, gpu), [CAPTURE]);
    assert_eq!(read_capture(&app, gpu), absorbing);

    super::clouds::noise(&mut app, gpu, [0, 255]);
    app.world.insert(
        cloud,
        VolumetricClouds {
            extinction: 0.0005,
            wind: glam::Vec2::new(1000.0, 0.0),
            ..uniform.clone()
        },
    );
    let mut time = acacia_app::Time::new();
    time.advance_seconds_before_schedule(0.0);
    app.world.insert_resource(time);
    assert_eq!(render(&mut app, gpu), [CAPTURE]);
    let still = read_capture(&app, gpu);
    app.world
        .resource_mut::<acacia_app::Time>()
        .advance_seconds_before_schedule(5.0);
    assert_eq!(render(&mut app, gpu), [CAPTURE]);
    let moved = read_capture(&app, gpu);
    let change = still
        .iter()
        .zip(&moved)
        .map(|(a, b)| (*a - *b).abs().max_element())
        .fold(0.0, f32::max);
    eprintln!("cloud capture wind change {change}");
    assert!(change > 1.0, "wind must update captured density");
    let mut time = acacia_app::Time::new();
    time.advance_seconds_before_schedule(0.0);
    app.world.insert_resource(time);
    assert_eq!(render(&mut app, gpu), [CAPTURE]);
    assert_eq!(
        read_capture(&app, gpu),
        still,
        "wind replay is deterministic"
    );

    super::clouds::noise(&mut app, gpu, [255; 2]);
    app.world.insert(
        cloud,
        VolumetricClouds {
            extinction: 0.0005,
            scattering_albedo: 0.9,
            ..uniform
        },
    );
    app.world.resource_mut::<Skybox>().enabled = false;
    super::sky_view::spawn_light(
        &mut app,
        super::sky_view::sun(acacia_light3d::AtmosphereLight::Primary, Vec3::ONE, 10.0),
        Vec3::Y,
    );
    assert_eq!(render(&mut app, gpu), [CAPTURE]);
    let standalone = read_capture(&app, gpu);
    assert!(
        standalone.iter().any(|color| color.min_element() > 0.01),
        "clouds capture sunlight without a sky"
    );
    app.world
        .set_component_enabled::<VolumetricClouds>(cloud, false);
    assert!(render(&mut app, gpu).is_empty());
    assert!(app.world.get_resource::<EnvironmentLighting>().is_none());
}
