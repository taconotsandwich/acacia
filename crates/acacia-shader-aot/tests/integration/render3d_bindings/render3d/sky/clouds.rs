use acacia_environment::VolumetricClouds;
use acacia_gpu::GpuDevice;
use acacia_light3d::AtmosphereLight;
use acacia_material::MaterialPipelineKind;
use acacia_render::{CameraClearMode, EnvironmentEffects, RenderPipeline, RenderingPath};
use acacia_render3d::Camera3D;

use super::surface::{SurfaceRenderer, SurfaceScene};

pub fn qualify(gpu: &GpuDevice) {
    let shaders = super::physical::library(gpu);
    let mut renderer = SurfaceRenderer::new(gpu, &shaders);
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
                let mut render = |coverage: Option<f32>, enabled: bool| {
                    renderer.render_pixels(&scene, false, |app| {
                        app.world
                            .query_each_mut::<(&mut Camera3D,), acacia_ecs::Active, ()>(
                                |(camera,)| {
                                    camera.clear_mode = CameraClearMode::Sky;
                                    if !enabled {
                                        camera.environment_effects = camera.environment_effects
                                            & !EnvironmentEffects::CLOUDS;
                                    }
                                },
                            );
                        if let Some(coverage) = coverage {
                            let entity = app.world.spawn();
                            app.world.insert(
                                entity,
                                VolumetricClouds {
                                    coverage,
                                    ..Default::default()
                                },
                            );
                        }
                        app.world
                            .resource_mut::<RenderPipeline>()
                            .shape_for(Some(path));
                    })
                };
                let clear = render(None, true);
                let cloudy = render(Some(1.0), true);
                let sky_change = clear[..32 * 8 * 4]
                    .iter()
                    .zip(&cloudy)
                    .map(|(a, b)| a.abs_diff(*b))
                    .max()
                    .unwrap();
                eprintln!(
                    "cloud sky {path:?} samples={samples} scale={scale}: change={sky_change}"
                );
                assert!(sky_change >= 30, "cloud layer must change the visible sky");
                let center = (16 * 32 + 16) * 4;
                assert_eq!(
                    &cloudy[center..center + 4],
                    &clear[center..center + 4],
                    "distant clouds must preserve foreground coverage"
                );
                assert_eq!(render(Some(1.0), false), clear, "camera cloud mask");
                assert_eq!(render(Some(0.0), true), clear, "zero coverage is clear");
            }
        }
    }
}
