//! Full-frame sunlight agrees with the CPU atmosphere model.
use super::surface::{SurfaceRenderer, SurfaceScene};
use acacia_core::Vector3;
use acacia_gpu::GpuDevice;
use acacia_light3d::AtmosphereLight;
use acacia_zone::engine::ZoneProfileHandle;

pub fn qualify(gpu: &GpuDevice) {
    let shaders = super::physical::library(gpu);
    // This exact CPU twin compares independent first-frame worlds at each
    // height and atmosphere-light role; the other matrix fixtures retain reuse.
    for samples in [1, 4] {
        for scale in [1.0, 0.75] {
            for forward in [false, true] {
                for (altitude, role) in [(0.0, AtmosphereLight::Primary), (20_000.0, AtmosphereLight::Secondary)] {
                    let scene = SurfaceScene {
                        base_color: [0.5, 0.5, 0.5, 1.0],
                        samples,
                        scale,
                        forward,
                        transmission: 0.0,
                        kind: acacia_core::MaterialPipelineKind::Pbr,
                        altitude,
                        role,
                    };
                    let renderer = || SurfaceRenderer::new(gpu, &shaders, samples);
                    let actual = renderer().render(&scene, false);
                    let reference = renderer().render(&scene, true);
                    let error = actual.iter().zip(reference).map(|(a, b)| a.abs_diff(b)).max().unwrap();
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
    use acacia_binary::{Table, Value};
    use acacia_core::{Asset, AssetId};
    use acacia_environment::Atmosphere;
    use acacia_loader::Handle;
    use acacia_render::{AcaciaRenderer, CameraClearMode, RenderingPath};
    use acacia_render3d::Camera3D;
    use acacia_zone::{Zone3D, ZoneOverrideRegistry, ZoneProfile, ZoneShape3D};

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
                        kind: acacia_core::MaterialPipelineKind::Pbr,
                        altitude: 100.0,
                        role: AtmosphereLight::Primary,
                        base_color: [0.4, 0.4, 0.4, 1.0],
                    };
                    let render = |zoned| {
                        let mut renderer = SurfaceRenderer::new(gpu, &shaders, samples);
                        renderer.render_pixels(&scene, false, |app| {
                            app.world
                                .query_each_mut::<(&mut Camera3D,), acacia_ecs::Active, ()>(|(mut camera,)| {
                                    camera.set_zone_layers(acacia_zone::ZoneLayerMask::new(layers));
                                    camera.set_clear_mode(CameraClearMode::Sky);
                                });
                            if zoned {
                                let field = Table::from([
                                    ("name".into(), Value::String("haze".into())),
                                    ("overrides".into(), Value::Boolean(true)),
                                    ("value".into(), Value::Float(4.0)),
                                ]);
                                let entry = Table::from([
                                    (
                                        "type_name".into(),
                                        Value::String("acacia.environment.Atmosphere".into()),
                                    ),
                                    ("fields".into(), Value::Array(vec![Value::Table(field)])),
                                ]);
                                let document = Value::Table(Table::from([
                                    ("type".into(), Value::String(ZoneProfile::TYPE_NAME.into())),
                                    ("overrides".into(), Value::Array(vec![Value::Table(entry)])),
                                ]));
                                let registry = app.world.resource::<ZoneOverrideRegistry>();
                                let loaded = acacia_zone::engine::decode_zone_profile(
                                    &acacia_binary::binary_value::encode(&document).unwrap(),
                                    &registry,
                                )
                                .unwrap();
                                drop(registry);
                                let profile = Handle::new(AssetId::new());
                                assert!(acacia_loader::engine::handle_set_loading(&profile));
                                assert!(acacia_loader::engine::handle_set_loaded(&profile, loaded));
                                let zone = app.world.spawn();
                                app.world.insert(
                                    zone,
                                    Zone3D::default()
                                        .with_shape(ZoneShape3D::cuboid(Vector3::splat(20.0)))
                                        .unwrap()
                                        .with_layers(acacia_zone::ZoneLayerMask::new(1))
                                        .with_profile_handle(profile),
                                );
                                app.world.insert(
                                    zone,
                                    acacia_ecs::Transform3D::identity()
                                        .with_local_position(Vector3::new(0.0, 100.0, 0.0))
                                        .to_world(),
                                );
                            } else {
                                app.world.query_each_mut::<(&mut Atmosphere,), acacia_ecs::Active, ()>(
                                    |(mut atmosphere,)| {
                                        atmosphere.set_haze(if layers == 1 { 4.0 } else { 1.0 }).unwrap()
                                    },
                                );
                            }
                            app.world.resource_mut::<AcaciaRenderer>().shape_for(Some(path));
                        })
                    };
                    let actual = render(true);
                    let expected = render(false);
                    let worst = actual.iter().zip(&expected).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
                    eprintln!("zoned frame {path:?} samples={samples} scale={scale} layers={layers}: error={worst}");
                    assert_eq!(worst, 0, "camera zone must match the authored atmosphere");
                }
            }
        }
    }
}
