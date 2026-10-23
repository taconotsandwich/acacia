//! Fog lights opaque geometry through both full-frame rendering paths.
use acacia_environment::VolumetricFog;
use acacia_gpu::GpuDevice;
use acacia_light3d::AtmosphereLight;
use acacia_post::{VolumetricConfig, VolumetricFeature};
use acacia_render::{RenderPipeline, RenderingPath};
use glam::UVec3;

use super::surface::SurfaceScene;

pub fn qualify(gpu: &GpuDevice) {
    let shaders = super::physical::library(gpu);
    for samples in [1, 4] {
        for scale in [1.0, 0.75] {
            let scene = SurfaceScene {
                samples,
                scale,
                forward: false,
                altitude: 0.0,
                role: AtmosphereLight::Primary,
                base_color: [0.0, 0.0, 0.0, 1.0],
            };
            let mut path_colors = Vec::new();
            for path in [RenderingPath::Forward, RenderingPath::Deferred] {
                let render = |density| {
                    scene.render_with(gpu, &shaders, false, |app| {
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
