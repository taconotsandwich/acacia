use acacia_ecs::world::World;

use super::*;
mod area;
mod atmosphere;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiEntity, FfiLight, FfiLightType, StatusCode};

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<acacia_light3d::DirectionalLight3D>("DirectionalLight3D");
    world.register_component::<acacia_light3d::PointLight3D>("PointLight3D");
    world.register_component::<acacia_light3d::SpotLight3D>("SpotLight3D");
    world
}

#[test]
fn directional_light_round_trip() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();

        let light = FfiLight {
            light_type: FfiLightType::DIRECTIONAL,
            color_r: 1.0,
            color_g: 0.9,
            color_b: 0.8,
            intensity: 2.5,
            range: 0.0,
            inner_angle: 0.0,
            outer_angle: 0.0,
            casts_shadows: 0,
            contact_shadows: 1,
            angular_diameter: 0.53,
            source_radius: 0.0,
            shadow_resolution: 512,
            size_x: 0.0,
            size_y: 0.0,
            radius: 0.0,
            luminance: 0.0,
            atmosphere_light: acacia_scripting_core::FfiAtmosphereLight::NONE,
        };

        let status = unsafe { acacia_light_set(entity, &light as *const FfiLight) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = FfiLight {
            light_type: FfiLightType::DIRECTIONAL,
            color_r: 0.0,
            color_g: 0.0,
            color_b: 0.0,
            intensity: 0.0,
            range: 0.0,
            inner_angle: 0.0,
            outer_angle: 0.0,
            casts_shadows: 1,
            contact_shadows: 0,
            angular_diameter: 0.53,
            source_radius: 0.0,
            shadow_resolution: 1024,
            size_x: 0.0,
            size_y: 0.0,
            radius: 0.0,
            luminance: 0.0,
            atmosphere_light: acacia_scripting_core::FfiAtmosphereLight::NONE,
        };
        let status = unsafe { acacia_light_get(entity, &mut out as *mut FfiLight) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.light_type, FfiLightType::DIRECTIONAL);
        assert_eq!(out.color_r, 1.0);
        assert_eq!(out.color_g, 0.9);
        assert_eq!(out.color_b, 0.8);
        assert_eq!(out.intensity, 2.5);
        assert_eq!(out.casts_shadows, light.casts_shadows);
        assert_eq!(out.contact_shadows, light.contact_shadows);
        assert_eq!(out.angular_diameter, light.angular_diameter);
        assert_eq!(out.shadow_resolution, light.shadow_resolution);
    })
    .expect("no world is bound");
}

#[test]
fn point_light_round_trip() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();

        let light = FfiLight {
            light_type: FfiLightType::POINT,
            color_r: 1.0,
            color_g: 0.5,
            color_b: 0.0,
            intensity: 800.0,
            range: 25.0,
            inner_angle: 0.0,
            outer_angle: 0.0,
            casts_shadows: 0,
            contact_shadows: 1,
            angular_diameter: 0.53,
            source_radius: 0.15,
            shadow_resolution: 256,
            size_x: 0.0,
            size_y: 0.0,
            radius: 0.0,
            luminance: 0.0,
            atmosphere_light: acacia_scripting_core::FfiAtmosphereLight::NONE,
        };

        let status = unsafe { acacia_light_set(entity, &light as *const FfiLight) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = FfiLight {
            light_type: FfiLightType::DIRECTIONAL,
            color_r: 0.0,
            color_g: 0.0,
            color_b: 0.0,
            intensity: 0.0,
            range: 0.0,
            inner_angle: 0.0,
            outer_angle: 0.0,
            casts_shadows: 1,
            contact_shadows: 0,
            angular_diameter: 0.53,
            source_radius: 0.0,
            shadow_resolution: 1024,
            size_x: 0.0,
            size_y: 0.0,
            radius: 0.0,
            luminance: 0.0,
            atmosphere_light: acacia_scripting_core::FfiAtmosphereLight::NONE,
        };
        let status = unsafe { acacia_light_get(entity, &mut out as *mut FfiLight) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.light_type, FfiLightType::POINT);
        assert_eq!(out.range, 25.0);
        assert_eq!(out.casts_shadows, light.casts_shadows);
        assert_eq!(out.contact_shadows, light.contact_shadows);
        assert_eq!(out.source_radius, light.source_radius);
        assert_eq!(out.shadow_resolution, light.shadow_resolution);
    })
    .expect("no world is bound");
}

#[test]
fn spot_light_round_trip() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();

        let light = FfiLight {
            light_type: FfiLightType::SPOT,
            color_r: 0.8,
            color_g: 0.8,
            color_b: 1.0,
            intensity: 400.0,
            range: 15.0,
            inner_angle: 0.2,
            outer_angle: 0.5,
            casts_shadows: 0,
            contact_shadows: 1,
            angular_diameter: 0.53,
            source_radius: 0.25,
            shadow_resolution: 512,
            size_x: 0.0,
            size_y: 0.0,
            radius: 0.0,
            luminance: 0.0,
            atmosphere_light: acacia_scripting_core::FfiAtmosphereLight::NONE,
        };

        let status = unsafe { acacia_light_set(entity, &light as *const FfiLight) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = FfiLight {
            light_type: FfiLightType::DIRECTIONAL,
            color_r: 0.0,
            color_g: 0.0,
            color_b: 0.0,
            intensity: 0.0,
            range: 0.0,
            inner_angle: 0.0,
            outer_angle: 0.0,
            casts_shadows: 1,
            contact_shadows: 0,
            angular_diameter: 0.53,
            source_radius: 0.0,
            shadow_resolution: 1024,
            size_x: 0.0,
            size_y: 0.0,
            radius: 0.0,
            luminance: 0.0,
            atmosphere_light: acacia_scripting_core::FfiAtmosphereLight::NONE,
        };
        let status = unsafe { acacia_light_get(entity, &mut out as *mut FfiLight) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.light_type, FfiLightType::SPOT);
        assert_eq!(out.inner_angle, 0.2);
        assert_eq!(out.outer_angle, 0.5);
        assert_eq!(out.range, 15.0);
        assert_eq!(out.casts_shadows, light.casts_shadows);
        assert_eq!(out.contact_shadows, light.contact_shadows);
        assert_eq!(out.source_radius, light.source_radius);
        assert_eq!(out.shadow_resolution, light.shadow_resolution);
    })
    .expect("no world is bound");
}

#[test]
fn light_set_rejects_invalid_ffi_values() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let mut light = FfiLight {
            light_type: FfiLightType::POINT,
            color_r: 1.0,
            color_g: 0.5,
            color_b: 0.0,
            intensity: 800.0,
            range: 25.0,
            inner_angle: 0.0,
            outer_angle: 0.0,
            casts_shadows: 1,
            contact_shadows: 0,
            angular_diameter: 0.53,
            source_radius: 0.0,
            shadow_resolution: 1024,
            size_x: 0.0,
            size_y: 0.0,
            radius: 0.0,
            luminance: 0.0,
            atmosphere_light: acacia_scripting_core::FfiAtmosphereLight::NONE,
        };

        light.light_type = FfiLightType(255);
        assert_eq!(
            unsafe { acacia_light_set(entity, &light as *const FfiLight) },
            StatusCode::InvalidArgument
        );

        light.light_type = FfiLightType::POINT;
        light.color_r = f32::NAN;
        assert_eq!(
            unsafe { acacia_light_set(entity, &light as *const FfiLight) },
            StatusCode::InvalidArgument
        );

        light.color_r = 1.0;
        light.intensity = -1.0;
        assert_eq!(
            unsafe { acacia_light_set(entity, &light as *const FfiLight) },
            StatusCode::InvalidArgument
        );

        light.intensity = 800.0;
        light.range = 0.0;
        assert_eq!(
            unsafe { acacia_light_set(entity, &light as *const FfiLight) },
            StatusCode::InvalidArgument
        );

        light.light_type = FfiLightType::SPOT;
        light.range = 25.0;
        light.inner_angle = 0.8;
        light.outer_angle = 0.5;
        assert_eq!(
            unsafe { acacia_light_set(entity, &light as *const FfiLight) },
            StatusCode::InvalidArgument
        );

        light.inner_angle = 0.2;
        light.outer_angle = std::f32::consts::PI + 0.1;
        assert_eq!(
            unsafe { acacia_light_set(entity, &light as *const FfiLight) },
            StatusCode::InvalidArgument
        );

        light.outer_angle = 0.5;
        for invalid in [
            FfiLight {
                casts_shadows: 2,
                ..light
            },
            FfiLight {
                contact_shadows: 2,
                ..light
            },
            FfiLight {
                source_radius: -0.1,
                ..light
            },
            FfiLight {
                source_radius: f32::NAN,
                ..light
            },
            FfiLight {
                shadow_resolution: 0,
                ..light
            },
            FfiLight {
                light_type: FfiLightType::DIRECTIONAL,
                angular_diameter: 181.0,
                ..light
            },
            FfiLight {
                light_type: FfiLightType::DIRECTIONAL,
                angular_diameter: f32::NAN,
                ..light
            },
        ] {
            assert_eq!(
                unsafe { acacia_light_set(entity, &invalid) },
                StatusCode::InvalidArgument
            );
        }
    })
    .expect("no world is bound");
}

#[test]
fn light_get_no_component() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let mut out = FfiLight {
            light_type: FfiLightType::DIRECTIONAL,
            color_r: 0.0,
            color_g: 0.0,
            color_b: 0.0,
            intensity: 0.0,
            range: 0.0,
            inner_angle: 0.0,
            outer_angle: 0.0,
            casts_shadows: 1,
            contact_shadows: 0,
            angular_diameter: 0.53,
            source_radius: 0.0,
            shadow_resolution: 1024,
            size_x: 0.0,
            size_y: 0.0,
            radius: 0.0,
            luminance: 0.0,
            atmosphere_light: acacia_scripting_core::FfiAtmosphereLight::NONE,
        };
        let status = unsafe { acacia_light_get(entity, &mut out as *mut FfiLight) };
        assert_eq!(status, StatusCode::ComponentNotFound);
    })
    .expect("no world is bound");
}

#[test]
fn light_get_null_ptr() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = unsafe { acacia_light_get(entity, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn light_get_dead_entity() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let mut out = FfiLight {
            light_type: FfiLightType::DIRECTIONAL,
            color_r: 0.0,
            color_g: 0.0,
            color_b: 0.0,
            intensity: 0.0,
            range: 0.0,
            inner_angle: 0.0,
            outer_angle: 0.0,
            casts_shadows: 1,
            contact_shadows: 0,
            angular_diameter: 0.53,
            source_radius: 0.0,
            shadow_resolution: 1024,
            size_x: 0.0,
            size_y: 0.0,
            radius: 0.0,
            luminance: 0.0,
            atmosphere_light: acacia_scripting_core::FfiAtmosphereLight::NONE,
        };
        let status = unsafe { acacia_light_get(entity, &mut out as *mut FfiLight) };
        assert_eq!(status, StatusCode::EntityDead);
    })
    .expect("no world is bound");
}

#[test]
fn light_get_no_world() {
    let mut out = FfiLight {
        light_type: FfiLightType::DIRECTIONAL,
        color_r: 0.0,
        color_g: 0.0,
        color_b: 0.0,
        intensity: 0.0,
        range: 0.0,
        inner_angle: 0.0,
        outer_angle: 0.0,
        casts_shadows: 1,
        contact_shadows: 0,
        angular_diameter: 0.53,
        source_radius: 0.0,
        shadow_resolution: 1024,
        size_x: 0.0,
        size_y: 0.0,
        radius: 0.0,
        luminance: 0.0,
        atmosphere_light: acacia_scripting_core::FfiAtmosphereLight::NONE,
    };
    let status = unsafe { acacia_light_get(FfiEntity(1), &mut out as *mut FfiLight) };
    assert_eq!(status, StatusCode::InternalError);
}

// --- Deferred read-through overlay (read-your-writes) ---

use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred,
};

fn reset_dispatch_state() {
    exit_deferred();
    end_script_overlay();
    let _ = crate::domain_commands::take_domain_commands();
}

/// Read-your-writes: in deferred mode, `acacia_light_set` then
/// `acacia_light_get` returns the freshly written value within the same
/// overlay scope, while the live world stays untouched.
#[test]
fn deferred_light_read_your_writes() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        scope.with_mut(|world| {
            write_light(
                world,
                e,
                &FfiLight {
                    light_type: FfiLightType::POINT,
                    color_r: 0.0,
                    color_g: 0.0,
                    color_b: 0.0,
                    intensity: 1.0,
                    range: 5.0,
                    inner_angle: 0.0,
                    outer_angle: 0.0,
                    casts_shadows: 1,
                    contact_shadows: 0,
                    angular_diameter: 0.53,
                    source_radius: 0.0,
                    shadow_resolution: 1024,
                    size_x: 0.0,
                    size_y: 0.0,
                    radius: 0.0,
                    luminance: 0.0,
                    atmosphere_light: acacia_scripting_core::FfiAtmosphereLight::NONE,
                },
            );
        });

        enter_deferred();
        begin_script_overlay();

        let written = FfiLight {
            light_type: FfiLightType::POINT,
            color_r: 1.0,
            color_g: 0.5,
            color_b: 0.25,
            intensity: 9.0,
            range: 20.0,
            inner_angle: 0.0,
            outer_angle: 0.0,
            casts_shadows: 0,
            contact_shadows: 1,
            angular_diameter: 0.53,
            source_radius: 0.3,
            shadow_resolution: 128,
            size_x: 0.0,
            size_y: 0.0,
            radius: 0.0,
            luminance: 0.0,
            atmosphere_light: acacia_scripting_core::FfiAtmosphereLight::NONE,
        };
        let status = unsafe { acacia_light_set(entity, &written as *const FfiLight) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = FfiLight {
            light_type: FfiLightType::DIRECTIONAL,
            color_r: 0.0,
            color_g: 0.0,
            color_b: 0.0,
            intensity: 0.0,
            range: 0.0,
            inner_angle: 0.0,
            outer_angle: 0.0,
            casts_shadows: 1,
            contact_shadows: 0,
            angular_diameter: 0.53,
            source_radius: 0.0,
            shadow_resolution: 1024,
            size_x: 0.0,
            size_y: 0.0,
            radius: 0.0,
            luminance: 0.0,
            atmosphere_light: acacia_scripting_core::FfiAtmosphereLight::NONE,
        };
        let status = unsafe { acacia_light_get(entity, &mut out as *mut FfiLight) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            out.intensity, 9.0,
            "getter must read its own deferred write"
        );
        assert_eq!(out.range, 20.0);
        assert_eq!(out.casts_shadows, written.casts_shadows);
        assert_eq!(out.contact_shadows, written.contact_shadows);
        assert_eq!(out.source_radius, written.source_radius);
        assert_eq!(out.shadow_resolution, written.shadow_resolution);

        // Live component is untouched (write was only deferred + overlaid).
        scope.with_mut(|world| {
            let live = world
                .get_component::<acacia_light3d::PointLight3D>(e)
                .unwrap();
            assert_eq!(live.intensity, 1.0, "live world must not be mutated");
        });

        end_script_overlay();
        exit_deferred();
        let _ = crate::domain_commands::take_domain_commands();
    })
    .expect("no world is bound");
}
