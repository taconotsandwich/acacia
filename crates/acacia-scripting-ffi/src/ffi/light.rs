use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::{FfiLight, FfiLightType, StatusCode};

fn invalid_light<T>(message: &str) -> Result<T, StatusCode> {
    set_last_error(message);
    Err(StatusCode::InvalidArgument)
}

fn require_unit(value: f32, name: &str) -> Result<(), StatusCode> {
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return invalid_light(&format!("{name} must be finite and in [0, 1]"));
    }
    Ok(())
}

fn require_non_negative(value: f32, name: &str) -> Result<(), StatusCode> {
    if !value.is_finite() || value < 0.0 {
        return invalid_light(&format!("{name} must be finite and non-negative"));
    }
    Ok(())
}

fn require_positive(value: f32, name: &str) -> Result<(), StatusCode> {
    if !value.is_finite() || value <= 0.0 {
        return invalid_light(&format!("{name} must be finite and greater than zero"));
    }
    Ok(())
}

fn require_bool_byte(value: u8, name: &str) -> Result<(), StatusCode> {
    if value <= 1 {
        Ok(())
    } else {
        invalid_light(&format!("{name} must be 0 or 1"))
    }
}

fn require_spot_angle(value: f32, name: &str) -> Result<(), StatusCode> {
    if !value.is_finite() || value < 0.0 || value > std::f32::consts::PI {
        return invalid_light(&format!(
            "{name} must be finite and between 0 and PI radians"
        ));
    }
    Ok(())
}

pub(crate) fn validate_light(data: &FfiLight) -> Result<(), StatusCode> {
    match data.light_type {
        FfiLightType::DIRECTIONAL | FfiLightType::POINT | FfiLightType::SPOT => {}
        _ => return invalid_light("invalid LightType"),
    }

    require_unit(data.color_r, "light color red")?;
    require_unit(data.color_g, "light color green")?;
    require_unit(data.color_b, "light color blue")?;
    require_non_negative(data.intensity, "light intensity")?;
    require_bool_byte(data.enabled, "light enabled")?;

    if data.light_type == FfiLightType::POINT || data.light_type == FfiLightType::SPOT {
        require_positive(data.range, "light range")?;
    }

    if data.light_type == FfiLightType::SPOT {
        require_spot_angle(data.inner_angle, "spot light inner angle")?;
        require_spot_angle(data.outer_angle, "spot light outer angle")?;
        if data.inner_angle > data.outer_angle {
            return invalid_light("spot light inner angle must not exceed outer angle");
        }
    }

    Ok(())
}

/// Try to read whichever light component the entity has into an FfiLight.
fn read_light(world: &acacia_ecs::World, entity: acacia_core::Entity) -> Option<FfiLight> {
    if let Some(dl) = world.get_component::<acacia_render::DirectionalLight>(entity) {
        return Some(FfiLight {
            light_type: FfiLightType::DIRECTIONAL,
            color_r: dl.color.x,
            color_g: dl.color.y,
            color_b: dl.color.z,
            intensity: dl.intensity,
            range: 0.0,
            inner_angle: 0.0,
            outer_angle: 0.0,
            enabled: if dl.enabled { 1 } else { 0 },
        });
    }
    if let Some(pl) = world.get_component::<acacia_render::PointLight>(entity) {
        return Some(FfiLight {
            light_type: FfiLightType::POINT,
            color_r: pl.color.x,
            color_g: pl.color.y,
            color_b: pl.color.z,
            intensity: pl.intensity,
            range: pl.range,
            inner_angle: 0.0,
            outer_angle: 0.0,
            enabled: if pl.enabled { 1 } else { 0 },
        });
    }
    if let Some(sl) = world.get_component::<acacia_render::SpotLight>(entity) {
        return Some(FfiLight {
            light_type: FfiLightType::SPOT,
            color_r: sl.color.x,
            color_g: sl.color.y,
            color_b: sl.color.z,
            intensity: sl.intensity,
            range: sl.range,
            inner_angle: sl.inner_angle,
            outer_angle: sl.outer_angle,
            enabled: if sl.enabled { 1 } else { 0 },
        });
    }
    None
}

/// Write an FfiLight back to the appropriate ECS component based on light_type.
pub(crate) fn write_light(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    data: &FfiLight,
) {
    let color = glam::Vec3::new(data.color_r, data.color_g, data.color_b);
    let enabled = data.enabled != 0;

    if data.light_type == FfiLightType::DIRECTIONAL {
        world.add_component(
            entity,
            acacia_render::DirectionalLight {
                color,
                intensity: data.intensity,
                enabled,
            },
        );
    } else if data.light_type == FfiLightType::POINT {
        world.add_component(
            entity,
            acacia_render::PointLight {
                color,
                intensity: data.intensity,
                range: data.range,
                enabled,
            },
        );
    } else if data.light_type == FfiLightType::SPOT {
        world.add_component(
            entity,
            acacia_render::SpotLight {
                color,
                intensity: data.intensity,
                range: data.range,
                inner_angle: data.inner_angle,
                outer_angle: data.outer_angle,
                enabled,
            },
        );
    }
}

/// # Safety
///
/// `out` must point to a valid, writable `FfiLight`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_light_get(entity: FfiEntity, out: *mut FfiLight) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        // Read-through overlay: during deferred dispatch, return this script's own
        // pending whole-light write so it observes its own writes within the same
        // callback (even before the deferred command is flushed to the world).
        if acacia_scripting_core::script_commands::is_deferred() {
            if let Some(light) = acacia_scripting_core::script_commands::overlay_get_light(e) {
                unsafe { *out = light };
                return StatusCode::Ok;
            }
        }
        match read_light(world, e) {
            Some(light) => {
                unsafe { *out = light };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no Light component");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// # Safety
///
/// `data` must point to a valid, readable `FfiLight`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_light_set(entity: FfiEntity, data: *const FfiLight) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let ffi_light = unsafe { *data };
    if let Err(status) = validate_light(&ffi_light) {
        return status;
    }

    if acacia_scripting_core::script_commands::is_deferred() {
        let e = acacia_core::Entity::from(entity);
        // Read-your-writes: record this script's pending whole-light write so a
        // later getter in the same callback observes it.
        acacia_scripting_core::script_commands::overlay_record_light(e, ffi_light);
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Render3dCommand::SetLight {
                entity: e,
                data: ffi_light,
            },
        );
        return StatusCode::Ok;
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        write_light(world, e, &ffi_light);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[cfg(test)]
mod tests {
    use acacia_ecs::world::World;

    use super::*;
    use acacia_scripting_core::ffi::entity::acacia_entity_create;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<acacia_render::DirectionalLight>("DirectionalLight3D");
        world.register_component::<acacia_render::PointLight>("PointLight3D");
        world.register_component::<acacia_render::SpotLight>("SpotLight3D");
        world
    }

    #[test]
    fn directional_light_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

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
            enabled: 1,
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
            enabled: 0,
        };
        let status = unsafe { acacia_light_get(entity, &mut out as *mut FfiLight) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.light_type, FfiLightType::DIRECTIONAL);
        assert_eq!(out.color_r, 1.0);
        assert_eq!(out.color_g, 0.9);
        assert_eq!(out.color_b, 0.8);
        assert_eq!(out.intensity, 2.5);
        assert_eq!(out.enabled, 1);

        clear_world_ptr();
    }

    #[test]
    fn point_light_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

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
            enabled: 1,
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
            enabled: 0,
        };
        let status = unsafe { acacia_light_get(entity, &mut out as *mut FfiLight) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.light_type, FfiLightType::POINT);
        assert_eq!(out.range, 25.0);

        clear_world_ptr();
    }

    #[test]
    fn spot_light_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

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
            enabled: 1,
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
            enabled: 0,
        };
        let status = unsafe { acacia_light_get(entity, &mut out as *mut FfiLight) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.light_type, FfiLightType::SPOT);
        assert_eq!(out.inner_angle, 0.2);
        assert_eq!(out.outer_angle, 0.5);
        assert_eq!(out.range, 15.0);

        clear_world_ptr();
    }

    #[test]
    fn light_set_rejects_invalid_ffi_values() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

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
            enabled: 1,
        };

        light.light_type = FfiLightType(255);
        assert_eq!(
            unsafe { acacia_light_set(entity, &light as *const FfiLight) },
            StatusCode::InvalidArgument
        );

        light.light_type = FfiLightType::POINT;
        light.enabled = 2;
        assert_eq!(
            unsafe { acacia_light_set(entity, &light as *const FfiLight) },
            StatusCode::InvalidArgument
        );

        light.enabled = 1;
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

        clear_world_ptr();
    }

    #[test]
    fn light_get_no_component() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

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
            enabled: 0,
        };
        let status = unsafe { acacia_light_get(entity, &mut out as *mut FfiLight) };
        assert_eq!(status, StatusCode::ComponentNotFound);

        clear_world_ptr();
    }

    #[test]
    fn light_get_null_ptr() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_light_get(entity, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn light_get_dead_entity() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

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
            enabled: 0,
        };
        let status = unsafe { acacia_light_get(entity, &mut out as *mut FfiLight) };
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn light_get_no_world() {
        clear_world_ptr();
        let mut out = FfiLight {
            light_type: FfiLightType::DIRECTIONAL,
            color_r: 0.0,
            color_g: 0.0,
            color_b: 0.0,
            intensity: 0.0,
            range: 0.0,
            inner_angle: 0.0,
            outer_angle: 0.0,
            enabled: 0,
        };
        let status = unsafe { acacia_light_get(FfiEntity(1), &mut out as *mut FfiLight) };
        assert_eq!(status, StatusCode::InternalError);
    }

    // --- Deferred read-through overlay (read-your-writes) ---

    use acacia_scripting_core::script_commands::{
        begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred,
    };

    fn reset_dispatch_state() {
        clear_world_ptr();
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
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        write_light(
            &mut world,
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
                enabled: 1,
            },
        );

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
            enabled: 1,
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
            enabled: 0,
        };
        let status = unsafe { acacia_light_get(entity, &mut out as *mut FfiLight) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            out.intensity, 9.0,
            "getter must read its own deferred write"
        );
        assert_eq!(out.range, 20.0);

        // Live component is untouched (write was only deferred + overlaid).
        let live = read_light(&world, e).unwrap();
        assert_eq!(live.intensity, 1.0, "live world must not be mutated");

        end_script_overlay();
        exit_deferred();
        let _ = crate::domain_commands::take_domain_commands();
        clear_world_ptr();
    }
}
