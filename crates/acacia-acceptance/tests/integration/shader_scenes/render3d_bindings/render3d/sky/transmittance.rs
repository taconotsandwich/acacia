//! Full-frame sunlight agrees with the CPU atmosphere model.
use super::surface::{SurfaceRenderer, SurfaceScene};
use acacia_gpu::GpuDevice;
use acacia_light3d::AtmosphereLight;

pub fn qualify(gpu: &GpuDevice) {
    let shaders = super::physical::library(gpu);
    // This exact CPU twin compares independent first-frame worlds at each
    // height and atmosphere-light role; the other matrix fixtures retain reuse.
    for samples in [1, 4] {
        for scale in [1.0, 0.75] {
            for forward in [false, true] {
                for (altitude, role) in [
                    (0.0, AtmosphereLight::Primary),
                    (20_000.0, AtmosphereLight::Secondary),
                ] {
                    let scene = SurfaceScene {
                        base_color: [0.5, 0.5, 0.5, 1.0],
                        samples,
                        scale,
                        forward,
                        transmission: 0.0,
                        kind: acacia_material::MaterialPipelineKind::Pbr,
                        altitude,
                        role,
                    };
                    let renderer = || SurfaceRenderer::new(gpu, &shaders, samples);
                    let actual = renderer().render(&scene, false);
                    let reference = renderer().render(&scene, true);
                    let error = actual
                        .iter()
                        .zip(reference)
                        .map(|(a, b)| a.abs_diff(b))
                        .max()
                        .unwrap();
                    eprintln!(
                        "atmosphere tint {samples}x scale={scale} forward={forward} altitude={altitude}: {actual:?} reference={reference:?} error={error}"
                    );
                    assert!(reference[0] > 20, "reference surface must receive light");
                    assert!(
                        error == 0,
                        "atmosphere light differs from attenuated reference by {error}"
                    );
                }
            }
        }
    }
}

pub fn qualify_zones(gpu: &GpuDevice) {
    use acacia_binary::Value;
    use acacia_core::AssetId;
    use acacia_environment::Atmosphere;
    use acacia_loader::{AssetLoader, Handle, LoadContext};
    use acacia_render::{CameraClearMode, RenderPipeline, RenderingPath};
    use acacia_render3d::Camera3D;
    use acacia_zone::{Zone3D, ZoneOverrideRegistry, ZoneShape3D};
    use glam::Vec3;
    let shaders = super::physical::library(gpu);
    // Compare zoned and authored atmospheres in independent first-frame worlds.
    for samples in [1, 4] {
        for scale in [1.0, 0.75] {
            for path in [RenderingPath::Forward, RenderingPath::Deferred] {
                for layers in [1, 2] {
                    let scene = SurfaceScene {
                        samples,
                        scale,
                        forward: false,
                        transmission: 0.0,
                        kind: acacia_material::MaterialPipelineKind::Pbr,
                        altitude: 100.0,
                        role: AtmosphereLight::Primary,
                        base_color: [0.4, 0.4, 0.4, 1.0],
                    };
                    let render = |zoned| {
                        let mut renderer = SurfaceRenderer::new(gpu, &shaders, samples);
                        renderer.render_pixels(&scene, false, |app| {
                            app.world
                                .query_each_mut::<(&mut Camera3D,), acacia_ecs::Active, ()>(
                                    |(camera,)| {
                                        camera.zone_layers = layers;
                                        camera.clear_mode = CameraClearMode::Sky;
                                    },
                                );
                            if zoned {
                                let parameter = Value::Table(
                                    [
                                        ("overrides".into(), Value::Boolean(true)),
                                        ("value".into(), Value::Float(4.0)),
                                    ]
                                    .into_iter()
                                    .collect(),
                                );
                                let document = Value::Table(
                                    [
                                        (
                                            "type".into(),
                                            Value::String("acacia.zone.zoneprofile".into()),
                                        ),
                                        (
                                            "overrides".into(),
                                            Value::Table(
                                                [(
                                                    "acacia.environment.Atmosphere".into(),
                                                    Value::Table(
                                                        [("haze".into(), parameter)]
                                                            .into_iter()
                                                            .collect(),
                                                    ),
                                                )]
                                                .into_iter()
                                                .collect(),
                                            ),
                                        ),
                                    ]
                                    .into_iter()
                                    .collect(),
                                );
                                let loaded = app
                                    .world
                                    .resource::<ZoneOverrideRegistry>()
                                    .loader()
                                    .load(
                                        &acacia_binary::binary_value::encode(&document).unwrap(),
                                        &mut LoadContext::new(AssetId::new()),
                                    )
                                    .unwrap();
                                let profile = Handle::new(AssetId::new());
                                assert!(profile.set_loading());
                                assert!(profile.set_loaded(loaded));
                                let zone = app.world.spawn();
                                app.world.insert(
                                    zone,
                                    Zone3D {
                                        shape: ZoneShape3D::Box,
                                        box_size: Vec3::splat(20.0),
                                        layers: 1,
                                        profile,
                                        ..Default::default()
                                    },
                                );
                                app.world.insert(
                                    zone,
                                    acacia_ecs::GlobalTransform3D {
                                        position: Vec3::new(0.0, 100.0, 0.0),
                                        ..Default::default()
                                    },
                                );
                            } else {
                                app.world
                                    .query_each_mut::<(&mut Atmosphere,), acacia_ecs::Active, ()>(
                                        |(atmosphere,)| {
                                            atmosphere.haze = if layers == 1 { 4.0 } else { 1.0 }
                                        },
                                    );
                            }
                            app.world
                                .resource_mut::<RenderPipeline>()
                                .shape_for(Some(path));
                        })
                    };
                    let actual = render(true);
                    let expected = render(false);
                    let worst = actual
                        .iter()
                        .zip(&expected)
                        .map(|(a, b)| a.abs_diff(*b))
                        .max()
                        .unwrap();
                    eprintln!(
                        "zoned frame {path:?} samples={samples} scale={scale} layers={layers}: error={worst}"
                    );
                    assert_eq!(worst, 0, "camera zone must match the authored atmosphere");
                }
            }
        }
    }
}
