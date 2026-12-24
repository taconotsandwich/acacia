use crate::ffi_types::{
    FfiAtmosphereLight, FfiDirectionalLight3D, FfiDiscLight, FfiPointLight3D, FfiRectLight, FfiSpotLight3D,
};
use acacia_ffi_abi::{ArgError, In, Out, required};
use acacia_light3d::engine::{self, Light3DWriteError};
use acacia_light3d::{AtmosphereLight, DirectionalLight3D, DiscLight, PointLight3D, RectLight, SpotLight};
use acacia_scripting_core::checked_write::{read_component, write_component};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use glam::{Vec2, Vec3};

const DIRECTIONAL_OVERLAY: &str = "acacia.light3d.directional";
const DIRECTIONAL_MISSING: &str = "entity has no DirectionalLight3D component";
const POINT_OVERLAY: &str = "acacia.light3d.point";
const POINT_MISSING: &str = "entity has no PointLight3D component";
const SPOT_OVERLAY: &str = "acacia.light3d.spot";
const SPOT_MISSING: &str = "entity has no SpotLight component";
const RECT_OVERLAY: &str = "acacia.light3d.rect";
const RECT_MISSING: &str = "entity has no RectLight component";
const DISC_OVERLAY: &str = "acacia.light3d.disc";
const DISC_MISSING: &str = "entity has no DiscLight component";

fn shadow_flags(casts_shadows: u8, contact_shadows: u8) -> Result<(bool, bool), Light3DWriteError> {
    if casts_shadows > 1 || contact_shadows > 1 {
        return Err(Light3DWriteError::InvalidShadowFlags);
    }
    Ok((casts_shadows != 0, contact_shadows != 0))
}

fn decode_directional(data: &FfiDirectionalLight3D) -> Result<DirectionalLight3D, Light3DWriteError> {
    let (casts_shadows, contact_shadows) = shadow_flags(data.casts_shadows, data.contact_shadows)?;
    let atmosphere_light = match data.atmosphere_light {
        FfiAtmosphereLight::NONE => AtmosphereLight::None,
        FfiAtmosphereLight::PRIMARY => AtmosphereLight::Primary,
        FfiAtmosphereLight::SECONDARY => AtmosphereLight::Secondary,
        _ => return Err(Light3DWriteError::InvalidAtmosphereLight),
    };
    Ok(DirectionalLight3D::default()
        .with_atmosphere_light(atmosphere_light)
        .with_color(Vec3::new(data.color_r, data.color_g, data.color_b))
        .with_intensity(data.intensity)
        .with_casts_shadows(casts_shadows)
        .with_contact_shadows(contact_shadows)
        .with_angular_diameter(data.angular_diameter)
        .with_shadow_resolution(data.shadow_resolution))
}

pub(crate) fn encode_directional(light: &DirectionalLight3D) -> FfiDirectionalLight3D {
    let color = light.color();
    FfiDirectionalLight3D {
        color_r: color.x,
        color_g: color.y,
        color_b: color.z,
        intensity: light.intensity(),
        angular_diameter: light.angular_diameter(),
        shadow_resolution: light.shadow_resolution(),
        casts_shadows: u8::from(light.casts_shadows()),
        contact_shadows: u8::from(light.contact_shadows()),
        atmosphere_light: match light.atmosphere_light() {
            AtmosphereLight::None => FfiAtmosphereLight::NONE,
            AtmosphereLight::Primary => FfiAtmosphereLight::PRIMARY,
            AtmosphereLight::Secondary => FfiAtmosphereLight::SECONDARY,
        },
    }
}

fn decode_point(data: &FfiPointLight3D) -> Result<PointLight3D, Light3DWriteError> {
    let (casts_shadows, contact_shadows) = shadow_flags(data.casts_shadows, data.contact_shadows)?;
    Ok(PointLight3D::default()
        .with_color(Vec3::new(data.color_r, data.color_g, data.color_b))
        .with_intensity(data.intensity)
        .with_range(data.range)
        .with_source_radius(data.source_radius)
        .with_casts_shadows(casts_shadows)
        .with_contact_shadows(contact_shadows)
        .with_shadow_resolution(data.shadow_resolution))
}

pub(crate) fn encode_point(light: &PointLight3D) -> FfiPointLight3D {
    let color = light.color();
    FfiPointLight3D {
        color_r: color.x,
        color_g: color.y,
        color_b: color.z,
        intensity: light.intensity(),
        range: light.range(),
        source_radius: light.source_radius(),
        shadow_resolution: light.shadow_resolution(),
        casts_shadows: u8::from(light.casts_shadows()),
        contact_shadows: u8::from(light.contact_shadows()),
    }
}

fn decode_spot(data: &FfiSpotLight3D) -> Result<SpotLight, Light3DWriteError> {
    let (casts_shadows, contact_shadows) = shadow_flags(data.casts_shadows, data.contact_shadows)?;
    Ok(SpotLight::default()
        .with_color(Vec3::new(data.color_r, data.color_g, data.color_b))
        .with_intensity(data.intensity)
        .with_range(data.range)
        .with_inner_angle(data.inner_angle)
        .with_outer_angle(data.outer_angle)
        .with_source_radius(data.source_radius)
        .with_casts_shadows(casts_shadows)
        .with_contact_shadows(contact_shadows)
        .with_shadow_resolution(data.shadow_resolution))
}

pub(crate) fn encode_spot(light: &SpotLight) -> FfiSpotLight3D {
    let color = light.color();
    FfiSpotLight3D {
        color_r: color.x,
        color_g: color.y,
        color_b: color.z,
        intensity: light.intensity(),
        range: light.range(),
        inner_angle: light.inner_angle(),
        outer_angle: light.outer_angle(),
        source_radius: light.source_radius(),
        shadow_resolution: light.shadow_resolution(),
        casts_shadows: u8::from(light.casts_shadows()),
        contact_shadows: u8::from(light.contact_shadows()),
    }
}

fn decode_rect(data: &FfiRectLight) -> Result<RectLight, Light3DWriteError> {
    let (casts_shadows, contact_shadows) = shadow_flags(data.casts_shadows, data.contact_shadows)?;
    Ok(RectLight::default()
        .with_color(Vec3::new(data.color_r, data.color_g, data.color_b))
        .with_intensity(data.intensity)
        .with_size(Vec2::new(data.size_x, data.size_y))
        .with_casts_shadows(casts_shadows)
        .with_contact_shadows(contact_shadows)
        .with_shadow_resolution(data.shadow_resolution))
}

pub(crate) fn encode_rect(light: &RectLight) -> FfiRectLight {
    let color = light.color();
    let size = light.size();
    FfiRectLight {
        color_r: color.x,
        color_g: color.y,
        color_b: color.z,
        intensity: light.intensity(),
        size_x: size.x,
        size_y: size.y,
        shadow_resolution: light.shadow_resolution(),
        casts_shadows: u8::from(light.casts_shadows()),
        contact_shadows: u8::from(light.contact_shadows()),
    }
}

fn decode_disc(data: &FfiDiscLight) -> Result<DiscLight, Light3DWriteError> {
    let (casts_shadows, contact_shadows) = shadow_flags(data.casts_shadows, data.contact_shadows)?;
    Ok(DiscLight::default()
        .with_color(Vec3::new(data.color_r, data.color_g, data.color_b))
        .with_intensity(data.intensity)
        .with_radius(data.radius)
        .with_casts_shadows(casts_shadows)
        .with_contact_shadows(contact_shadows)
        .with_shadow_resolution(data.shadow_resolution))
}

pub(crate) fn encode_disc(light: &DiscLight) -> FfiDiscLight {
    let color = light.color();
    FfiDiscLight {
        color_r: color.x,
        color_g: color.y,
        color_b: color.z,
        intensity: light.intensity(),
        radius: light.radius(),
        shadow_resolution: light.shadow_resolution(),
        casts_shadows: u8::from(light.casts_shadows()),
        contact_shadows: u8::from(light.contact_shadows()),
    }
}

/// Read the entity's component `C`, overlay first, and write what `encode`
/// makes of it to `out`.
fn get_light<C, T>(
    entity: FfiEntity,
    out: Out<'_, T>,
    overlay_key: &'static str,
    missing: &str,
    encode: impl FnOnce(&C) -> T,
) -> StatusCode
where
    C: acacia_ecs::Component + Clone,
{
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    match read_component::<C>(acacia_core::Entity::from(entity), overlay_key, missing) {
        Ok(light) => {
            out.write(encode(&light));
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

/// Decode `data` and replace the entity's existing component `C` with it
/// through `check` and `apply`. A missing component fails with
/// `ComponentNotFound` and nothing is added.
fn set_light<C, T>(
    entity: FfiEntity,
    data: In<'_, T>,
    overlay_key: &'static str,
    missing: &str,
    decode: impl FnOnce(&T) -> Result<C, Light3DWriteError>,
    check: impl FnOnce(&C, C) -> Result<C, Light3DWriteError>,
    apply: impl Fn(&mut C, C) + Send + Sync + 'static,
) -> StatusCode
where
    C: acacia_ecs::Component + Clone + Send + Sync + 'static,
{
    let data = match required(data) {
        Ok(data) => data,
        Err(err) => return report("data", err),
    };
    let next = match decode(data) {
        Ok(next) => next,
        Err(err) => {
            set_last_error(&err.to_string());
            return StatusCode::InvalidArgument;
        }
    };
    write_component(
        acacia_core::Entity::from(entity),
        overlay_key,
        missing,
        |current| check(current, next),
        apply,
    )
}

/// Read the entity's [`DirectionalLight3D`] into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_directional_light3d_get(entity: FfiEntity, out: Out<'_, FfiDirectionalLight3D>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        get_light(
            entity,
            out,
            DIRECTIONAL_OVERLAY,
            DIRECTIONAL_MISSING,
            encode_directional,
        )
    })
}

/// Replace the entity's [`DirectionalLight3D`] with `data`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_directional_light3d_set(entity: FfiEntity, data: In<'_, FfiDirectionalLight3D>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        set_light(
            entity,
            data,
            DIRECTIONAL_OVERLAY,
            DIRECTIONAL_MISSING,
            decode_directional,
            engine::check_replace_directional_light_3d,
            engine::apply_replace_directional_light_3d,
        )
    })
}

/// Read the entity's [`PointLight3D`] into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_point_light3d_get(entity: FfiEntity, out: Out<'_, FfiPointLight3D>) -> StatusCode {
    acacia_ffi_abi::guard(|| get_light(entity, out, POINT_OVERLAY, POINT_MISSING, encode_point))
}

/// Replace the entity's [`PointLight3D`] with `data`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_point_light3d_set(entity: FfiEntity, data: In<'_, FfiPointLight3D>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        set_light(
            entity,
            data,
            POINT_OVERLAY,
            POINT_MISSING,
            decode_point,
            engine::check_replace_point_light_3d,
            engine::apply_replace_point_light_3d,
        )
    })
}

/// Read the entity's [`SpotLight`] into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_spot_light3d_get(entity: FfiEntity, out: Out<'_, FfiSpotLight3D>) -> StatusCode {
    acacia_ffi_abi::guard(|| get_light(entity, out, SPOT_OVERLAY, SPOT_MISSING, encode_spot))
}

/// Replace the entity's [`SpotLight`] with `data`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_spot_light3d_set(entity: FfiEntity, data: In<'_, FfiSpotLight3D>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        set_light(
            entity,
            data,
            SPOT_OVERLAY,
            SPOT_MISSING,
            decode_spot,
            engine::check_replace_spot_light,
            engine::apply_replace_spot_light,
        )
    })
}

/// Read the entity's [`RectLight`] into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rect_light_get(entity: FfiEntity, out: Out<'_, FfiRectLight>) -> StatusCode {
    acacia_ffi_abi::guard(|| get_light(entity, out, RECT_OVERLAY, RECT_MISSING, encode_rect))
}

/// Replace the entity's [`RectLight`] with `data`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rect_light_set(entity: FfiEntity, data: In<'_, FfiRectLight>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        set_light(
            entity,
            data,
            RECT_OVERLAY,
            RECT_MISSING,
            decode_rect,
            engine::check_replace_rect_light,
            engine::apply_replace_rect_light,
        )
    })
}

/// Read the luminance the entity's [`RectLight`] derives from its power and
/// size.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rect_light_get_luminance(entity: FfiEntity, out: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| get_light(entity, out, RECT_OVERLAY, RECT_MISSING, RectLight::luminance))
}

/// Read the range the entity's [`RectLight`] derives from its power and size.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rect_light_get_range(entity: FfiEntity, out: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| get_light(entity, out, RECT_OVERLAY, RECT_MISSING, RectLight::range))
}

/// Read the entity's [`DiscLight`] into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_disc_light_get(entity: FfiEntity, out: Out<'_, FfiDiscLight>) -> StatusCode {
    acacia_ffi_abi::guard(|| get_light(entity, out, DISC_OVERLAY, DISC_MISSING, encode_disc))
}

/// Replace the entity's [`DiscLight`] with `data`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_disc_light_set(entity: FfiEntity, data: In<'_, FfiDiscLight>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        set_light(
            entity,
            data,
            DISC_OVERLAY,
            DISC_MISSING,
            decode_disc,
            engine::check_replace_disc_light,
            engine::apply_replace_disc_light,
        )
    })
}

/// Read the luminance the entity's [`DiscLight`] derives from its power and
/// radius.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_disc_light_get_luminance(entity: FfiEntity, out: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| get_light(entity, out, DISC_OVERLAY, DISC_MISSING, DiscLight::luminance))
}

/// Read the range the entity's [`DiscLight`] derives from its power and
/// radius.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_disc_light_get_range(entity: FfiEntity, out: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| get_light(entity, out, DISC_OVERLAY, DISC_MISSING, DiscLight::range))
}
