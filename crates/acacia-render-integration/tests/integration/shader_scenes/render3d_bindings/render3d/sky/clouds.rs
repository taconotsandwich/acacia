use acacia_core::MaterialPipelineKind;
use acacia_environment::VolumetricClouds;
use acacia_gpu::GpuDevice;
use acacia_light3d::AtmosphereLight;
use acacia_material::{AcaciaSkyFeature, CloudQuality};
use acacia_render::{AcaciaRenderer, CameraClearMode, EnvironmentEffects, RenderingPath};
use acacia_render3d::Camera3D;

use super::surface::{SurfaceRenderer, SurfaceScene};

pub fn qualify(gpu: &GpuDevice) {
    let shaders = super::physical::library(gpu);
    let mut renderer = SurfaceRenderer::new(gpu, &shaders, 1);
    for samples in [1, 4] {
        for scale in [1.0, 0.75] {
            for path in [RenderingPath::Forward, RenderingPath::Deferred] {
                let scene = SurfaceScene {
                    samples,
                    scale,
                    forward: false,
                    transmission: 0.0,
                    kind: MaterialPipelineKind::Unlit,
                    altitude: 100.0,
                    role: AtmosphereLight::Primary,
                    base_color: [0.1, 0.1, 0.1, 1.0],
                };
                let mut render = |coverage: Option<f32>, enabled: bool, quality: CloudQuality| {
                    renderer.render_pixels(&scene, false, |app| {
                        app.world
                            .query_each_mut::<(&mut Camera3D,), acacia_ecs::Active, ()>(|(mut camera,)| {
                                camera.set_clear_mode(CameraClearMode::Sky);
                                if !enabled {
                                    let effects = camera.environment_effects() & !EnvironmentEffects::CLOUDS;
                                    camera.set_environment_effects(effects);
                                }
                            });
                        if let Some(coverage) = coverage {
                            let entity = app.world.spawn();
                            app.world
                                .insert(entity, VolumetricClouds::default().with_coverage(coverage).unwrap());
                        }
                        configure_quality(app, quality, path);
                    })
                };
                let clear = render(None, true, CloudQuality::Reference);
                for quality in [
                    CloudQuality::Reference,
                    CloudQuality::Low,
                    CloudQuality::Medium,
                    CloudQuality::High,
                ] {
                    let cloudy = render(Some(1.0), true, quality);
                    let sky_change = clear[..32 * 8 * 4]
                        .iter()
                        .zip(&cloudy)
                        .map(|(a, b)| a.abs_diff(*b))
                        .max()
                        .unwrap();
                    eprintln!(
                        "cloud sky {path:?} samples={samples} scale={scale} quality={quality:?}: change={sky_change}"
                    );
                    assert!(sky_change >= 30, "cloud layer must change the visible sky");
                    let center = (16 * 32 + 16) * 4;
                    assert_eq!(
                        &cloudy[center..center + 4],
                        &clear[center..center + 4],
                        "distant clouds must preserve foreground coverage"
                    );
                }
                assert_eq!(
                    render(Some(1.0), false, CloudQuality::Reference),
                    clear,
                    "camera cloud mask"
                );
                assert_eq!(
                    render(Some(0.0), true, CloudQuality::Reference),
                    clear,
                    "zero coverage is clear"
                );
            }
        }
    }
}

pub fn qualify_depth(gpu: &GpuDevice) {
    let shaders = super::physical::library(gpu);
    let mut renderer = SurfaceRenderer::new(gpu, &shaders, 1);
    for samples in [1, 4] {
        for scale in [1.0, 0.75] {
            for path in [RenderingPath::Forward, RenderingPath::Deferred] {
                let scene = SurfaceScene {
                    samples,
                    scale,
                    forward: false,
                    transmission: 0.0,
                    kind: MaterialPipelineKind::Unlit,
                    altitude: 1500.0,
                    role: AtmosphereLight::Primary,
                    base_color: [0.5, 0.3, 0.1, 1.0],
                };
                let mut render = |quality: CloudQuality, clouds: bool| {
                    renderer.render_pixels(&scene, false, |app| {
                        app.world
                            .query_each_mut::<(&mut Camera3D,), acacia_ecs::Active, ()>(|(mut camera,)| {
                                camera.set_clear_mode(CameraClearMode::Sky);
                            });
                        if clouds {
                            let entity = app.world.spawn();
                            app.world.insert(
                                entity,
                                VolumetricClouds::default()
                                    .with_bottom_altitude(1000.0)
                                    .unwrap()
                                    .with_thickness(2000.0)
                                    .unwrap()
                                    .with_coverage(1.0)
                                    .unwrap()
                                    .with_cloud_type(1.0)
                                    .unwrap()
                                    .with_extinction(0.5)
                                    .unwrap()
                                    .with_scattering_albedo(0.0)
                                    .unwrap(),
                            );
                        }
                        configure_quality(app, quality, path);
                    })
                };
                let clear = render(CloudQuality::Reference, false);
                let center = (16 * 32 + 16) * 4;
                for quality in [
                    CloudQuality::Reference,
                    CloudQuality::Low,
                    CloudQuality::Medium,
                    CloudQuality::High,
                ] {
                    let cloudy = render(quality, true);
                    let change = clear[center..center + 3]
                        .iter()
                        .zip(&cloudy[center..center + 3])
                        .map(|(a, b)| a.abs_diff(*b))
                        .max()
                        .unwrap();
                    eprintln!(
                        "cloud surface {path:?} samples={samples} scale={scale} quality={quality:?}: change={change}"
                    );
                    assert!(
                        change > 0,
                        "a cloud layer containing the camera must reach the foreground surface"
                    );
                }
            }
        }
    }
}

fn configure_quality(app: &mut acacia_app::App, quality: CloudQuality, path: RenderingPath) {
    let mut pipeline = app.world.resource_mut::<AcaciaRenderer>();
    assert!(pipeline.remove_feature("acacia::sky"));
    pipeline.add_feature(Box::new(AcaciaSkyFeature {
        clouds_quality: quality,
        ..Default::default()
    }));
    pipeline.shape_for(Some(path));
}
