//! Fog lights opaque geometry through both full-frame rendering paths.
use acacia_environment::VolumetricFog;
use acacia_gpu::GpuDevice;
use acacia_light3d::AtmosphereLight;
use acacia_post::{VolumetricConfig, VolumetricFeature};
use acacia_render::{RenderPipeline, RenderingPath};
use glam::UVec3;

use super::surface::{SurfaceRenderer, SurfaceScene};

pub fn qualify(gpu: &GpuDevice) {
    let shaders = super::physical::library(gpu);
    let mut renderer = SurfaceRenderer::new(gpu, &shaders, 1);
    for samples in [1, 4] {
        for scale in [1.0, 0.75] {
            let scene = SurfaceScene {
                samples,
                scale,
                forward: false,
                transmission: 0.0,
                kind: acacia_material::MaterialPipelineKind::Pbr,
                altitude: 0.0,
                role: AtmosphereLight::Primary,
                base_color: [0.0, 0.0, 0.0, 1.0],
            };
            let mut path_colors = Vec::new();
            for path in [RenderingPath::Forward, RenderingPath::Deferred] {
                let mut render = |density| {
                    renderer.render_with(&scene, false, |app| {
                        let entity = app.world.spawn();
                        app.world.add_component(
                            entity,
                            VolumetricFog {
                                density,
                                anisotropy: 0.3,
                                ..Default::default()
                            },
                        );
                        let pipeline = app.world.resource_mut::<RenderPipeline>();
                        let sky = pipeline.feature_index("acacia::sky").unwrap();
                        pipeline.insert_feature(
                            sky,
                            Box::new(VolumetricFeature::with_config(VolumetricConfig {
                                grid_size: UVec3::new(16, 16, 32),
                                ..Default::default()
                            })),
                        );
                        pipeline.shape_for(Some(path));
                    })
                };
                let clear = render(0.0);
                let fog = render(0.2);
                eprintln!(
                    "fog frame {path:?} {samples}x scale={scale}: clear={clear:?} fog={fog:?}"
                );
                assert!(
                    fog[0] > clear[0] + 8,
                    "fog must scatter light over the black surface"
                );
                assert!(fog[0] > fog[2], "the atmosphere tints sunlight in the fog");
                path_colors.push(fog);
            }
            let error = path_colors[0]
                .iter()
                .zip(path_colors[1])
                .map(|(a, b)| a.abs_diff(b))
                .max()
                .unwrap();
            eprintln!("fog frame path error={error}");
            assert!(error == 0, "forward/deferred fog differs by {error}");
        }
    }
}

pub fn qualify_sky(gpu: &GpuDevice, transparent: bool) {
    qualify_media(gpu, transparent, 0.0);
}

pub fn qualify_glass(gpu: &GpuDevice) {
    qualify_media(gpu, true, 0.5);
}

fn qualify_media(gpu: &GpuDevice, transparent: bool, transmission: f32) {
    use acacia_core::Entity;
    use acacia_environment::Atmosphere;
    use acacia_material::MaterialPipelineKind;
    use acacia_render::CameraClearMode;
    use acacia_render3d::Camera3D;

    let shaders = super::physical::library(gpu);
    let mut renderer = SurfaceRenderer::new(gpu, &shaders, 1);
    let kinds = if transparent && transmission == 0.0 {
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
                for (name, atmosphere, sky_feature, sky_clear) in [
                    ("physical", true, true, true),
                    ("solid", true, true, false),
                    ("fog_only", false, false, false),
                    ("no_atmosphere", false, true, true),
                ] {
                    let mut backgrounds = Vec::new();
                    for path in [RenderingPath::Forward, RenderingPath::Deferred] {
                        let mut render = |density| {
                            renderer.render_pixels(&scene, false, |app| {
                                if !atmosphere {
                                    let mut entities = Vec::new();
                                    app.world
                                    .query_each::<(Entity, &Atmosphere), acacia_ecs::Active, ()>(
                                        |(entity, _)| entities.push(entity),
                                    );
                                    for entity in entities {
                                        app.world.remove_component::<Atmosphere>(entity);
                                    }
                                }
                                app.world
                                    .query_each_mut::<(&mut Camera3D,), acacia_ecs::Active, ()>(
                                        |(camera,)| {
                                            camera.clear_mode = if sky_clear {
                                                CameraClearMode::Sky
                                            } else {
                                                CameraClearMode::SolidColor
                                            };
                                        },
                                    );
                                let entity = app.world.spawn();
                                app.world.add_component(
                                    entity,
                                    VolumetricFog {
                                        density,
                                        anisotropy: 0.3,
                                        ..Default::default()
                                    },
                                );
                                let pipeline = app.world.resource_mut::<RenderPipeline>();
                                let sky = pipeline.feature_index("acacia::sky").unwrap();
                                pipeline.insert_feature(
                                    sky,
                                    Box::new(VolumetricFeature::with_config(VolumetricConfig {
                                        grid_size: UVec3::new(16, 16, 32),
                                        ..Default::default()
                                    })),
                                );
                                pipeline.set_feature_enabled("acacia::sky", sky_feature);
                                pipeline.shape_for(Some(path));
                            })
                        };
                        let clear = render(0.0);
                        let fog = render(0.2);
                        let background: [u8; 3] = fog[..3].try_into().unwrap();
                        let delta = background
                            .iter()
                            .zip(&clear[..3])
                            .map(|(a, b)| a.abs_diff(*b))
                            .max()
                            .unwrap();
                        eprintln!(
                            "sky fog {kind:?} transparent={transparent} transmission={transmission} {name} {path:?} {samples}x scale={scale}: clear={:?} fog={background:?} delta={delta}",
                            &clear[..3]
                        );
                        assert!(delta > 8, "fog must reach the background after sky drawing");
                        let center = (16 * 32 + 16) * 4;
                        eprintln!(
                            "fog surface {kind:?} transparent={transparent} transmission={transmission} {name} {path:?} {samples}x scale={scale}: clear={:?} fog={:?}",
                            &clear[center..center + 3],
                            &fog[center..center + 3]
                        );
                        assert!(
                            fog[center]
                                > clear[center].saturating_add(if transparent { 10 } else { 8 }),
                            "fog must also reach the opaque surface"
                        );
                        backgrounds.push(background);
                    }
                    assert_eq!(
                        backgrounds[0], backgrounds[1],
                        "both rendering paths fog the same sky"
                    );
                }
            }
        }
    }
}
