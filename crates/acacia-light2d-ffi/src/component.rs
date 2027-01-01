use core::cell::Cell;
use core::fmt;

use crate::ffi_types::{FfiAmbientLight, FfiDirectionalLight2D, FfiPointLight2D, FfiSpotLight2D};
use acacia_core::engine::{TextureRefWireError, asset_id_from_bytes, texture_ref_from_wire};
use acacia_core::{Color, TextureRef};
use acacia_ffi_abi::{ArgError, In, Out, required};
use acacia_light2d::{AmbientLight, DirectionalLight2D, Light2DError, PointLight2D, SpotLight2D};
use acacia_scripting_core::checked_write::{read_component_with, write_component_with_status};
use acacia_scripting_core::types::FfiTextureRef;
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use glam::Vec2;

const POINT_OVERLAY: &str = "acacia.light2d.point";
const POINT_MISSING: &str = "entity has no PointLight2D component";
const SPOT_OVERLAY: &str = "acacia.light2d.spot";
const SPOT_MISSING: &str = "entity has no SpotLight2D component";
const DIRECTIONAL_OVERLAY: &str = "acacia.light2d.directional";
const DIRECTIONAL_MISSING: &str = "entity has no DirectionalLight2D component";
const AMBIENT_OVERLAY: &str = "acacia.light2d.ambient";
const AMBIENT_MISSING: &str = "entity has no AmbientLight component";

thread_local! {
    static REFUSED: Cell<Option<Light2DError>> = const { Cell::new(None) };
}

pub(crate) fn clear_refused() {
    REFUSED.set(None);
}

pub(crate) fn set_refused(error: Option<Light2DError>) {
    REFUSED.set(error);
}

/// Why a 2D light record is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RecordError {
    /// A flag byte with no meaning, named by its message. No Rust setter takes
    /// such a value, so only the C ABI can meet one.
    Undefined(&'static str),
    /// A cookie whose fields name no texture reference. No Rust setter takes
    /// such a value either.
    Cookie(TextureRefWireError),
    /// A value the component's own setter refuses.
    Value(Light2DError),
}

impl fmt::Display for RecordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Undefined(message) => f.write_str(message),
            Self::Cookie(error) => write!(f, "2D light cookie: {error}"),
            Self::Value(error) => error.fmt(f),
        }
    }
}

impl From<Light2DError> for RecordError {
    fn from(error: Light2DError) -> Self {
        Self::Value(error)
    }
}

fn decode_cookie(cookie: &FfiTextureRef) -> Result<TextureRef, RecordError> {
    texture_ref_from_wire(cookie.kind, cookie.handle, asset_id_from_bytes(cookie.asset_id)).map_err(RecordError::Cookie)
}

fn decode_color(r: f32, g: f32, b: f32) -> Result<Color, Light2DError> {
    Color::try_new(r, g, b, 1.0).ok_or(Light2DError::ColorOutOfRange)
}

fn decode_point(data: &FfiPointLight2D) -> Result<PointLight2D, RecordError> {
    if data.casts_shadows > 1 {
        return Err(RecordError::Undefined("2D light casts_shadows must be 0 or 1"));
    }
    let cookie = decode_cookie(&data.cookie)?;
    Ok(PointLight2D::default()
        .with_color(decode_color(data.color_r, data.color_g, data.color_b)?)?
        .with_intensity(data.intensity)?
        .with_radius(data.radius)?
        .with_falloff(data.falloff)?
        .with_falloff_bands(data.falloff_bands)
        .with_dither(data.dither)?
        .with_casts_shadows(data.casts_shadows != 0)
        .with_shadow_strength(data.shadow_strength)?
        .with_shadow_softness(data.shadow_softness)?
        .with_target_sort_layers(acacia_light2d::engine::bitset_to_sort_layers(data.target_sort_layers))
        .with_cookie(cookie))
}

pub(crate) fn encode_point(light: &PointLight2D) -> FfiPointLight2D {
    let color = light.color();
    FfiPointLight2D {
        color_r: color.r(),
        color_g: color.g(),
        color_b: color.b(),
        intensity: light.intensity(),
        radius: light.radius(),
        falloff: light.falloff(),
        dither: light.dither(),
        falloff_bands: light.falloff_bands(),
        shadow_strength: light.shadow_strength(),
        shadow_softness: light.shadow_softness(),
        target_sort_layers: acacia_light2d::engine::sort_layers_to_bitset(light.target_sort_layers()),
        casts_shadows: u8::from(light.casts_shadows()),
        cookie: light.cookie().into(),
    }
}

fn decode_spot(data: &FfiSpotLight2D) -> Result<SpotLight2D, RecordError> {
    if data.casts_shadows > 1 {
        return Err(RecordError::Undefined("2D light casts_shadows must be 0 or 1"));
    }
    let cookie = decode_cookie(&data.cookie)?;
    Ok(SpotLight2D::default()
        .with_color(decode_color(data.color_r, data.color_g, data.color_b)?)?
        .with_intensity(data.intensity)?
        .with_radius(data.radius)?
        .with_falloff(data.falloff)?
        .with_inner_angle(0.0)?
        .with_outer_angle(data.outer_angle)?
        .with_inner_angle(data.inner_angle)?
        .with_falloff_bands(data.falloff_bands)
        .with_dither(data.dither)?
        .with_casts_shadows(data.casts_shadows != 0)
        .with_shadow_strength(data.shadow_strength)?
        .with_shadow_softness(data.shadow_softness)?
        .with_target_sort_layers(acacia_light2d::engine::bitset_to_sort_layers(data.target_sort_layers))
        .with_cookie(cookie))
}

pub(crate) fn encode_spot(light: &SpotLight2D) -> FfiSpotLight2D {
    let color = light.color();
    FfiSpotLight2D {
        color_r: color.r(),
        color_g: color.g(),
        color_b: color.b(),
        intensity: light.intensity(),
        radius: light.radius(),
        falloff: light.falloff(),
        inner_angle: light.inner_angle(),
        outer_angle: light.outer_angle(),
        dither: light.dither(),
        falloff_bands: light.falloff_bands(),
        shadow_strength: light.shadow_strength(),
        shadow_softness: light.shadow_softness(),
        target_sort_layers: acacia_light2d::engine::sort_layers_to_bitset(light.target_sort_layers()),
        casts_shadows: u8::from(light.casts_shadows()),
        cookie: light.cookie().into(),
    }
}

fn decode_directional(data: &FfiDirectionalLight2D) -> Result<DirectionalLight2D, RecordError> {
    Ok(DirectionalLight2D::default()
        .with_color(decode_color(data.color_r, data.color_g, data.color_b)?)?
        .with_intensity(data.intensity)?
        .with_direction(Vec2::new(data.direction_x, data.direction_y))?
        .with_target_sort_layers(acacia_light2d::engine::bitset_to_sort_layers(data.target_sort_layers)))
}

pub(crate) fn encode_directional(light: &DirectionalLight2D) -> FfiDirectionalLight2D {
    let color = light.color();
    let direction = light.direction();
    FfiDirectionalLight2D {
        color_r: color.r(),
        color_g: color.g(),
        color_b: color.b(),
        intensity: light.intensity(),
        direction_x: direction.x,
        direction_y: direction.y,
        target_sort_layers: acacia_light2d::engine::sort_layers_to_bitset(light.target_sort_layers()),
    }
}

fn decode_ambient(data: &FfiAmbientLight) -> Result<AmbientLight, RecordError> {
    Ok(AmbientLight::default()
        .with_color(decode_color(data.color_r, data.color_g, data.color_b)?)?
        .with_intensity(data.intensity)?
        .with_target_sort_layers(acacia_light2d::engine::bitset_to_sort_layers(data.target_sort_layers)))
}

pub(crate) fn encode_ambient(light: &AmbientLight) -> FfiAmbientLight {
    let color = light.color();
    FfiAmbientLight {
        color_r: color.r(),
        color_g: color.g(),
        color_b: color.b(),
        intensity: light.intensity(),
        target_sort_layers: acacia_light2d::engine::sort_layers_to_bitset(light.target_sort_layers()),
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
    read_component_with(acacia_core::Entity::from(entity), overlay_key, missing, |light: &C| {
        out.write(encode(light));
        StatusCode::Ok
    })
    .unwrap_or_else(|status| status)
}

/// Replace the entity's existing component `C` with what `decode` makes of
/// `data`. A missing component fails with `ComponentNotFound` and nothing is
/// added. A refused value is kept for [`acacia_light2d_last_error`].
fn set_light<C, T>(
    entity: FfiEntity,
    data: In<'_, T>,
    overlay_key: &'static str,
    missing: &str,
    decode: impl FnOnce(&T) -> Result<C, RecordError>,
) -> StatusCode
where
    C: acacia_ecs::Component + Clone + Send + Sync + 'static,
{
    REFUSED.set(None);
    let data = match required(data) {
        Ok(data) => data,
        Err(err) => return report("data", err),
    };
    write_component_with_status(
        entity.into(),
        overlay_key,
        missing,
        |_: &C| decode(data),
        |target, next| *target = next,
        |error| {
            if let RecordError::Value(error) = error {
                REFUSED.set(Some(*error));
            }
            StatusCode::InvalidArgument
        },
    )
}

/// The `Light2DError` for which the last light set on this thread was refused.
/// 255 when that set succeeded or failed for another reason. Reading it does
/// not clear it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_light2d_last_error() -> u8 {
    acacia_ffi_abi::guard_or(|| 255, || REFUSED.get().map_or(255, |error| error as u8))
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
    acacia_ffi_abi::guard(|| set_light(entity, data, POINT_OVERLAY, POINT_MISSING, decode_point))
}

/// Read the entity's [`SpotLight2D`] into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_spot_light2d_get(entity: FfiEntity, out: Out<'_, FfiSpotLight2D>) -> StatusCode {
    acacia_ffi_abi::guard(|| get_light(entity, out, SPOT_OVERLAY, SPOT_MISSING, encode_spot))
}

/// Replace the entity's [`SpotLight2D`] with `data`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_spot_light2d_set(entity: FfiEntity, data: In<'_, FfiSpotLight2D>) -> StatusCode {
    acacia_ffi_abi::guard(|| set_light(entity, data, SPOT_OVERLAY, SPOT_MISSING, decode_spot))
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
    acacia_ffi_abi::guard(|| set_light(entity, data, AMBIENT_OVERLAY, AMBIENT_MISSING, decode_ambient))
}
