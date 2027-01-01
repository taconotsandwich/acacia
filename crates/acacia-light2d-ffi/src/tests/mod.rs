use crate::component::{encode_ambient, encode_directional, encode_point, encode_spot};
use crate::ffi_types::{FfiAmbientLight, FfiDirectionalLight2D, FfiPointLight2D, FfiSpotLight2D};
use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_core::{AssetId, Vector2};
use acacia_ecs::world::World;
use acacia_ffi_abi::Out;
use acacia_light2d::{AmbientLight, DirectionalLight2D, PointLight2D, ShadowCaster, SpotLight2D};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
};
use acacia_scripting_core::types::FfiTextureRef;
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode};

use super::*;

mod buffers;
mod kinds;
mod last_error;

fn setup_world() -> World {
    crate::register();
    exit_deferred();
    end_script_overlay();
    let mut world = World::new();
    world.register_component::<PointLight2D>("PointLight2D");
    world.register_component::<SpotLight2D>("SpotLight2D");
    world.register_component::<DirectionalLight2D>("DirectionalLight2D");
    world.register_component::<AmbientLight>("AmbientLight");
    world.register_component::<ShadowCaster>("ShadowCaster");
    world
}

/// Read one light record through `get`, which must succeed.
fn read<T: Copy>(get: for<'a> extern "C" fn(FfiEntity, Out<'a, T>) -> StatusCode, entity: FfiEntity, mut out: T) -> T {
    assert_eq!(get(entity, Out::from(&mut out)), StatusCode::Ok);
    out
}

/// The cookie record of the reference that names `parts`.
fn cookie(parts: TextureRefParts) -> FfiTextureRef {
    texture_ref_from_parts(parts).into()
}

fn point(entity: FfiEntity) -> FfiPointLight2D {
    read(acacia_point_light2d_get, entity, encode_point(&PointLight2D::default()))
}

fn spot(entity: FfiEntity) -> FfiSpotLight2D {
    read(acacia_spot_light2d_get, entity, encode_spot(&SpotLight2D::default()))
}

fn directional(entity: FfiEntity) -> FfiDirectionalLight2D {
    read(
        acacia_directional_light2d_get,
        entity,
        encode_directional(&DirectionalLight2D::default()),
    )
}

fn ambient(entity: FfiEntity) -> FfiAmbientLight {
    read(
        acacia_ambient_light_get,
        entity,
        encode_ambient(&AmbientLight::default()),
    )
}

#[test]
fn lights_round_trip_through_their_own_exports() {
    let mut world = setup_world();
    let entity = world.spawn();
    world.add_component(entity, PointLight2D::default());
    world.add_component(entity, SpotLight2D::default());
    world.add_component(entity, DirectionalLight2D::default());
    world.add_component(entity, AmbientLight::default());
    enter_world(&mut world, |scope| {
        let point_data = FfiPointLight2D {
            color_r: 1.0,
            color_g: 0.5,
            color_b: 0.0,
            intensity: 4.0,
            radius: 10.0,
            falloff: 2.0,
            dither: 0.75,
            falloff_bands: 4,
            shadow_strength: 0.6,
            shadow_softness: 0.4,
            target_sort_layers: [1 << 3, 0, 0, 0, 0, 0, 0, 1 << 31],
            casts_shadows: 0,
            cookie: cookie(TextureRefParts::Texture(AssetId::new())),
        };
        let spot_data = FfiSpotLight2D {
            color_r: 0.25,
            color_g: 0.75,
            color_b: 1.0,
            intensity: 3.5,
            radius: 12.0,
            falloff: 1.5,
            inner_angle: 0.6,
            outer_angle: 1.2,
            dither: 0.5,
            falloff_bands: 3,
            shadow_strength: 0.7,
            shadow_softness: 0.3,
            target_sort_layers: [1 << 1, 1, 0, 0, 0, 0, 0, 0],
            casts_shadows: 1,
            cookie: cookie(TextureRefParts::RuntimeTexture(7)),
        };
        let directional_data = FfiDirectionalLight2D {
            color_r: 0.9,
            color_g: 0.9,
            color_b: 1.0,
            intensity: 2.0,
            direction_x: 0.0,
            direction_y: -1.0,
            target_sort_layers: [0, 0, 0, 1 << 31, 1, 0, 0, 0],
        };
        let ambient_data = FfiAmbientLight {
            color_r: 0.1,
            color_g: 0.1,
            color_b: 0.15,
            intensity: 0.3,
            target_sort_layers: [1, 0, 0, 0, 0, 0, 0, 0],
        };
        assert_eq!(
            acacia_point_light2d_set(entity.into(), Some(&point_data)),
            StatusCode::Ok
        );
        assert_eq!(acacia_spot_light2d_set(entity.into(), Some(&spot_data)), StatusCode::Ok);
        assert_eq!(
            acacia_directional_light2d_set(entity.into(), Some(&directional_data)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_ambient_light_set(entity.into(), Some(&ambient_data)),
            StatusCode::Ok
        );
        assert_eq!(point(entity.into()), point_data);
        assert_eq!(spot(entity.into()), spot_data);
        assert_eq!(directional(entity.into()), directional_data);
        assert_eq!(ambient(entity.into()), ambient_data);
        let narrowed_spot = FfiSpotLight2D {
            inner_angle: 0.1,
            outer_angle: 0.2,
            ..spot_data
        };
        assert_eq!(
            acacia_spot_light2d_set(entity.into(), Some(&narrowed_spot)),
            StatusCode::Ok
        );
        assert_eq!(spot(entity.into()), narrowed_spot);
        let widened_spot = FfiSpotLight2D {
            inner_angle: 1.0,
            outer_angle: 1.5,
            ..spot_data
        };
        assert_eq!(
            acacia_spot_light2d_set(entity.into(), Some(&widened_spot)),
            StatusCode::Ok
        );
        assert_eq!(spot(entity.into()), widened_spot);
        scope.with_mut(|world| {
            let point_light = world.get_component::<PointLight2D>(entity).unwrap();
            assert_eq!(point_light.falloff(), 2.0);
            assert_eq!(point_light.falloff_bands(), 4);
            assert_eq!(point_light.dither(), 0.75);
            assert!(!point_light.casts_shadows());
            assert_eq!(point_light.shadow_strength(), 0.6);
            assert_eq!(point_light.shadow_softness(), 0.4);
            assert_eq!(
                point_light
                    .target_sort_layers()
                    .iter()
                    .map(|l| l.index())
                    .collect::<Vec<_>>(),
                vec![3, 255]
            );
            assert_eq!(FfiTextureRef::from(point_light.cookie()), point_data.cookie);
            let spot_light = world.get_component::<SpotLight2D>(entity).unwrap();
            assert_eq!(spot_light.inner_angle(), 1.0);
            assert_eq!(spot_light.outer_angle(), 1.5);
            assert_eq!(spot_light.falloff_bands(), 3);
            assert_eq!(spot_light.dither(), 0.5);
            assert!(spot_light.casts_shadows());
            assert_eq!(spot_light.shadow_strength(), 0.7);
            assert_eq!(spot_light.shadow_softness(), 0.3);
            assert_eq!(FfiTextureRef::from(spot_light.cookie()), spot_data.cookie);
            assert_eq!(
                spot_light
                    .target_sort_layers()
                    .iter()
                    .map(|l| l.index())
                    .collect::<Vec<_>>(),
                vec![1, 32]
            );
            let dir_light = world.get_component::<DirectionalLight2D>(entity).unwrap();
            assert_eq!(dir_light.direction(), Vector2::new(0.0, -1.0));
            assert_eq!(
                dir_light
                    .target_sort_layers()
                    .iter()
                    .map(|l| l.index())
                    .collect::<Vec<_>>(),
                vec![127, 128]
            );
            let amb_light = world.get_component::<AmbientLight>(entity).unwrap();
            assert_eq!(amb_light.intensity(), 0.3);
            assert_eq!(
                amb_light
                    .target_sort_layers()
                    .iter()
                    .map(|l| l.index())
                    .collect::<Vec<_>>(),
                vec![0]
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn light_sets_reject_invalid_values_and_keep_the_component() {
    let mut world = setup_world();
    let entity = world.spawn();
    world.add_component(entity, PointLight2D::default());
    world.add_component(entity, SpotLight2D::default());
    world.add_component(entity, DirectionalLight2D::default());
    world.add_component(entity, AmbientLight::default());
    enter_world(&mut world, |scope| {
        let point_data = encode_point(&PointLight2D::default());
        for (invalid, message) in [
            (
                FfiPointLight2D {
                    color_g: 2.0,
                    ..point_data
                },
                "2D light color channels must be finite and in 0..=1",
            ),
            (
                FfiPointLight2D {
                    intensity: -1.0,
                    ..point_data
                },
                "2D light intensity must be finite and non-negative",
            ),
            (
                FfiPointLight2D {
                    radius: 0.0,
                    ..point_data
                },
                "2D point light radius must be finite and positive",
            ),
            (
                FfiPointLight2D {
                    falloff: f32::NAN,
                    ..point_data
                },
                "2D point light falloff must be finite and positive",
            ),
            (
                FfiPointLight2D {
                    dither: -0.1,
                    ..point_data
                },
                "2D point light dither must be finite and in 0..=1",
            ),
            (
                FfiPointLight2D {
                    dither: 1.1,
                    ..point_data
                },
                "2D point light dither must be finite and in 0..=1",
            ),
            (
                FfiPointLight2D {
                    dither: f32::NAN,
                    ..point_data
                },
                "2D point light dither must be finite and in 0..=1",
            ),
            (
                FfiPointLight2D {
                    dither: f32::INFINITY,
                    ..point_data
                },
                "2D point light dither must be finite and in 0..=1",
            ),
            (
                FfiPointLight2D {
                    shadow_strength: -0.1,
                    ..point_data
                },
                "2D point light shadow strength must be finite and in 0..=1",
            ),
            (
                FfiPointLight2D {
                    shadow_strength: 1.1,
                    ..point_data
                },
                "2D point light shadow strength must be finite and in 0..=1",
            ),
            (
                FfiPointLight2D {
                    shadow_strength: f32::NAN,
                    ..point_data
                },
                "2D point light shadow strength must be finite and in 0..=1",
            ),
            (
                FfiPointLight2D {
                    shadow_softness: -0.1,
                    ..point_data
                },
                "2D point light shadow softness must be finite and in 0..=1",
            ),
            (
                FfiPointLight2D {
                    shadow_softness: 1.1,
                    ..point_data
                },
                "2D point light shadow softness must be finite and in 0..=1",
            ),
            (
                FfiPointLight2D {
                    shadow_softness: f32::INFINITY,
                    ..point_data
                },
                "2D point light shadow softness must be finite and in 0..=1",
            ),
            (
                FfiPointLight2D {
                    casts_shadows: 2,
                    ..point_data
                },
                "2D light casts_shadows must be 0 or 1",
            ),
            (
                FfiPointLight2D {
                    cookie: FfiTextureRef {
                        kind: 9,
                        ..FfiTextureRef::default()
                    },
                    ..point_data
                },
                "2D light cookie: 9 is not a texture kind",
            ),
            (
                FfiPointLight2D {
                    cookie: FfiTextureRef {
                        handle: 3,
                        ..cookie(TextureRefParts::Texture(AssetId::new()))
                    },
                    ..point_data
                },
                "2D light cookie: a texture asset carries no handle",
            ),
        ] {
            assert_eq!(
                acacia_point_light2d_set(entity.into(), Some(&invalid)),
                StatusCode::InvalidArgument
            );
            assert_eq!(peek_last_error(), message);
        }
        let spot_data = encode_spot(&SpotLight2D::default());
        for (invalid, message) in [
            (
                FfiSpotLight2D {
                    inner_angle: -0.1,
                    ..spot_data
                },
                "2D spot light angles must be finite and in 0..=PI radians",
            ),
            (
                FfiSpotLight2D {
                    outer_angle: std::f32::consts::PI + 0.1,
                    ..spot_data
                },
                "2D spot light angles must be finite and in 0..=PI radians",
            ),
            (
                FfiSpotLight2D {
                    inner_angle: 0.8,
                    outer_angle: 0.4,
                    ..spot_data
                },
                "2D spot light inner angle must not exceed its outer angle",
            ),
            (
                FfiSpotLight2D {
                    casts_shadows: 2,
                    ..spot_data
                },
                "2D light casts_shadows must be 0 or 1",
            ),
            (
                FfiSpotLight2D {
                    cookie: FfiTextureRef {
                        kind: 9,
                        ..FfiTextureRef::default()
                    },
                    ..spot_data
                },
                "2D light cookie: 9 is not a texture kind",
            ),
            (
                FfiSpotLight2D {
                    cookie: FfiTextureRef {
                        handle: 3,
                        ..cookie(TextureRefParts::Texture(AssetId::new()))
                    },
                    ..spot_data
                },
                "2D light cookie: a texture asset carries no handle",
            ),
        ] {
            assert_eq!(
                acacia_spot_light2d_set(entity.into(), Some(&invalid)),
                StatusCode::InvalidArgument
            );
            assert_eq!(peek_last_error(), message);
        }
        let directional_data = encode_directional(&DirectionalLight2D::default());
        for (invalid, message) in [
            (
                FfiDirectionalLight2D {
                    direction_x: 0.0,
                    direction_y: 0.0,
                    ..directional_data
                },
                "2D directional light direction must be finite and not zero",
            ),
            (
                FfiDirectionalLight2D {
                    direction_y: f32::INFINITY,
                    ..directional_data
                },
                "2D directional light direction must be finite and not zero",
            ),
        ] {
            assert_eq!(
                acacia_directional_light2d_set(entity.into(), Some(&invalid)),
                StatusCode::InvalidArgument
            );
            assert_eq!(peek_last_error(), message);
        }
        let ambient_data = FfiAmbientLight {
            color_b: -0.5,
            ..encode_ambient(&AmbientLight::default())
        };
        assert_eq!(
            acacia_ambient_light_set(entity.into(), Some(&ambient_data)),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "2D light color channels must be finite and in 0..=1");
        assert_eq!(
            acacia_ambient_light_set(entity.into(), None),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "data: null pointer");
        scope.with_mut(|world| {
            assert_eq!(
                world.get_component::<PointLight2D>(entity).as_deref(),
                Some(&PointLight2D::default())
            );
            assert_eq!(
                world.get_component::<SpotLight2D>(entity).as_deref(),
                Some(&SpotLight2D::default())
            );
            assert_eq!(
                world.get_component::<DirectionalLight2D>(entity).as_deref(),
                Some(&DirectionalLight2D::default())
            );
            assert_eq!(
                world.get_component::<AmbientLight>(entity).as_deref(),
                Some(&AmbientLight::default())
            );
        });
    })
    .expect("no world is bound");
}

/// In a deferred callback a set is read back by the same callback and
/// reaches the live component only at the flush.
#[test]
fn deferred_light_set_reads_its_own_write_and_applies_at_the_flush() {
    let mut world = setup_world();
    let entity = world.spawn();
    world.add_component(entity, PointLight2D::default().with_intensity(1.0).unwrap());
    world.add_component(entity, SpotLight2D::default().with_intensity(1.0).unwrap());
    enter_world(&mut world, |scope| {
        let written = FfiPointLight2D {
            color_r: 0.25,
            color_g: 0.5,
            color_b: 0.75,
            intensity: 3.0,
            radius: 4.0,
            falloff: 2.0,
            dither: 0.5,
            falloff_bands: 3,
            shadow_strength: 0.7,
            shadow_softness: 0.3,
            target_sort_layers: [1 << 5, 0, 0, 0, 0, 0, 0, 0],
            casts_shadows: 0,
            cookie: cookie(TextureRefParts::RenderTexture(AssetId::new())),
        };
        let written_spot = FfiSpotLight2D {
            color_r: 0.2,
            color_g: 0.4,
            color_b: 0.8,
            intensity: 4.0,
            radius: 7.0,
            falloff: 1.5,
            inner_angle: 0.7,
            outer_angle: 1.1,
            dither: 0.25,
            falloff_bands: 2,
            shadow_strength: 0.8,
            shadow_softness: 0.2,
            target_sort_layers: [1 << 2, 0, 0, 0, 0, 0, 0, 0],
            casts_shadows: 0,
            cookie: cookie(TextureRefParts::RuntimeRenderTexture(9)),
        };
        enter_deferred();
        begin_script_overlay();
        assert_eq!(acacia_point_light2d_set(entity.into(), Some(&written)), StatusCode::Ok);
        assert_eq!(
            acacia_spot_light2d_set(entity.into(), Some(&written_spot)),
            StatusCode::Ok
        );
        assert_eq!(point(entity.into()), written, "getter must read its own deferred write");
        assert_eq!(
            spot(entity.into()),
            written_spot,
            "spot getter must read its own deferred write"
        );
        scope.with_mut(|world| {
            assert_eq!(world.get_component::<PointLight2D>(entity).unwrap().intensity(), 1.0);
            assert_eq!(world.get_component::<SpotLight2D>(entity).unwrap().intensity(), 1.0);
        });
        end_script_overlay();
        exit_deferred();
        scope.with_mut(|world| {
            assert_eq!(flush_core_commands(world), StatusCode::Ok);
            let applied = world.get_component::<PointLight2D>(entity).unwrap();
            assert_eq!(applied.intensity(), written.intensity);
            assert_eq!(applied.radius(), written.radius);
            assert_eq!(applied.falloff_bands(), written.falloff_bands);
            assert_eq!(applied.dither(), written.dither);
            assert!(!applied.casts_shadows());
            assert_eq!(applied.shadow_strength(), written.shadow_strength);
            assert_eq!(applied.shadow_softness(), written.shadow_softness);
            assert_eq!(FfiTextureRef::from(applied.cookie()), written.cookie);
            let applied_spot = world.get_component::<SpotLight2D>(entity).unwrap();
            assert_eq!(applied_spot.intensity(), written_spot.intensity);
            assert_eq!(applied_spot.inner_angle(), written_spot.inner_angle);
            assert_eq!(applied_spot.outer_angle(), written_spot.outer_angle);
            assert!(!applied_spot.casts_shadows());
            assert_eq!(FfiTextureRef::from(applied_spot.cookie()), written_spot.cookie);
        });
    })
    .expect("no world is bound");
}

#[test]
fn light_get_reports_a_missing_kind_a_dead_entity_and_no_world() {
    let mut world = setup_world();
    let entity = world.spawn();
    let dead = world.spawn();
    world.despawn(dead);
    let mut out = encode_ambient(&AmbientLight::default());
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_ambient_light_get(entity.into(), Out::from(&mut out)),
            StatusCode::ComponentNotFound
        );
        assert_eq!(peek_last_error(), "entity has no AmbientLight component");
        assert_eq!(
            acacia_ambient_light_get(dead.into(), Out::from(&mut out)),
            StatusCode::EntityDead
        );
    })
    .expect("no world is bound");
    assert_eq!(
        acacia_ambient_light_get(FfiEntity(1), Out::from(&mut out)),
        StatusCode::InternalError
    );
}

// --- ShadowCaster ---

#[test]
fn shadow_caster2d_round_trip() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        scope.with_mut(|world| {
            world.add_component(acacia_core::Entity::from(entity), ShadowCaster::default());
        });

        let verts = [
            FfiVec2 { x: 0.0, y: 0.0 },
            FfiVec2 { x: 1.0, y: 0.0 },
            FfiVec2 { x: 0.5, y: 1.0 },
        ];
        // SAFETY: `verts` holds `verts.len()` readable vertices.
        let status = unsafe { acacia_shadow_caster_set_shape(entity, verts.as_ptr(), verts.len()) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = [FfiVec2 { x: 0.0, y: 0.0 }; 8];
        let mut total = 0usize;
        // SAFETY: `out` holds `out.len()` writable vertices.
        let get_status =
            unsafe { acacia_shadow_caster_get_shape(entity, out.as_mut_ptr(), out.len(), Out::from(&mut total)) };
        assert_eq!(get_status, StatusCode::Ok);
        assert_eq!(total, 3);
        assert_eq!(out[0].x, 0.0);
        assert_eq!(out[1].x, 1.0);
        assert_eq!(out[2].x, 0.5);
        assert_eq!(out[2].y, 1.0);

        let bad = [FfiVec2 { x: 0.0, y: f32::NAN }];
        // SAFETY: `bad` holds `bad.len()` readable vertices.
        let bad_status = unsafe { acacia_shadow_caster_set_shape(entity, bad.as_ptr(), bad.len()) };
        assert_eq!(bad_status, StatusCode::InvalidArgument);
        assert_eq!(
            acacia_light2d_last_error(),
            acacia_light2d::Light2DError::ShapeOutOfRange as u8
        );
    })
    .expect("no world is bound");
}

#[test]
fn shadow_caster2d_set_same_shape_does_not_mark_component_changed() {
    let mut world = setup_world();
    let entity = world.spawn();
    let shape = vec![Vector2::ZERO, Vector2::UNIT_X];
    world.add_component(entity, ShadowCaster::default().with_shape(shape).unwrap());
    let mut reader = acacia_ecs::change_detection::ChangeReader::from_cursor(world.change_cursor());
    enter_world(&mut world, |scope| {
        let same = [FfiVec2 { x: 0.0, y: 0.0 }, FfiVec2 { x: 1.0, y: 0.0 }];
        assert_eq!(
            // SAFETY: `same` holds `same.len()` readable vertices.
            unsafe { acacia_shadow_caster_set_shape(entity.into(), same.as_ptr(), same.len()) },
            StatusCode::Ok
        );
        scope.with_mut(|world| {
            use acacia_core::Entity;
            use acacia_ecs::query::filter::Changed;
            use acacia_ecs::query::policy::Active;
            let mut changed = 0;
            world.query_each_tracked::<Entity, Active, Changed<ShadowCaster>>(&mut reader, |_| changed += 1);
            assert_eq!(changed, 0, "setting the same shape must not mark changed");
        });
    })
    .expect("no world is bound");
}

#[test]
fn shadow_caster2d_clear() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        scope.with_mut(|world| {
            world.add_component(
                acacia_core::Entity::from(entity),
                ShadowCaster::default()
                    .with_shape(vec![Vector2::ZERO, Vector2::ONE])
                    .unwrap(),
            );
        });

        let status = acacia_shadow_caster_clear(entity);
        assert_eq!(status, StatusCode::Ok);

        let mut total = 99usize;
        // SAFETY: a null buffer is a size query; nothing is written to it.
        let get_status =
            unsafe { acacia_shadow_caster_get_shape(entity, std::ptr::null_mut(), 0, Out::from(&mut total)) };
        assert_eq!(get_status, StatusCode::Ok);
        assert_eq!(total, 0);
    })
    .expect("no world is bound");
}

#[test]
fn shadow_caster2d_get_query_only_cap_zero() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        scope.with_mut(|world| {
            world.add_component(
                acacia_core::Entity::from(entity),
                ShadowCaster::default().with_shape(vec![Vector2::ZERO; 5]).unwrap(),
            );
        });

        let mut total = 0usize;
        // SAFETY: a null buffer is a size query; nothing is written to it.
        let get_status =
            unsafe { acacia_shadow_caster_get_shape(entity, std::ptr::null_mut(), 0, Out::from(&mut total)) };
        assert_eq!(get_status, StatusCode::Ok);
        assert_eq!(total, 5);
    })
    .expect("no world is bound");
}
