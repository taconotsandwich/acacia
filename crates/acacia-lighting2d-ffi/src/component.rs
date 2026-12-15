use crate::types::FfiLight2D;
use crate::types::FfiLightType2D;
use acacia_light2d::{AmbientLight, DirectionalLight2D, PointLight2D};
use acacia_scripting_core::abi::{ArgError, In, Out, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{observed_overlay_value, with_alive_entity, with_alive_entity_mut};
use acacia_scripting_core::ffi::validation::{require_non_negative, require_positive, require_unit};
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use glam::Vec2;

fn invalid_light2d<T>(message: &str) -> Result<T, StatusCode> {
    set_last_error(message);
    Err(StatusCode::InvalidArgument)
}

pub(crate) fn validate_light2d(data: &FfiLight2D) -> Result<(), StatusCode> {
    match data.light_type {
        FfiLightType2D::POINT | FfiLightType2D::DIRECTIONAL | FfiLightType2D::AMBIENT => {}
        _ => return invalid_light2d("invalid Light2DType"),
    }

    require_unit(data.color_r, "2D light color red")?;
    require_unit(data.color_g, "2D light color green")?;
    require_unit(data.color_b, "2D light color blue")?;
    require_non_negative(data.intensity, "2D light intensity")?;

    if data.light_type == FfiLightType2D::POINT {
        require_positive(data.radius, "2D point light radius")?;
        require_positive(data.falloff, "2D point light falloff")?;
    }

    if data.light_type == FfiLightType2D::DIRECTIONAL {
        if !data.direction_x.is_finite() || !data.direction_y.is_finite() {
            return invalid_light2d("2D directional light direction must be finite");
        }
        let length_squared = data.direction_x * data.direction_x + data.direction_y * data.direction_y;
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
            light_type: FfiLightType2D::POINT,
            color_r: pl.color.x,
            color_g: pl.color.y,
            color_b: pl.color.z,
            intensity: pl.intensity,
            radius: pl.radius,
            falloff: pl.falloff,
            direction_x: 0.0,
            direction_y: 0.0,
        });
    }
    if let Some(dl) = world.get_component::<DirectionalLight2D>(entity) {
        return Some(FfiLight2D {
            light_type: FfiLightType2D::DIRECTIONAL,
            color_r: dl.color.x,
            color_g: dl.color.y,
            color_b: dl.color.z,
            intensity: dl.intensity,
            radius: 0.0,
            falloff: 0.0,
            direction_x: dl.direction.x,
            direction_y: dl.direction.y,
        });
    }
    if let Some(al) = world.get_component::<AmbientLight>(entity) {
        return Some(FfiLight2D {
            light_type: FfiLightType2D::AMBIENT,
            color_r: al.color.x,
            color_g: al.color.y,
            color_b: al.color.z,
            intensity: al.intensity,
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

pub(crate) fn write_light2d(world: &mut acacia_ecs::World, entity: acacia_core::Entity, data: &FfiLight2D) {
    let color = glam::Vec3::new(data.color_r, data.color_g, data.color_b);

    if data.light_type == FfiLightType2D::POINT {
        world.add_component(
            entity,
            PointLight2D {
                color,
                intensity: data.intensity,
                radius: data.radius,
                falloff: data.falloff,
            },
        );
    } else if data.light_type == FfiLightType2D::DIRECTIONAL {
        world.add_component(
            entity,
            DirectionalLight2D {
                color,
                intensity: data.intensity,
                direction: Vec2::new(data.direction_x, data.direction_y),
            },
        );
    } else if data.light_type == FfiLightType2D::AMBIENT {
        world.add_component(
            entity,
            AmbientLight {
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_light2d_get(entity: FfiEntity, out: Out<'_, FfiLight2D>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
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
    acacia_scripting_core::abi::guard(|| {
        let ffi_light = match required(data) {
            Ok(data) => *data,
            Err(err) => return report("data", err),
        };
        if let Err(status) = validate_light2d(&ffi_light) {
            return status;
        }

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
            write_light2d(world, e, &ffi_light);
            Ok(StatusCode::Ok)
        })
        .unwrap_or_else(|status| status)
    })
}
