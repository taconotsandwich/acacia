use acacia_light2d::{AmbientLight2D, DirectionalLight2D, PointLight2D};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, FfiLight2D, FfiLight2DType, StatusCode};
use glam::Vec2;

fn invalid_light2d<T>(message: &str) -> Result<T, StatusCode> {
    set_last_error(message);
    Err(StatusCode::InvalidArgument)
}

fn require_unit(value: f32, name: &str) -> Result<(), StatusCode> {
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return invalid_light2d(&format!("{name} must be finite and in [0, 1]"));
    }
    Ok(())
}

fn require_non_negative(value: f32, name: &str) -> Result<(), StatusCode> {
    if !value.is_finite() || value < 0.0 {
        return invalid_light2d(&format!("{name} must be finite and non-negative"));
    }
    Ok(())
}

fn require_positive(value: f32, name: &str) -> Result<(), StatusCode> {
    if !value.is_finite() || value <= 0.0 {
        return invalid_light2d(&format!("{name} must be finite and greater than zero"));
    }
    Ok(())
}

fn require_bool_byte(value: u8, name: &str) -> Result<(), StatusCode> {
    if value <= 1 {
        Ok(())
    } else {
        invalid_light2d(&format!("{name} must be 0 or 1"))
    }
}

pub(crate) fn validate_light2d(data: &FfiLight2D) -> Result<(), StatusCode> {
    match data.light_type {
        FfiLight2DType::POINT | FfiLight2DType::DIRECTIONAL | FfiLight2DType::AMBIENT => {}
        _ => return invalid_light2d("invalid Light2DType"),
    }

    require_unit(data.color_r, "2D light color red")?;
    require_unit(data.color_g, "2D light color green")?;
    require_unit(data.color_b, "2D light color blue")?;
    require_non_negative(data.intensity, "2D light intensity")?;
    require_bool_byte(data.enabled, "2D light enabled")?;

    if data.light_type == FfiLight2DType::POINT {
        require_positive(data.radius, "2D point light radius")?;
        require_positive(data.falloff, "2D point light falloff")?;
    }

    if data.light_type == FfiLight2DType::DIRECTIONAL {
        if !data.direction_x.is_finite() || !data.direction_y.is_finite() {
            return invalid_light2d("2D directional light direction must be finite");
        }
        let length_squared =
            data.direction_x * data.direction_x + data.direction_y * data.direction_y;
        if !length_squared.is_finite() || length_squared <= 0.0 {
            return invalid_light2d("2D directional light direction must not be zero");
        }
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Read helpers
// ---------------------------------------------------------------------------

fn read_light2d(world: &acacia_ecs::World, entity: acacia_core::Entity) -> Option<FfiLight2D> {
    if let Some(pl) = world.get_component::<PointLight2D>(entity) {
        return Some(FfiLight2D {
            light_type: FfiLight2DType::POINT,
            color_r: pl.color.x,
            color_g: pl.color.y,
            color_b: pl.color.z,
            intensity: pl.intensity,
            radius: pl.radius,
            falloff: pl.falloff,
            direction_x: 0.0,
            direction_y: 0.0,
            enabled: if pl.enabled { 1 } else { 0 },
        });
    }
    if let Some(dl) = world.get_component::<DirectionalLight2D>(entity) {
        return Some(FfiLight2D {
            light_type: FfiLight2DType::DIRECTIONAL,
            color_r: dl.color.x,
            color_g: dl.color.y,
            color_b: dl.color.z,
            intensity: dl.intensity,
            radius: 0.0,
            falloff: 0.0,
            direction_x: dl.direction.x,
            direction_y: dl.direction.y,
            enabled: if dl.enabled { 1 } else { 0 },
        });
    }
    if let Some(al) = world.get_component::<AmbientLight2D>(entity) {
        return Some(FfiLight2D {
            light_type: FfiLight2DType::AMBIENT,
            color_r: al.color.x,
            color_g: al.color.y,
            color_b: al.color.z,
            intensity: al.intensity,
            radius: 0.0,
            falloff: 0.0,
            direction_x: 0.0,
            direction_y: 0.0,
            enabled: if al.enabled { 1 } else { 0 },
        });
    }
    None
}

// ---------------------------------------------------------------------------
// Write helper
// ---------------------------------------------------------------------------

pub(crate) fn write_light2d(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    data: &FfiLight2D,
) {
    let color = glam::Vec3::new(data.color_r, data.color_g, data.color_b);

    if data.light_type == FfiLight2DType::POINT {
        world.add_component(
            entity,
            PointLight2D {
                enabled: data.enabled != 0,
                color,
                intensity: data.intensity,
                radius: data.radius,
                falloff: data.falloff,
            },
        );
    } else if data.light_type == FfiLight2DType::DIRECTIONAL {
        world.add_component(
            entity,
            DirectionalLight2D {
                enabled: data.enabled != 0,
                color,
                intensity: data.intensity,
                direction: Vec2::new(data.direction_x, data.direction_y),
            },
        );
    } else if data.light_type == FfiLight2DType::AMBIENT {
        world.add_component(
            entity,
            AmbientLight2D {
                enabled: data.enabled != 0,
                color,
                intensity: data.intensity,
            },
        );
    }
}

// ---------------------------------------------------------------------------
// FfiLight2D get / set
// ---------------------------------------------------------------------------

/// Read whichever 2D light component the entity carries into `*out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiLight2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_light2d_get(entity: FfiEntity, out: *mut FfiLight2D) -> StatusCode {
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
            if let Some(light) = acacia_scripting_core::script_commands::overlay_get_light2d(e) {
                unsafe { *out = light };
                return StatusCode::Ok;
            }
        }
        match read_light2d(world, e) {
            Some(light) => {
                unsafe { *out = light };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no 2D light component");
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

/// Write an `FfiLight2D` back to the appropriate ECS component on the entity.
///
/// If the entity is in a deferred-write context the command is buffered and
/// applied at flush time.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiLight2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_light2d_set(
    entity: FfiEntity,
    data: *const FfiLight2D,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let ffi_light = unsafe { *data };
    if let Err(status) = validate_light2d(&ffi_light) {
        return status;
    }

    if acacia_scripting_core::script_commands::is_deferred() {
        let e = acacia_core::Entity::from(entity);
        // Read-your-writes: record this script's pending whole-light write so a
        // later getter in the same callback observes it.
        acacia_scripting_core::script_commands::overlay_record_light2d(e, ffi_light);
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Render2dCommand::SetLight2D {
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
        write_light2d(world, e, &ffi_light);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
