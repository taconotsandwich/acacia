use crate::ffi_types::{FfiAtmosphereLight, FfiLight, FfiLightType};
use acacia_ffi_abi::{ArgError, In, Out, required};
use acacia_light3d::engine::{
    Light3DWriteError, ValidatedLight3D, apply_light_3d, check_directional_light_3d, check_disc_light,
    check_point_light_3d, check_rect_light, check_spot_light,
};
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{observed_overlay_value, with_alive_entity, with_alive_entity_mut};
use acacia_scripting_core::{StatusCode, report};
use glam::{Vec2, Vec3};

fn check_ffi_light(data: &FfiLight) -> Result<ValidatedLight3D, Light3DWriteError> {
    if data.casts_shadows > 1 || data.contact_shadows > 1 {
        return Err(Light3DWriteError::InvalidShadowFlags);
    }
    let color = Vec3::new(data.color_r, data.color_g, data.color_b);
    let casts_shadows = data.casts_shadows != 0;
    let contact_shadows = data.contact_shadows != 0;
    match data.light_type {
        FfiLightType::DIRECTIONAL => {
            let atmosphere_light = match data.atmosphere_light {
                FfiAtmosphereLight::NONE => acacia_light3d::AtmosphereLight::None,
                FfiAtmosphereLight::PRIMARY => acacia_light3d::AtmosphereLight::Primary,
                FfiAtmosphereLight::SECONDARY => acacia_light3d::AtmosphereLight::Secondary,
                _ => return Err(Light3DWriteError::InvalidAtmosphereLight),
            };
            check_directional_light_3d(
                atmosphere_light,
                color,
                data.intensity,
                casts_shadows,
                contact_shadows,
                data.angular_diameter,
                data.shadow_resolution,
            )
        }
        FfiLightType::POINT => check_point_light_3d(
            color,
            data.intensity,
            data.range,
            casts_shadows,
            contact_shadows,
            data.source_radius,
            data.shadow_resolution,
        ),
        FfiLightType::SPOT => check_spot_light(
            color,
            data.intensity,
            data.range,
            data.inner_angle,
            data.outer_angle,
            casts_shadows,
            contact_shadows,
            data.source_radius,
            data.shadow_resolution,
        ),
        FfiLightType::RECT => check_rect_light(
            color,
            data.intensity,
            Vec2::new(data.size_x, data.size_y),
            casts_shadows,
            contact_shadows,
            data.source_radius,
            data.shadow_resolution,
        ),
        FfiLightType::DISC => check_disc_light(
            color,
            data.intensity,
            data.radius,
            casts_shadows,
            contact_shadows,
            data.source_radius,
            data.shadow_resolution,
        ),
        _ => Err(Light3DWriteError::InvalidLightType),
    }
}

pub(crate) fn validate_light(data: &FfiLight) -> Result<ValidatedLight3D, StatusCode> {
    check_ffi_light(data).map_err(|err| {
        set_last_error(&err.to_string());
        StatusCode::InvalidArgument
    })
}

/// Try to read whichever light component the entity has into an FfiLight.
fn read_light(world: &acacia_ecs::World, entity: acacia_core::Entity) -> Option<FfiLight> {
    if let Some(dl) = world.get_component::<acacia_light3d::DirectionalLight3D>(entity) {
        let color = dl.color();
        return Some(FfiLight {
            light_type: FfiLightType::DIRECTIONAL,
            color_r: color.x,
            color_g: color.y,
            color_b: color.z,
            intensity: dl.intensity(),
            range: 0.0,
            inner_angle: 0.0,
            outer_angle: 0.0,
            casts_shadows: u8::from(dl.casts_shadows()),
            contact_shadows: u8::from(dl.contact_shadows()),
            angular_diameter: dl.angular_diameter(),
            source_radius: 0.0,
            shadow_resolution: dl.shadow_resolution(),
            size_x: 0.0,
            size_y: 0.0,
            radius: 0.0,
            luminance: 0.0,
            atmosphere_light: match dl.atmosphere_light() {
                acacia_light3d::AtmosphereLight::None => FfiAtmosphereLight::NONE,
                acacia_light3d::AtmosphereLight::Primary => FfiAtmosphereLight::PRIMARY,
                acacia_light3d::AtmosphereLight::Secondary => FfiAtmosphereLight::SECONDARY,
            },
        });
    }
    if let Some(pl) = world.get_component::<acacia_light3d::PointLight3D>(entity) {
        let color = pl.color();
        return Some(FfiLight {
            light_type: FfiLightType::POINT,
            color_r: color.x,
            color_g: color.y,
            color_b: color.z,
            intensity: pl.intensity(),
            range: pl.range(),
            inner_angle: 0.0,
            outer_angle: 0.0,
            casts_shadows: u8::from(pl.casts_shadows()),
            contact_shadows: u8::from(pl.contact_shadows()),
            angular_diameter: 0.0,
            source_radius: pl.source_radius(),
            shadow_resolution: pl.shadow_resolution(),
            size_x: 0.0,
            size_y: 0.0,
            radius: 0.0,
            luminance: 0.0,
            atmosphere_light: FfiAtmosphereLight::NONE,
        });
    }
    if let Some(sl) = world.get_component::<acacia_light3d::SpotLight>(entity) {
        let color = sl.color();
        return Some(FfiLight {
            light_type: FfiLightType::SPOT,
            color_r: color.x,
            color_g: color.y,
            color_b: color.z,
            intensity: sl.intensity(),
            range: sl.range(),
            inner_angle: sl.inner_angle(),
            outer_angle: sl.outer_angle(),
            casts_shadows: u8::from(sl.casts_shadows()),
            contact_shadows: u8::from(sl.contact_shadows()),
            angular_diameter: 0.0,
            source_radius: sl.source_radius(),
            shadow_resolution: sl.shadow_resolution(),
            size_x: 0.0,
            size_y: 0.0,
            radius: 0.0,
            luminance: 0.0,
            atmosphere_light: FfiAtmosphereLight::NONE,
        });
    }
    if let Some(light) = world.get_component::<acacia_light3d::RectLight>(entity) {
        let color = light.color();
        let size = light.size();
        return Some(FfiLight {
            light_type: FfiLightType::RECT,
            color_r: color.x,
            color_g: color.y,
            color_b: color.z,
            intensity: light.intensity(),
            range: light.range(),
            inner_angle: 0.0,
            outer_angle: 0.0,
            casts_shadows: u8::from(light.casts_shadows()),
            contact_shadows: u8::from(light.contact_shadows()),
            angular_diameter: 0.0,
            source_radius: 0.0,
            shadow_resolution: light.shadow_resolution(),
            size_x: size.x,
            size_y: size.y,
            radius: 0.0,
            luminance: light.luminance(),
            atmosphere_light: FfiAtmosphereLight::NONE,
        });
    }
    if let Some(light) = world.get_component::<acacia_light3d::DiscLight>(entity) {
        let color = light.color();
        return Some(FfiLight {
            light_type: FfiLightType::DISC,
            color_r: color.x,
            color_g: color.y,
            color_b: color.z,
            intensity: light.intensity(),
            range: light.range(),
            inner_angle: 0.0,
            outer_angle: 0.0,
            casts_shadows: u8::from(light.casts_shadows()),
            contact_shadows: u8::from(light.contact_shadows()),
            angular_diameter: 0.0,
            source_radius: 0.0,
            shadow_resolution: light.shadow_resolution(),
            size_x: 0.0,
            size_y: 0.0,
            radius: light.radius(),
            luminance: light.luminance(),
            atmosphere_light: FfiAtmosphereLight::NONE,
        });
    }
    None
}

/// Write an FfiLight back to the appropriate ECS component based on light_type.
pub(crate) fn write_light(world: &mut acacia_ecs::World, entity: acacia_core::Entity, data: &FfiLight) {
    if let Ok(validated) = check_ffi_light(data) {
        apply_light_3d(world, entity, validated);
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_light3d_get(entity: FfiEntity, out: Out<'_, FfiLight>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        with_alive_entity(acacia_core::Entity::from(entity), |world, e| {
            // Read-through overlay: during deferred dispatch, return this script's own
            // pending whole-light write so it observes its own writes within the same
            // callback (even before the deferred command is flushed to the world).
            if let Some(light) = observed_overlay_value::<FfiLight>(e, "acacia.light3d") {
                out.write(light);
                return Ok(StatusCode::Ok);
            }
            match read_light(world, e) {
                Some(light) => {
                    out.write(light);
                    Ok(StatusCode::Ok)
                }
                None => {
                    set_last_error("entity has no Light component");
                    Err(StatusCode::ComponentNotFound)
                }
            }
        })
        .unwrap_or_else(|status| status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_light3d_set(entity: FfiEntity, data: In<'_, FfiLight>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let mut ffi_light = match required(data) {
            Ok(data) => *data,
            Err(err) => return report("data", err),
        };
        let validated = match validate_light(&ffi_light) {
            Ok(light) => light,
            Err(status) => return status,
        };
        match &validated {
            ValidatedLight3D::Rect(light) => {
                ffi_light.luminance = light.luminance();
                ffi_light.range = light.range();
            }
            ValidatedLight3D::Disc(light) => {
                ffi_light.luminance = light.luminance();
                ffi_light.range = light.range();
            }
            _ => ffi_light.luminance = 0.0,
        }

        if acacia_scripting_core::script_commands::is_deferred() {
            let e = acacia_core::Entity::from(entity);
            // Read-your-writes: record this script's pending whole-light write so a
            // later getter in the same callback observes it.
            crate::overlays::overlay_record_light(e, ffi_light);
            acacia_scripting_ffi::domain_commands::push_domain_command(crate::commands::Render3dCommand::SetLight {
                entity: e,
                data: ffi_light,
            });
            return StatusCode::Ok;
        }

        with_alive_entity_mut(acacia_core::Entity::from(entity), |world, e| {
            apply_light_3d(world, e, validated);
            Ok(StatusCode::Ok)
        })
        .unwrap_or_else(|status| status)
    })
}
