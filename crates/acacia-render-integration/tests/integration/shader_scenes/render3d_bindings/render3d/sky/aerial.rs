//! Opaque atmosphere transport in complete forward and deferred frames.
use acacia_core::engine::ToGlam;
use acacia_core::{Entity, MaterialPipelineKind};
use acacia_ecs::WorldTransform3D;
use acacia_gpu::GpuDevice;
use acacia_light3d::AtmosphereLight;
use acacia_render::{AcaciaRenderer, CameraClearMode, EnvironmentEffects, RenderingPath};
use acacia_render3d::{Camera3D, CameraLens, MeshRenderer, ProjectionType};
use glam::Vec3;

use super::surface::{SurfaceRenderer, SurfaceScene};

pub fn qualify(gpu: &GpuDevice, transparent: bool) {
    let shaders = super::physical::library(gpu);
    let mut renderer = SurfaceRenderer::new(gpu, &shaders, 1);
    let kinds = if transparent {
        &[
            MaterialPipelineKind::Pbr,
            MaterialPipelineKind::Unlit,
            MaterialPipelineKind::Lit,
            MaterialPipelineKind::Stylized,
        ][..]
    } else {
        &[MaterialPipelineKind::Pbr][..]
    };
    for &kind in kinds {
        qualify_material(&mut renderer, transparent, kind, 0.0);
    }
}

fn qualify_material(renderer: &mut SurfaceRenderer, transparent: bool, kind: MaterialPipelineKind, transmission: f32) {
    for samples in [1, 4] {
        for scale in [1.0, 0.75] {
            let scene = SurfaceScene {
                samples,
                scale,
                forward: transparent && transmission == 0.0,
                transmission,
                kind,
                altitude: 100.0,
                role: AtmosphereLight::Primary,
                base_color: [0.0, 0.0, 0.0, 1.0],
            };
            let mut path_colors = Vec::new();
            for path in [RenderingPath::Forward, RenderingPath::Deferred] {
                for sky in [false, true] {
                    let mut render = |fog, distance: f32, alpha: f32| {
                        let scene = SurfaceScene {
                            base_color: [0.0, 0.0, 0.0, alpha],
                            ..scene
                        };
                        renderer.render_pixels(&scene, false, |app| {
                            let mut cameras = Vec::new();
                            app.world
                                .query_each::<(Entity, &Camera3D), acacia_ecs::Active, ()>(|(entity, _)| {
                                    cameras.push(entity)
                                });
                            for entity in cameras {
                                let mut camera = app.world.get_component_mut::<Camera3D>(entity).unwrap();
                                camera.set_clear_mode(if sky {
                                    CameraClearMode::Sky
                                } else {
                                    CameraClearMode::SolidColor
                                });
                                camera.set_environment_effects(if fog {
                                    EnvironmentEffects::ALL
                                } else {
                                    EnvironmentEffects::SKY
                                });
                                if transparent && transmission == 0.0 {
                                    // Keep layered alpha changes above 8-bit readback
                                    // quantization, including the two-sided stylized cube.
                                    let mut exposure = camera.exposure();
                                    exposure.ev100 = 9.0;
                                    camera.set_exposure(exposure);
                                }
                                camera.set_projection_type(ProjectionType::Perspective { aspect: 1.0 });
                                let lens = camera.lens();
                                camera.set_lens(CameraLens {
                                    field_of_view: 1.0,
                                    near_clip: 1.0,
                                    far_clip: 20_000.0,
                                    ..lens
                                });
                            }
                            let mut meshes = Vec::new();
                            app.world
                                .query_each::<(Entity, &MeshRenderer), acacia_ecs::Active, ()>(|(entity, _)| {
                                    meshes.push(entity)
                                });
                            for entity in meshes {
                                let mut transform = app.world.get_component_mut::<WorldTransform3D>(entity).unwrap();
                                *transform = acacia_ecs::engine::world_transform_3d(
                                    transform.position().to_glam().with_z(distance),
                                    transform.rotation().to_glam(),
                                    Vec3::splat(distance * 0.5),
                                );
                            }
                            app.world.resource_mut::<AcaciaRenderer>().shape_for(Some(path));
                        })
                    };
                    let clear = render(false, 10_000.0, 1.0);
                    let distant = render(true, 10_000.0, 1.0);
                    let near = render(true, 4.0, 1.0);
                    let center = (16 * 32 + 16) * 4;
                    let color = &distant[center..center + 3];
                    eprintln!(
                        "aerial frame {kind:?} transparent={transparent} transmission={transmission} {path:?} {samples}x scale={scale} sky={sky}: clear={:?} near={:?} distant={color:?}",
                        &clear[center..center + 3],
                        &near[center..center + 3]
                    );
                    // Vertex interpolation changes this coarse cube by at least five
                    // display steps; require over half, rounded down.
                    assert!(
                        color
                            .iter()
                            .zip(&clear[center..center + 3])
                            .any(|(a, b)| *a > b.saturating_add(if transparent { 2 } else { 8 })),
                        "distant surface must receive scattered atmosphere light"
                    );
                    assert!(
                        color
                            .iter()
                            .zip(&near[center..center + 3])
                            .any(|(a, b)| *a > b.saturating_add(if transparent { 2 } else { 8 })),
                        "transport must follow surface distance"
                    );
                    assert_eq!(&clear[..4], &distant[..4], "far-depth background is not fogged twice");
                    if transparent && transmission == 0.0 {
                        let invisible = render(true, 10_000.0, 0.0);
                        let background = render(false, 10_000.0, 0.0);
                        let half = render(true, 10_000.0, 0.5);
                        assert_eq!(
                            &invisible[center..center + 3],
                            &background[center..center + 3],
                            "zero-alpha media leaves the background unchanged"
                        );
                        assert!(
                            (0..3).any(|channel| {
                                let a = invisible[center + channel];
                                let b = color[channel];
                                let h = half[center + channel];
                                a.min(b) < h && h < a.max(b)
                            }),
                            "half alpha must mix the fogged surface with the background: zero={:?} half={:?} one={color:?}",
                            &invisible[center..center + 3],
                            &half[center..center + 3],
                        );
                        for channel in 0..3 {
                            let a = invisible[center + channel];
                            let b = color[channel];
                            assert!(
                                (a.min(b)..=a.max(b)).contains(&half[center + channel]),
                                "fog preserves alpha blending"
                            );
                        }
                        eprintln!(
                            "media alpha {kind:?} {path:?} {samples}x scale={scale} sky={sky}: zero={:?} half={:?} one={color:?}",
                            &invisible[center..center + 3],
                            &half[center..center + 3]
                        );
                    }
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

pub fn qualify_glass(gpu: &GpuDevice) {
    let shaders = super::physical::library(gpu);
    let mut renderer = SurfaceRenderer::new(gpu, &shaders, 1);
    qualify_material(&mut renderer, true, MaterialPipelineKind::Pbr, 0.5);
}
