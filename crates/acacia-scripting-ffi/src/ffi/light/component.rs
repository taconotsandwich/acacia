use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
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

fn require_spot_angle(value: f32, name: &str) -> Result<(), StatusCode> {
    if !value.is_finite() || !(0.0..=std::f32::consts::PI).contains(&value) {
        return invalid_light(&format!(
            "{name} must be finite and between 0 and PI radians"
        ));
    }
    Ok(())
}

pub(crate) fn validate_light(data: &FfiLight) -> Result<(), StatusCode> {
    match data.light_type {
        FfiLightType::DIRECTIONAL
        | FfiLightType::POINT
        | FfiLightType::SPOT
        | FfiLightType::RECT
        | FfiLightType::DISC => {}
        _ => return invalid_light("invalid LightType"),
    }

    require_unit(data.color_r, "light color red")?;
    require_unit(data.color_g, "light color green")?;
    require_unit(data.color_b, "light color blue")?;
    require_non_negative(data.intensity, "light intensity")?;
    if data.casts_shadows > 1 || data.contact_shadows > 1 {
        return invalid_light("light shadow flags must be 0 or 1");
    }
    if data.shadow_resolution == 0 {
        return invalid_light("light shadow resolution must be greater than zero");
    }
    if data.light_type == FfiLightType::DIRECTIONAL {
        if !matches!(
            data.atmosphere_light,
            acacia_scripting_core::FfiAtmosphereLight::NONE
                | acacia_scripting_core::FfiAtmosphereLight::PRIMARY
                | acacia_scripting_core::FfiAtmosphereLight::SECONDARY
        ) {
            return invalid_light("invalid atmosphere light role");
        }
        require_non_negative(data.angular_diameter, "light angular diameter")?;
        if data.angular_diameter > 180.0 {
            return invalid_light("light angular diameter must not exceed 180 degrees");
        }
    } else {
        require_non_negative(data.source_radius, "light source radius")?;
    }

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

    if data.light_type == FfiLightType::RECT {
        require_positive(data.size_x, "rect light width")?;
        require_positive(data.size_y, "rect light height")?;
    }
    if data.light_type == FfiLightType::DISC {
        require_positive(data.radius, "disc light radius")?;
    }

    Ok(())
}

/// Try to read whichever light component the entity has into an FfiLight.
fn read_light(world: &acacia_ecs::World, entity: acacia_core::Entity) -> Option<FfiLight> {
    if let Some(dl) = world.get_component::<acacia_light3d::DirectionalLight3D>(entity) {
        return Some(FfiLight {
            light_type: FfiLightType::DIRECTIONAL,
            color_r: dl.color.x,
            color_g: dl.color.y,
            color_b: dl.color.z,
            intensity: dl.intensity,
            range: 0.0,
            inner_angle: 0.0,
            outer_angle: 0.0,
            casts_shadows: u8::from(dl.casts_shadows),
            contact_shadows: u8::from(dl.contact_shadows),
            angular_diameter: dl.angular_diameter,
            source_radius: 0.0,
            shadow_resolution: dl.shadow_resolution,
            size_x: 0.0,
            size_y: 0.0,
            radius: 0.0,
            luminance: 0.0,
            atmosphere_light: match dl.atmosphere_light {
                acacia_light3d::AtmosphereLight::None => {
                    acacia_scripting_core::FfiAtmosphereLight::NONE
                }
                acacia_light3d::AtmosphereLight::Primary => {
                    acacia_scripting_core::FfiAtmosphereLight::PRIMARY
                }
                acacia_light3d::AtmosphereLight::Secondary => {
                    acacia_scripting_core::FfiAtmosphereLight::SECONDARY
                }
            },
        });
    }
    if let Some(pl) = world.get_component::<acacia_light3d::PointLight3D>(entity) {
        return Some(FfiLight {
            light_type: FfiLightType::POINT,
            color_r: pl.color.x,
            color_g: pl.color.y,
            color_b: pl.color.z,
            intensity: pl.intensity,
            range: pl.range,
            inner_angle: 0.0,
            outer_angle: 0.0,
            casts_shadows: u8::from(pl.casts_shadows),
            contact_shadows: u8::from(pl.contact_shadows),
            angular_diameter: 0.0,
            source_radius: pl.source_radius,
            shadow_resolution: pl.shadow_resolution,
            size_x: 0.0,
            size_y: 0.0,
            radius: 0.0,
            luminance: 0.0,
            atmosphere_light: acacia_scripting_core::FfiAtmosphereLight::NONE,
        });
    }
    if let Some(sl) = world.get_component::<acacia_light3d::SpotLight3D>(entity) {
        return Some(FfiLight {
            light_type: FfiLightType::SPOT,
            color_r: sl.color.x,
            color_g: sl.color.y,
            color_b: sl.color.z,
            intensity: sl.intensity,
            range: sl.range,
            inner_angle: sl.inner_angle,
            outer_angle: sl.outer_angle,
            casts_shadows: u8::from(sl.casts_shadows),
            contact_shadows: u8::from(sl.contact_shadows),
            angular_diameter: 0.0,
            source_radius: sl.source_radius,
            shadow_resolution: sl.shadow_resolution,
            size_x: 0.0,
            size_y: 0.0,
            radius: 0.0,
            luminance: 0.0,
            atmosphere_light: acacia_scripting_core::FfiAtmosphereLight::NONE,
        });
    }
    if let Some(light) = world.get_component::<acacia_light3d::RectLight>(entity) {
        return Some(FfiLight {
            light_type: FfiLightType::RECT,
            color_r: light.color.x,
            color_g: light.color.y,
            color_b: light.color.z,
            intensity: light.intensity,
            range: light.range(),
            inner_angle: 0.0,
            outer_angle: 0.0,
            casts_shadows: u8::from(light.casts_shadows),
            contact_shadows: u8::from(light.contact_shadows),
            angular_diameter: 0.0,
            source_radius: 0.0,
            shadow_resolution: light.shadow_resolution,
            size_x: light.size.x,
            size_y: light.size.y,
            radius: 0.0,
            luminance: light.luminance(),
            atmosphere_light: acacia_scripting_core::FfiAtmosphereLight::NONE,
        });
    }
    if let Some(light) = world.get_component::<acacia_light3d::DiscLight>(entity) {
        return Some(FfiLight {
            light_type: FfiLightType::DISC,
            color_r: light.color.x,
            color_g: light.color.y,
            color_b: light.color.z,
            intensity: light.intensity,
            range: light.range(),
            inner_angle: 0.0,
            outer_angle: 0.0,
            casts_shadows: u8::from(light.casts_shadows),
            contact_shadows: u8::from(light.contact_shadows),
            angular_diameter: 0.0,
            source_radius: 0.0,
            shadow_resolution: light.shadow_resolution,
            size_x: 0.0,
            size_y: 0.0,
            radius: light.radius,
            luminance: light.luminance(),
            atmosphere_light: acacia_scripting_core::FfiAtmosphereLight::NONE,
        });
    }
    None
}

fn rect_light(data: &FfiLight) -> acacia_light3d::RectLight {
    acacia_light3d::RectLight {
        color: glam::Vec3::new(data.color_r, data.color_g, data.color_b),
        intensity: data.intensity,
        size: glam::Vec2::new(data.size_x, data.size_y),
        casts_shadows: data.casts_shadows != 0,
        contact_shadows: data.contact_shadows != 0,
        shadow_resolution: data.shadow_resolution,
    }
}

fn disc_light(data: &FfiLight) -> acacia_light3d::DiscLight {
    acacia_light3d::DiscLight {
        color: glam::Vec3::new(data.color_r, data.color_g, data.color_b),
        intensity: data.intensity,
        radius: data.radius,
        casts_shadows: data.casts_shadows != 0,
        contact_shadows: data.contact_shadows != 0,
        shadow_resolution: data.shadow_resolution,
    }
}

/// Write an FfiLight back to the appropriate ECS component based on light_type.
pub(crate) fn write_light(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    data: &FfiLight,
) {
    let color = glam::Vec3::new(data.color_r, data.color_g, data.color_b);

    if data.light_type == FfiLightType::DIRECTIONAL {
        world.add_component(
            entity,
            acacia_light3d::DirectionalLight3D {
                atmosphere_light: match data.atmosphere_light {
                    acacia_scripting_core::FfiAtmosphereLight::PRIMARY => {
                        acacia_light3d::AtmosphereLight::Primary
                    }
                    acacia_scripting_core::FfiAtmosphereLight::SECONDARY => {
                        acacia_light3d::AtmosphereLight::Secondary
                    }
                    _ => acacia_light3d::AtmosphereLight::None,
                },
                color,
                intensity: data.intensity,
                casts_shadows: data.casts_shadows != 0,
                contact_shadows: data.contact_shadows != 0,
                angular_diameter: data.angular_diameter,
                shadow_resolution: data.shadow_resolution,
            },
        );
    } else if data.light_type == FfiLightType::POINT {
        world.add_component(
            entity,
            acacia_light3d::PointLight3D {
                color,
                intensity: data.intensity,
                range: data.range,
                casts_shadows: data.casts_shadows != 0,
                contact_shadows: data.contact_shadows != 0,
                source_radius: data.source_radius,
                shadow_resolution: data.shadow_resolution,
            },
        );
    } else if data.light_type == FfiLightType::SPOT {
        world.add_component(
            entity,
            acacia_light3d::SpotLight3D {
                color,
                intensity: data.intensity,
                range: data.range,
                inner_angle: data.inner_angle,
                outer_angle: data.outer_angle,
                casts_shadows: data.casts_shadows != 0,
                contact_shadows: data.contact_shadows != 0,
                source_radius: data.source_radius,
                shadow_resolution: data.shadow_resolution,
            },
        );
    } else if data.light_type == FfiLightType::RECT {
        world.add_component(entity, rect_light(data));
    } else if data.light_type == FfiLightType::DISC {
        world.add_component(entity, disc_light(data));
    }
}

/// # Safety
///
/// `out` must point to a valid, writable `FfiLight`. Must not be null.
#[unsafe(no_mangle)]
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
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_light_set(entity: FfiEntity, data: *const FfiLight) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let mut ffi_light = unsafe { *data };
    if let Err(status) = validate_light(&ffi_light) {
        return status;
    }
    match ffi_light.light_type {
        FfiLightType::RECT => {
            let light = rect_light(&ffi_light);
            ffi_light.luminance = light.luminance();
            ffi_light.range = light.range();
        }
        FfiLightType::DISC => {
            let light = disc_light(&ffi_light);
            ffi_light.luminance = light.luminance();
            ffi_light.range = light.range();
        }
        _ => ffi_light.luminance = 0.0,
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
