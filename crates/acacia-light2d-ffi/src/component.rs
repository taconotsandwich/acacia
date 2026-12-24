use crate::ffi_types::{FfiAmbientLight, FfiDirectionalLight2D, FfiPointLight2D};
use acacia_ffi_abi::{ArgError, In, Out, required};
use acacia_light2d::engine::{self, Light2DWriteError};
use acacia_light2d::{AmbientLight, DirectionalLight2D, PointLight2D};
use acacia_scripting_core::checked_write::{read_component, write_component};
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use glam::{Vec2, Vec3};

const POINT_OVERLAY: &str = "acacia.light2d.point";
const POINT_MISSING: &str = "entity has no PointLight2D component";
const DIRECTIONAL_OVERLAY: &str = "acacia.light2d.directional";
const DIRECTIONAL_MISSING: &str = "entity has no DirectionalLight2D component";
const AMBIENT_OVERLAY: &str = "acacia.light2d.ambient";
const AMBIENT_MISSING: &str = "entity has no AmbientLight component";

fn decode_point(data: &FfiPointLight2D) -> PointLight2D {
    PointLight2D::default()
        .with_color(Vec3::new(data.color_r, data.color_g, data.color_b))
        .with_intensity(data.intensity)
        .with_radius(data.radius)
        .with_falloff(data.falloff)
}

pub(crate) fn encode_point(light: &PointLight2D) -> FfiPointLight2D {
    let color = light.color();
    FfiPointLight2D {
        color_r: color.x,
        color_g: color.y,
        color_b: color.z,
        intensity: light.intensity(),
        radius: light.radius(),
        falloff: light.falloff(),
    }
}

fn decode_directional(data: &FfiDirectionalLight2D) -> DirectionalLight2D {
    DirectionalLight2D::default()
        .with_color(Vec3::new(data.color_r, data.color_g, data.color_b))
        .with_intensity(data.intensity)
        .with_direction(Vec2::new(data.direction_x, data.direction_y))
}

pub(crate) fn encode_directional(light: &DirectionalLight2D) -> FfiDirectionalLight2D {
    let color = light.color();
    let direction = light.direction();
    FfiDirectionalLight2D {
        color_r: color.x,
        color_g: color.y,
        color_b: color.z,
        intensity: light.intensity(),
        direction_x: direction.x,
        direction_y: direction.y,
    }
}

fn decode_ambient(data: &FfiAmbientLight) -> AmbientLight {
    AmbientLight::default()
        .with_color(Vec3::new(data.color_r, data.color_g, data.color_b))
        .with_intensity(data.intensity)
}

pub(crate) fn encode_ambient(light: &AmbientLight) -> FfiAmbientLight {
    let color = light.color();
    FfiAmbientLight {
        color_r: color.x,
        color_g: color.y,
        color_b: color.z,
        intensity: light.intensity(),
    }
}

/// Read the entity's component `C`, overlay first, and write its record to
/// `out`.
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

/// Replace the entity's existing component `C` with the decoded `data`
/// through `check` and `apply`. A missing component fails with
/// `ComponentNotFound` and nothing is added.
fn set_light<C, T>(
    entity: FfiEntity,
    data: In<'_, T>,
    overlay_key: &'static str,
    missing: &str,
    decode: impl FnOnce(&T) -> C,
    check: impl FnOnce(&C, C) -> Result<C, Light2DWriteError>,
    apply: impl Fn(&mut C, C) + Send + Sync + 'static,
) -> StatusCode
where
    C: acacia_ecs::Component + Clone,
{
    let next = match required(data) {
        Ok(data) => decode(data),
        Err(err) => return report("data", err),
    };
    write_component(
        acacia_core::Entity::from(entity),
        overlay_key,
        missing,
        |current| check(current, next),
        apply,
    )
}

/// Read the entity's [`PointLight2D`] into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_point_light2d_get(entity: FfiEntity, out: Out<'_, FfiPointLight2D>) -> StatusCode {
    acacia_ffi_abi::guard(|| get_light(entity, out, POINT_OVERLAY, POINT_MISSING, encode_point))
}

/// Replace the entity's [`PointLight2D`] with `data`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_point_light2d_set(entity: FfiEntity, data: In<'_, FfiPointLight2D>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        set_light(
            entity,
            data,
            POINT_OVERLAY,
            POINT_MISSING,
            decode_point,
            engine::check_replace_point_light_2d,
            engine::apply_replace_point_light_2d,
        )
    })
}

/// Read the entity's [`DirectionalLight2D`] into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_directional_light2d_get(entity: FfiEntity, out: Out<'_, FfiDirectionalLight2D>) -> StatusCode {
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

/// Replace the entity's [`DirectionalLight2D`] with `data`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_directional_light2d_set(entity: FfiEntity, data: In<'_, FfiDirectionalLight2D>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        set_light(
            entity,
            data,
            DIRECTIONAL_OVERLAY,
            DIRECTIONAL_MISSING,
            decode_directional,
            engine::check_replace_directional_light_2d,
            engine::apply_replace_directional_light_2d,
        )
    })
}

/// Read the entity's [`AmbientLight`] into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ambient_light_get(entity: FfiEntity, out: Out<'_, FfiAmbientLight>) -> StatusCode {
    acacia_ffi_abi::guard(|| get_light(entity, out, AMBIENT_OVERLAY, AMBIENT_MISSING, encode_ambient))
}

/// Replace the entity's [`AmbientLight`] with `data`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ambient_light_set(entity: FfiEntity, data: In<'_, FfiAmbientLight>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        set_light(
            entity,
            data,
            AMBIENT_OVERLAY,
            AMBIENT_MISSING,
            decode_ambient,
            engine::check_replace_ambient_light,
            engine::apply_replace_ambient_light,
        )
    })
}
