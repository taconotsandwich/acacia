use crate::types::FfiLight2D;
use crate::types::FfiLightType2D;
use acacia_ecs::world::World;
use acacia_light2d::{AmbientLight2D, DirectionalLight2D, PointLight2D, ShadowCaster2D};
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode};
use glam::Vec2;

use super::*;

mod buffers;

fn setup_world() -> World {
    crate::register();
    let mut world = World::new();
    world.register_component::<PointLight2D>("PointLight2D");
    world.register_component::<DirectionalLight2D>("DirectionalLight2D");
    world.register_component::<AmbientLight2D>("AmbientLight2D");
    world.register_component::<ShadowCaster2D>("ShadowCaster2D");
    world
}

fn blank_light2d() -> FfiLight2D {
    FfiLight2D {
        light_type: FfiLightType2D::POINT,
        color_r: 0.0,
        color_g: 0.0,
        color_b: 0.0,
        intensity: 0.0,
        radius: 0.0,
        falloff: 0.0,
        direction_x: 0.0,
        direction_y: 0.0,
    }
}

fn get_light2d(entity: FfiEntity) -> FfiLight2D {
    let mut light = blank_light2d();
    assert_eq!(
        acacia_light2d_get(entity, Out::from(&mut light)),
        StatusCode::Ok
    );
    light
}

// --- PointLight2D ---

#[test]
fn point_light2d_round_trip() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();

        let light = FfiLight2D {
            light_type: FfiLightType2D::POINT,
            color_r: 1.0,
            color_g: 0.5,
            color_b: 0.0,
            intensity: 4.0,
            radius: 10.0,
            falloff: 2.0,
            direction_x: 0.0,
            direction_y: 0.0,
        };
        let status = acacia_light2d_set(entity, Some(&light));
        assert_eq!(status, StatusCode::Ok);

        let out = get_light2d(entity);
        assert_eq!(out.light_type, FfiLightType2D::POINT);
        assert_eq!(out.color_r, 1.0);
        assert_eq!(out.intensity, 4.0);
        assert_eq!(out.radius, 10.0);
        assert_eq!(out.falloff, 2.0);
    })
    .expect("no world is bound");
}

// --- DirectionalLight2D ---

#[test]
fn directional_light2d_round_trip() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();

        let light = FfiLight2D {
            light_type: FfiLightType2D::DIRECTIONAL,
            color_r: 0.9,
            color_g: 0.9,
            color_b: 1.0,
            intensity: 2.0,
            radius: 0.0,
            falloff: 0.0,
            direction_x: 0.0,
            direction_y: -1.0,
        };
        let status = acacia_light2d_set(entity, Some(&light));
        assert_eq!(status, StatusCode::Ok);

        let out = get_light2d(entity);
        assert_eq!(out.light_type, FfiLightType2D::DIRECTIONAL);
        assert_eq!(out.direction_x, 0.0);
        assert_eq!(out.direction_y, -1.0);
        assert_eq!(out.intensity, 2.0);
    })
    .expect("no world is bound");
}

// --- AmbientLight2D ---

#[test]
fn ambient_light2d_round_trip() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();

        let light = FfiLight2D {
            light_type: FfiLightType2D::AMBIENT,
            color_r: 0.1,
            color_g: 0.1,
            color_b: 0.15,
            intensity: 0.3,
            radius: 0.0,
            falloff: 0.0,
            direction_x: 0.0,
            direction_y: 0.0,
        };
        let status = acacia_light2d_set(entity, Some(&light));
        assert_eq!(status, StatusCode::Ok);

        let out = get_light2d(entity);
        assert_eq!(out.light_type, FfiLightType2D::AMBIENT);
        assert_eq!(out.color_b, 0.15);
        assert_eq!(out.intensity, 0.3);
    })
    .expect("no world is bound");
}

#[test]
fn light2d_set_rejects_invalid_ffi_values() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let mut light = FfiLight2D {
            light_type: FfiLightType2D::POINT,
            color_r: 1.0,
            color_g: 0.5,
            color_b: 0.0,
            intensity: 4.0,
            radius: 10.0,
            falloff: 2.0,
            direction_x: 0.0,
            direction_y: 0.0,
        };

        light.light_type = FfiLightType2D(255);
        assert_eq!(
            acacia_light2d_set(entity, Some(&light)),
            StatusCode::InvalidArgument
        );

        light.light_type = FfiLightType2D::POINT;
        light.color_g = 2.0;
        assert_eq!(
            acacia_light2d_set(entity, Some(&light)),
            StatusCode::InvalidArgument
        );

        light.color_g = 0.5;
        light.intensity = -1.0;
        assert_eq!(
            acacia_light2d_set(entity, Some(&light)),
            StatusCode::InvalidArgument
        );

        light.intensity = 4.0;
        light.radius = 0.0;
        assert_eq!(
            acacia_light2d_set(entity, Some(&light)),
            StatusCode::InvalidArgument
        );

        light.radius = 10.0;
        light.falloff = f32::NAN;
        assert_eq!(
            acacia_light2d_set(entity, Some(&light)),
            StatusCode::InvalidArgument
        );

        light.light_type = FfiLightType2D::DIRECTIONAL;
        light.falloff = 2.0;
        light.direction_x = 0.0;
        light.direction_y = 0.0;
        assert_eq!(
            acacia_light2d_set(entity, Some(&light)),
            StatusCode::InvalidArgument
        );

        light.direction_y = f32::INFINITY;
        assert_eq!(
            acacia_light2d_set(entity, Some(&light)),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

#[test]
fn deferred_light2d_write_flushes_through_package_registry() {
    let _ = acacia_scripting_ffi::domain_commands::take_domain_commands();
    acacia_scripting_core::script_commands::end_script_overlay();
    acacia_scripting_core::script_commands::exit_deferred();

    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let entity_id = acacia_core::Entity::from(entity);
        let light = FfiLight2D {
            light_type: FfiLightType2D::POINT,
            color_r: 0.25,
            color_g: 0.5,
            color_b: 0.75,
            intensity: 3.0,
            radius: 4.0,
            falloff: 2.0,
            direction_x: 0.0,
            direction_y: 0.0,
        };

        acacia_scripting_core::script_commands::enter_deferred();
        acacia_scripting_core::script_commands::begin_script_overlay();
        assert_eq!(acacia_light2d_set(entity, Some(&light)), StatusCode::Ok);
        acacia_scripting_core::script_commands::end_script_overlay();
        acacia_scripting_core::script_commands::exit_deferred();

        scope.with_mut(|world| {
            assert!(world.get_component::<PointLight2D>(entity_id).is_none());
            acacia_scripting_ffi::domain_commands::flush_domain_commands(world);
            let applied = world
                .get_component::<PointLight2D>(entity_id)
                .expect("deferred package command must write the light");
            assert_eq!(applied.intensity, light.intensity);
            assert_eq!(applied.radius, light.radius);
        });
    })
    .expect("no world is bound");
}

// --- Error paths ---

#[test]
fn light2d_get_null_ptr() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = acacia_light2d_get(entity, Out::null());
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn light2d_get_dead_entity() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let status = acacia_light2d_get(entity, Out::from(&mut blank_light2d()));
        assert_eq!(status, StatusCode::EntityDead);
    })
    .expect("no world is bound");
}

#[test]
fn light2d_get_no_component() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = acacia_light2d_get(entity, Out::from(&mut blank_light2d()));
        assert_eq!(status, StatusCode::ComponentNotFound);
    })
    .expect("no world is bound");
}

#[test]
fn light2d_get_no_world() {
    crate::register();
    let status = acacia_light2d_get(FfiEntity(1), Out::from(&mut blank_light2d()));
    assert_eq!(status, StatusCode::InternalError);
}

// --- ShadowCaster2D ---

#[test]
fn shadow_caster2d_round_trip() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        scope.with_mut(|world| {
            world.add_component(
                acacia_core::Entity::from(entity),
                ShadowCaster2D { shape: Vec::new() },
            );
        });

        let verts = [
            FfiVec2 { x: 0.0, y: 0.0 },
            FfiVec2 { x: 1.0, y: 0.0 },
            FfiVec2 { x: 0.5, y: 1.0 },
        ];
        // SAFETY: `verts` holds `verts.len()` readable vertices.
        let status = unsafe { acacia_shadow_caster2d_set(entity, verts.as_ptr(), verts.len()) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = [FfiVec2 { x: 0.0, y: 0.0 }; 8];
        // SAFETY: `out` holds `out.len()` writable vertices.
        let count = unsafe { acacia_shadow_caster2d_get(entity, out.as_mut_ptr(), out.len()) };
        assert_eq!(count, 3);
        assert_eq!(out[0].x, 0.0);
        assert_eq!(out[1].x, 1.0);
        assert_eq!(out[2].x, 0.5);
        assert_eq!(out[2].y, 1.0);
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
                ShadowCaster2D {
                    shape: vec![Vec2::ZERO, Vec2::ONE],
                },
            );
        });

        let status = acacia_shadow_caster2d_clear(entity);
        assert_eq!(status, StatusCode::Ok);

        // SAFETY: a null buffer is a size query; nothing is written.
        let count = unsafe { acacia_shadow_caster2d_get(entity, std::ptr::null_mut(), 0) };
        assert_eq!(count, 0);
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
                ShadowCaster2D {
                    shape: vec![Vec2::ZERO; 5],
                },
            );
        });

        // SAFETY: a null buffer is a size query; nothing is written.
        let count = unsafe { acacia_shadow_caster2d_get(entity, std::ptr::null_mut(), 0) };
        assert_eq!(count, 5);
    })
    .expect("no world is bound");
}
