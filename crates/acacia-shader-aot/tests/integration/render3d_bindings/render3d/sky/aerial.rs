//! Opaque atmosphere transport in complete forward and deferred frames.
use acacia_core::Entity;
use acacia_ecs::GlobalTransform3D;
use acacia_gpu::GpuDevice;
use acacia_light3d::AtmosphereLight;
use acacia_render::{CameraClearMode, EnvironmentEffects, RenderPipeline, RenderingPath};
use acacia_render3d::{Camera3D, MeshRenderer3D, Projection};
use glam::Vec3;

use super::surface::SurfaceScene;

pub fn qualify(gpu: &GpuDevice) {
    let shaders = super::physical::library(gpu);
    for samples in [1, 4] {
        for scale in [1.0, 0.75] {
            let scene = SurfaceScene {
                samples,
                scale,
                forward: false,
                altitude: 100.0,
                role: AtmosphereLight::Primary,
                base_color: [0.0, 0.0, 0.0, 1.0],
            };
            let mut path_colors = Vec::new();
            for path in [RenderingPath::Forward, RenderingPath::Deferred] {
                for sky in [false, true] {
                    let render = |fog, distance: f32| {
                        scene.render_pixels(gpu, &shaders, false, |app| {
                            let mut cameras = Vec::new();
                            app.world
                                .query_each::<(Entity, &Camera3D), acacia_ecs::Active, ()>(
                                    |(entity, _)| cameras.push(entity),
                                );
                            for entity in cameras {
                                let camera =
                                    app.world.get_component_mut::<Camera3D>(entity).unwrap();
                                camera.clear_mode = if sky {
                                    CameraClearMode::Sky
                                } else {
                                    CameraClearMode::SolidColor
                                };
                                camera.environment_effects = if fog {
                                    EnvironmentEffects::ALL
                                } else {
                                    EnvironmentEffects::SKY
                                };
                                camera.projection = Projection::Perspective {
                                    fov_y: 1.0,
                                    aspect: 1.0,
                                    near: 1.0,
                                    far: 20_000.0,
                                };
                            }
                            let mut meshes = Vec::new();
                            app.world
                                .query_each::<(Entity, &MeshRenderer3D), acacia_ecs::Active, ()>(
                                    |(entity, _)| meshes.push(entity),
                                );
                            for entity in meshes {
                                let transform = app
                                    .world
                                    .get_component_mut::<GlobalTransform3D>(entity)
                                    .unwrap();
                                transform.position.z = distance;
                                transform.scale = Vec3::splat(distance * 0.5);
                            }
                            app.world
                                .resource_mut::<RenderPipeline>()
                                .shape_for(Some(path));
                        })
                    };
                    let clear = render(false, 10_000.0);
                    let distant = render(true, 10_000.0);
                    let near = render(true, 4.0);
                    let center = (16 * 32 + 16) * 4;
                    let color = &distant[center..center + 3];
                    eprintln!("aerial frame {path:?} {samples}x scale={scale} sky={sky}: clear={:?} near={:?} distant={color:?}", &clear[center..center + 3], &near[center..center + 3]);
                    assert!(
                        color
                            .iter()
                            .zip(&clear[center..center + 3])
                            .any(|(a, b)| *a > b.saturating_add(8)),
                        "distant surface must receive scattered atmosphere light"
                    );
                    assert!(
                        color
                            .iter()
                            .zip(&near[center..center + 3])
                            .any(|(a, b)| *a > b.saturating_add(8)),
                        "transport must follow surface distance"
                    );
                    assert_eq!(
                        &clear[..4],
                        &distant[..4],
                        "far-depth background is not fogged twice"
                    );
                    path_colors.push(color.to_vec());
                }
            }
            let error = path_colors[0]
                .iter()
                .zip(&path_colors[2])
                .map(|(a, b)| a.abs_diff(*b))
                .max()
                .unwrap();
            eprintln!("aerial frame path error={error}");
            assert_eq!(error, 0);
        }
    }
}
