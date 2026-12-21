use crate::types::FfiLight2D;
use crate::types::FfiLightType2D;
use acacia_ffi_abi::{ArgError, In, Out, required};
use acacia_light2d::engine::{
    Light2DWriteError, ValidatedLight2D, apply_light_2d, check_ambient_light, check_directional_light_2d,
    check_point_light_2d,
};
use acacia_light2d::{AmbientLight, DirectionalLight2D, PointLight2D};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{observed_overlay_value, with_alive_entity, with_alive_entity_mut};
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use glam::{Vec2, Vec3};

fn check_ffi_light2d(data: &FfiLight2D) -> Result<ValidatedLight2D, Light2DWriteError> {
    let color = Vec3::new(data.color_r, data.color_g, data.color_b);
    match data.light_type {
        FfiLightType2D::POINT => check_point_light_2d(color, data.intensity, data.radius, data.falloff),
        FfiLightType2D::DIRECTIONAL => {
            check_directional_light_2d(color, data.intensity, Vec2::new(data.direction_x, data.direction_y))
        }
        FfiLightType2D::AMBIENT => check_ambient_light(color, data.intensity),
        _ => Err(Light2DWriteError::InvalidLightType),
    }
}

pub(crate) fn validate_light2d(data: &FfiLight2D) -> Result<ValidatedLight2D, StatusCode> {
    check_ffi_light2d(data).map_err(|err| {
        set_last_error(&err.to_string());
        StatusCode::InvalidArgument
    })
}

// ---------------------------------------------------------------------------
// Read helpers
// ---------------------------------------------------------------------------

fn read_light2d(world: &acacia_ecs::World, entity: acacia_core::Entity) -> Option<FfiLight2D> {
    if let Some(pl) = world.get_component::<PointLight2D>(entity) {
        let color = pl.color();
        return Some(FfiLight2D {
            light_type: FfiLightType2D::POINT,
            color_r: color.x,
            color_g: color.y,
            color_b: color.z,
            intensity: pl.intensity(),
            radius: pl.radius(),
            falloff: pl.falloff(),
            direction_x: 0.0,
            direction_y: 0.0,
        });
    }
    if let Some(dl) = world.get_component::<DirectionalLight2D>(entity) {
        let color = dl.color();
        let direction = dl.direction();
        return Some(FfiLight2D {
            light_type: FfiLightType2D::DIRECTIONAL,
            color_r: color.x,
            color_g: color.y,
            color_b: color.z,
            intensity: dl.intensity(),
            radius: 0.0,
            falloff: 0.0,
            direction_x: direction.x,
            direction_y: direction.y,
        });
    }
    if let Some(al) = world.get_component::<AmbientLight>(entity) {
        let color = al.color();
        return Some(FfiLight2D {
            light_type: FfiLightType2D::AMBIENT,
            color_r: color.x,
            color_g: color.y,
            color_b: color.z,
            intensity: al.intensity(),
            radius: 0.0,
            falloff: 0.0,
            direction_x: 0.0,
            direction_y: 0.0,
        });
    }
    None
}

// ---------------------------------------------------------------------------
// Write helper
// ---------------------------------------------------------------------------

pub(crate) fn write_light2d(world: &mut acacia_ecs::World, entity: acacia_core::Entity, light: ValidatedLight2D) {
    apply_light_2d(world, entity, light);
}

// ---------------------------------------------------------------------------
// FfiLight2D get / set
// ---------------------------------------------------------------------------

/// Read whichever 2D light component the entity carries into `*out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_light2d_get(entity: FfiEntity, out: Out<'_, FfiLight2D>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        with_alive_entity(acacia_core::Entity::from(entity), |world, e| {
            if let Some(light) = observed_overlay_value::<FfiLight2D>(e, "acacia.light2d") {
                out.write(light);
                return Ok(StatusCode::Ok);
            }
            match read_light2d(world, e) {
                Some(light) => {
                    out.write(light);
                    Ok(StatusCode::Ok)
                }
                None => {
                    set_last_error("entity has no 2D light component");
                    Err(StatusCode::ComponentNotFound)
                }
            }
        })
        .unwrap_or_else(|status| status)
    })
}

/// Write an `FfiLight2D` back to the appropriate ECS component on the entity.
///
/// If the entity is in a deferred-write context the command is buffered and
/// applied at flush time.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_light2d_set(entity: FfiEntity, data: In<'_, FfiLight2D>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let ffi_light = match required(data) {
            Ok(data) => *data,
            Err(err) => return report("data", err),
        };
        let validated = match validate_light2d(&ffi_light) {
            Ok(light) => light,
            Err(status) => return status,
        };

        if acacia_scripting_core::script_commands::is_deferred() {
            let e = acacia_core::Entity::from(entity);
            // Read-your-writes: record this script's pending whole-light write so a
            // later getter in the same callback observes it.
            crate::overlays::overlay_record_light_2d(e, ffi_light);
            acacia_scripting_ffi::domain_commands::push_domain_command(
                crate::commands::Lighting2dCommand::SetLight2D {
                    entity: e,
                    data: ffi_light,
                },
            );
            return StatusCode::Ok;
        }

        with_alive_entity_mut(acacia_core::Entity::from(entity), |world, e| {
            write_light2d(world, e, validated);
            Ok(StatusCode::Ok)
        })
        .unwrap_or_else(|status| status)
    })
}
