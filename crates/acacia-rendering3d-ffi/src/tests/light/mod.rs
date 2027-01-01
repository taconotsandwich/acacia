use acacia_core::Vector2;
use acacia_ecs::world::World;

use super::component::{encode_directional, encode_disc, encode_point, encode_rect, encode_spot};
use super::*;
mod area;
mod atmosphere;
mod buffers;
mod kinds;
use crate::ffi_types::{FfiDirectionalLight3D, FfiLightBakeMode, FfiPointLight3D, FfiSpotLight3D};
use acacia_ffi_abi::Out;
use acacia_light3d::{DirectionalLight3D, DiscLight, LightBakeMode, PointLight3D, RectLight, SpotLight3D};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
};
use acacia_scripting_core::types::FfiTextureRef;
use acacia_scripting_core::{FfiEntity, StatusCode};

fn setup_world() -> World {
    crate::register();
    exit_deferred();
    end_script_overlay();
    let mut world = World::new();
    world.register_component::<DirectionalLight3D>("DirectionalLight3D");
    world.register_component::<PointLight3D>("PointLight3D");
    world.register_component::<SpotLight3D>("SpotLight3D");
    world.register_component::<RectLight>("RectLight");
    world.register_component::<DiscLight>("DiscLight");
    world
}

/// Read one light record through `get`, which must succeed.
fn read<T: Copy>(get: for<'a> extern "C" fn(FfiEntity, Out<'a, T>) -> StatusCode, entity: FfiEntity, mut out: T) -> T {
    assert_eq!(get(entity, Out::from(&mut out)), StatusCode::Ok);
    out
}

fn directional(entity: FfiEntity) -> FfiDirectionalLight3D {
    read(
        acacia_directional_light3d_get,
        entity,
        encode_directional(&DirectionalLight3D::default()),
    )
}

fn point(entity: FfiEntity) -> FfiPointLight3D {
    read(acacia_point_light3d_get, entity, encode_point(&PointLight3D::default()))
}

fn spot(entity: FfiEntity) -> FfiSpotLight3D {
    read(acacia_spot_light3d_get, entity, encode_spot(&SpotLight3D::default()))
}

#[test]
fn punctual_lights_round_trip_through_their_own_exports() {
    let mut world = setup_world();
    let entity = world.spawn();
    world.add_component(entity, DirectionalLight3D::default());
    world.add_component(entity, PointLight3D::default());
    world.add_component(entity, SpotLight3D::default());
    enter_world(&mut world, |scope| {
        use acacia_core::engine::{TextureRefParts, asset_id_from_bytes, texture_ref_from_parts};
        let cookie_asset = texture_ref_from_parts(TextureRefParts::Texture(asset_id_from_bytes([7; 16])));
        let ies_asset = texture_ref_from_parts(TextureRefParts::Texture(asset_id_from_bytes([9; 16])));
        let runtime_cookie = texture_ref_from_parts(TextureRefParts::RuntimeTexture(0x0001_0000_0000_0005));
        let directional_data = FfiDirectionalLight3D {
            cookie: FfiTextureRef::from(cookie_asset),
            color_r: 1.0,
            color_g: 0.9,
            color_b: 0.8,
            intensity: 2.5,
            angular_diameter: 1.5,
            color_temperature: 3200.0,
            volumetric_intensity: 2.0,
            shadow_bias_depth: 0.01,
            shadow_bias_slope: 2.0,
            shadow_bias_normal: 0.04,
            cookie_size_x: 12.0,
            cookie_size_y: 8.0,
            shadow_resolution: 512,
            layer_mask: 0b0101,
            casts_shadows: 0,
            contact_shadows: 1,
            atmosphere_light: crate::ffi_types::FfiAtmosphereLight::PRIMARY,
            use_color_temperature: 1,
            has_shadow_bias: 1,
            bake_mode: FfiLightBakeMode::MIXED,
        };
        let point_data = FfiPointLight3D {
            cookie: FfiTextureRef::from(cookie_asset),
            ies_profile: FfiTextureRef::from(ies_asset),
            color_r: 1.0,
            color_g: 0.5,
            color_b: 0.0,
            intensity: 800.0,
            range: 25.0,
            source_radius: 0.15,
            color_temperature: 4500.0,
            volumetric_intensity: 0.5,
            shadow_bias_depth: 0.0,
            shadow_bias_slope: 0.0,
            shadow_bias_normal: 0.0,
            shadow_resolution: 256,
            layer_mask: 0b1010,
            casts_shadows: 0,
            contact_shadows: 1,
            use_color_temperature: 1,
            has_shadow_bias: 0,
            bake_mode: FfiLightBakeMode::MIXED,
        };
        let spot_data = FfiSpotLight3D {
            cookie: FfiTextureRef::from(runtime_cookie),
            ies_profile: FfiTextureRef::from(ies_asset),
            color_r: 0.8,
            color_g: 0.8,
            color_b: 1.0,
            intensity: 400.0,
            range: 15.0,
            inner_angle: 0.2,
            outer_angle: 0.5,
            source_radius: 0.25,
            color_temperature: 9000.0,
            volumetric_intensity: 0.0,
            shadow_bias_depth: 0.002,
            shadow_bias_slope: 0.5,
            shadow_bias_normal: 0.01,
            shadow_resolution: 128,
            layer_mask: 0x8000_0001,
            casts_shadows: 1,
            contact_shadows: 0,
            use_color_temperature: 0,
            has_shadow_bias: 1,
            bake_mode: FfiLightBakeMode::MIXED,
        };
        assert_eq!(
            acacia_directional_light3d_set(entity.into(), Some(&directional_data)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_point_light3d_set(entity.into(), Some(&point_data)),
            StatusCode::Ok
        );
        assert_eq!(acacia_spot_light3d_set(entity.into(), Some(&spot_data)), StatusCode::Ok);
        assert_eq!(directional(entity.into()), directional_data);
        assert_eq!(point(entity.into()), point_data);
        assert_eq!(spot(entity.into()), spot_data);
        scope.with_mut(|world| {
            let live = world.get_component::<DirectionalLight3D>(entity).unwrap();
            assert_eq!(live.atmosphere_light(), acacia_light3d::AtmosphereLight::Primary);
            assert_eq!(live.angular_diameter(), 1.5);
            assert!(live.use_color_temperature());
            assert_eq!(live.color_temperature(), 3200.0);
            assert_eq!(live.volumetric_intensity(), 2.0);
            let bias = live.shadow_bias().unwrap();
            assert_eq!((bias.depth, bias.slope, bias.normal), (0.01, 2.0, 0.04));
            assert_eq!(live.layer_mask(), acacia_app::RenderLayerMask::new(0b0101));
            assert_eq!(live.cookie(), cookie_asset);
            assert_eq!(live.cookie_size(), Vector2::new(12.0, 8.0));
            assert!(!live.casts_shadows());
            assert!(live.contact_shadows());
            let live = world.get_component::<PointLight3D>(entity).unwrap();
            assert_eq!(live.range(), 25.0);
            assert_eq!(live.source_radius(), 0.15);
            assert!(live.use_color_temperature());
            assert_eq!(live.color_temperature(), 4500.0);
            assert_eq!(live.volumetric_intensity(), 0.5);
            assert_eq!(live.shadow_bias(), None);
            assert_eq!(live.cookie(), cookie_asset);
            assert_eq!(live.ies_profile(), ies_asset);
            assert_eq!(live.layer_mask(), acacia_app::RenderLayerMask::new(0b1010));
            let live = world.get_component::<SpotLight3D>(entity).unwrap();
            assert_eq!(live.inner_angle(), 0.2);
            assert_eq!(live.outer_angle(), 0.5);
            assert_eq!(live.shadow_resolution(), 128);
            assert!(!live.use_color_temperature());
            assert_eq!(live.color_temperature(), 9000.0);
            assert_eq!(live.volumetric_intensity(), 0.0);
            let bias = live.shadow_bias().unwrap();
            assert_eq!((bias.depth, bias.slope, bias.normal), (0.002, 0.5, 0.01));
            assert_eq!(live.cookie(), runtime_cookie);
            assert_eq!(live.ies_profile(), ies_asset);
            assert_eq!(live.layer_mask(), acacia_app::RenderLayerMask::new(0x8000_0001));
        });
    })
    .expect("no world is bound");
}

#[test]
fn punctual_light_sets_reject_invalid_values_and_keep_the_component() {
    let mut world = setup_world();
    let entity = world.spawn();
    world.add_component(entity, DirectionalLight3D::default());
    world.add_component(entity, PointLight3D::default());
    world.add_component(entity, SpotLight3D::default());
    enter_world(&mut world, |scope| {
        let directional_data = encode_directional(&DirectionalLight3D::default());
        for (invalid, message) in [
            (
                FfiDirectionalLight3D {
                    casts_shadows: 2,
                    ..directional_data
                },
                "light shadow flags must be 0 or 1",
            ),
            (
                FfiDirectionalLight3D {
                    angular_diameter: std::f32::consts::PI + 0.1,
                    ..directional_data
                },
                "light angular diameter must be finite and in 0..=PI radians",
            ),
            (
                FfiDirectionalLight3D {
                    angular_diameter: f32::NAN,
                    ..directional_data
                },
                "light angular diameter must be finite and in 0..=PI radians",
            ),
            (
                FfiDirectionalLight3D {
                    color_temperature: 500.0,
                    ..directional_data
                },
                "light color temperature must be finite and in 1000..=20000 K",
            ),
            (
                FfiDirectionalLight3D {
                    volumetric_intensity: -1.0,
                    ..directional_data
                },
                "light volumetric intensity must be finite and non-negative",
            ),
            (
                FfiDirectionalLight3D {
                    has_shadow_bias: 1,
                    shadow_bias_normal: -0.01,
                    ..directional_data
                },
                "light shadow bias values must be finite and non-negative",
            ),
            (
                FfiDirectionalLight3D {
                    use_color_temperature: 2,
                    ..directional_data
                },
                "light boolean flags must be 0 or 1",
            ),
            (
                FfiDirectionalLight3D {
                    has_shadow_bias: 2,
                    ..directional_data
                },
                "light boolean flags must be 0 or 1",
            ),
            (
                FfiDirectionalLight3D {
                    color_r: f32::NAN,
                    ..directional_data
                },
                "light color channels must be finite and in 0..=1",
            ),
            (
                FfiDirectionalLight3D {
                    cookie_size_x: 0.0,
                    ..directional_data
                },
                "light cookie size axes must be finite and positive",
            ),
            (
                FfiDirectionalLight3D {
                    cookie: FfiTextureRef {
                        kind: 99,
                        _pad: [0; 7],
                        handle: 0,
                        asset_id: [0; 16],
                    },
                    ..directional_data
                },
                "cookie: 99 is not a texture kind",
            ),
        ] {
            assert_eq!(
                acacia_directional_light3d_set(entity.into(), Some(&invalid)),
                StatusCode::InvalidArgument
            );
            assert_eq!(peek_last_error(), message);
        }
        let point_data = encode_point(&PointLight3D::default());
        for (invalid, message) in [
            (
                FfiPointLight3D {
                    contact_shadows: 2,
                    ..point_data
                },
                "light shadow flags must be 0 or 1",
            ),
            (
                FfiPointLight3D {
                    intensity: -1.0,
                    ..point_data
                },
                "light intensity must be finite and non-negative",
            ),
            (
                FfiPointLight3D {
                    range: 0.0,
                    ..point_data
                },
                "light range must be finite and positive",
            ),
            (
                FfiPointLight3D {
                    source_radius: -0.1,
                    ..point_data
                },
                "light source radius must be finite and non-negative",
            ),
            (
                FfiPointLight3D {
                    shadow_resolution: 0,
                    ..point_data
                },
                "light shadow resolution must be greater than zero",
            ),
            (
                FfiPointLight3D {
                    ies_profile: FfiTextureRef {
                        kind: 77,
                        _pad: [0; 7],
                        handle: 0,
                        asset_id: [0; 16],
                    },
                    ..point_data
                },
                "ies_profile: 77 is not a texture kind",
            ),
        ] {
            assert_eq!(
                acacia_point_light3d_set(entity.into(), Some(&invalid)),
                StatusCode::InvalidArgument
            );
            assert_eq!(peek_last_error(), message);
        }
        let spot_data = encode_spot(&SpotLight3D::default());
        for (invalid, message) in [
            (
                FfiSpotLight3D {
                    inner_angle: 0.8,
                    outer_angle: 0.5,
                    ..spot_data
                },
                "spot light inner angle must not exceed its outer angle",
            ),
            (
                FfiSpotLight3D {
                    outer_angle: std::f32::consts::FRAC_PI_2 + 0.1,
                    ..spot_data
                },
                "spot light angles must be finite and in 0..=PI/2 radians",
            ),
            (
                FfiSpotLight3D {
                    source_radius: f32::NAN,
                    ..spot_data
                },
                "light source radius must be finite and non-negative",
            ),
        ] {
            assert_eq!(
                acacia_spot_light3d_set(entity.into(), Some(&invalid)),
                StatusCode::InvalidArgument
            );
            assert_eq!(peek_last_error(), message);
        }
        assert_eq!(
            acacia_spot_light3d_set(entity.into(), None),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "data: null pointer");
        scope.with_mut(|world| {
            assert_eq!(
                world.get_component::<DirectionalLight3D>(entity).as_deref(),
                Some(&DirectionalLight3D::default())
            );
            assert_eq!(
                world.get_component::<PointLight3D>(entity).as_deref(),
                Some(&PointLight3D::default())
            );
            assert_eq!(
                world.get_component::<SpotLight3D>(entity).as_deref(),
                Some(&SpotLight3D::default())
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn light_get_reports_a_missing_kind_a_null_out_a_dead_entity_and_no_world() {
    let mut world = setup_world();
    let entity = world.spawn();
    let dead = world.spawn();
    world.despawn(dead);
    let mut out = encode_spot(&SpotLight3D::default());
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_spot_light3d_get(entity.into(), Out::from(&mut out)),
            StatusCode::ComponentNotFound
        );
        assert_eq!(peek_last_error(), "entity has no SpotLight3D component");
        assert_eq!(
            acacia_spot_light3d_get(entity.into(), Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out: null pointer");
        assert_eq!(
            acacia_spot_light3d_get(dead.into(), Out::from(&mut out)),
            StatusCode::EntityDead
        );
    })
    .expect("no world is bound");
    assert_eq!(
        acacia_spot_light3d_get(FfiEntity(1), Out::from(&mut out)),
        StatusCode::InternalError
    );
}

/// In a deferred callback a set is read back by the same callback and
/// reaches the live component only at the flush.
#[test]
fn deferred_light_set_reads_its_own_write_and_applies_at_the_flush() {
    let mut world = setup_world();
    let entity = world.spawn();
    world.add_component(entity, PointLight3D::default().with_intensity(1.0).unwrap());
    enter_world(&mut world, |scope| {
        let written = FfiPointLight3D {
            intensity: 9.0,
            range: 20.0,
            source_radius: 0.3,
            layer_mask: 0b1100,
            ..encode_point(&PointLight3D::default())
        };
        enter_deferred();
        begin_script_overlay();
        assert_eq!(acacia_point_light3d_set(entity.into(), Some(&written)), StatusCode::Ok);
        assert_eq!(point(entity.into()), written, "getter must read its own deferred write");
        scope.with_mut(|world| {
            let live = world.get_component::<PointLight3D>(entity).unwrap();
            assert_eq!(live.intensity(), 1.0, "live world must not be mutated");
        });
        end_script_overlay();
        exit_deferred();
        scope.with_mut(|world| {
            assert_eq!(flush_core_commands(world), StatusCode::Ok);
            let live = world.get_component::<PointLight3D>(entity).unwrap();
            assert_eq!(live.intensity(), 9.0);
            assert_eq!(live.range(), 20.0);
            assert_eq!(live.source_radius(), 0.3);
            assert_eq!(live.layer_mask(), acacia_app::RenderLayerMask::new(0b1100));
        });
    })
    .expect("no world is bound");
}

#[test]
fn all_five_light_kinds_expose_read_only_bake_mode_and_preserve_it_on_set() {
    let mut world = setup_world();
    let entity = world.spawn();
    for (mode, expected_ffi, tampered_ffi) in [
        (
            LightBakeMode::Realtime,
            FfiLightBakeMode::REALTIME,
            FfiLightBakeMode::BAKED,
        ),
        (
            LightBakeMode::Mixed,
            FfiLightBakeMode::MIXED,
            FfiLightBakeMode::REALTIME,
        ),
        (LightBakeMode::Baked, FfiLightBakeMode::BAKED, FfiLightBakeMode::MIXED),
    ] {
        world.add_component(entity, DirectionalLight3D::default().with_bake_mode(mode));
        world.add_component(entity, PointLight3D::default().with_bake_mode(mode));
        world.add_component(entity, SpotLight3D::default().with_bake_mode(mode));
        world.add_component(entity, RectLight::default().with_bake_mode(mode));
        world.add_component(entity, DiscLight::default().with_bake_mode(mode));

        enter_world(&mut world, |scope| {
            assert_eq!(directional(entity.into()).bake_mode, expected_ffi);
            assert_eq!(point(entity.into()).bake_mode, expected_ffi);
            assert_eq!(spot(entity.into()).bake_mode, expected_ffi);
            let rect_before = read(acacia_rect_light_get, entity.into(), encode_rect(&RectLight::default()));
            let disc_before = read(acacia_disc_light_get, entity.into(), encode_disc(&DiscLight::default()));
            assert_eq!(rect_before.bake_mode, expected_ffi);
            assert_eq!(disc_before.bake_mode, expected_ffi);

            for deferred in [false, true] {
                if deferred {
                    enter_deferred();
                    begin_script_overlay();
                }

                let mut dir = directional(entity.into());
                dir.intensity = if deferred { 4.0 } else { 3.0 };
                dir.bake_mode = tampered_ffi;
                assert_eq!(
                    acacia_directional_light3d_set(entity.into(), Some(&dir)),
                    StatusCode::Ok
                );
                assert_eq!(directional(entity.into()).bake_mode, expected_ffi);

                let mut pt = point(entity.into());
                pt.intensity = if deferred { 90.0 } else { 80.0 };
                pt.bake_mode = tampered_ffi;
                assert_eq!(acacia_point_light3d_set(entity.into(), Some(&pt)), StatusCode::Ok);
                assert_eq!(point(entity.into()).bake_mode, expected_ffi);

                let mut sp = spot(entity.into());
                sp.intensity = if deferred { 70.0 } else { 60.0 };
                sp.bake_mode = tampered_ffi;
                assert_eq!(acacia_spot_light3d_set(entity.into(), Some(&sp)), StatusCode::Ok);
                assert_eq!(spot(entity.into()).bake_mode, expected_ffi);

                let mut rect = read(acacia_rect_light_get, entity.into(), encode_rect(&RectLight::default()));
                rect.intensity = if deferred { 50.0 } else { 40.0 };
                rect.bake_mode = tampered_ffi;
                assert_eq!(acacia_rect_light_set(entity.into(), Some(&rect)), StatusCode::Ok);
                assert_eq!(
                    read(acacia_rect_light_get, entity.into(), encode_rect(&RectLight::default())).bake_mode,
                    expected_ffi
                );

                let mut disc = read(acacia_disc_light_get, entity.into(), encode_disc(&DiscLight::default()));
                disc.intensity = if deferred { 30.0 } else { 20.0 };
                disc.bake_mode = tampered_ffi;
                assert_eq!(acacia_disc_light_set(entity.into(), Some(&disc)), StatusCode::Ok);
                assert_eq!(
                    read(acacia_disc_light_get, entity.into(), encode_disc(&DiscLight::default())).bake_mode,
                    expected_ffi
                );

                if deferred {
                    end_script_overlay();
                    exit_deferred();
                    scope.with_mut(|world| {
                        assert_eq!(flush_core_commands(world), StatusCode::Ok);
                    });
                }

                scope.with_mut(|world| {
                    assert_eq!(
                        world.get_component::<DirectionalLight3D>(entity).unwrap().bake_mode(),
                        mode
                    );
                    assert_eq!(world.get_component::<PointLight3D>(entity).unwrap().bake_mode(), mode);
                    assert_eq!(world.get_component::<SpotLight3D>(entity).unwrap().bake_mode(), mode);
                    assert_eq!(world.get_component::<RectLight>(entity).unwrap().bake_mode(), mode);
                    assert_eq!(world.get_component::<DiscLight>(entity).unwrap().bake_mode(), mode);
                });
            }
        })
        .expect("no world is bound");
    }
}
