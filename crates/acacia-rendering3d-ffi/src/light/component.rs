use crate::ffi_types::{
    FfiAtmosphereLight, FfiDirectionalLight3D, FfiDiscLight, FfiLightBakeMode, FfiPointLight3D, FfiRectLight,
    FfiSpotLight3D,
};
use acacia_app::RenderLayerMask;
use acacia_core::engine::{asset_id_from_bytes, texture_ref_from_wire};
use acacia_core::{Color, TextureRef};
use acacia_ffi_abi::{ArgError, In, Out};
use acacia_light3d::{
    AtmosphereLight, DirectionalLight3D, DiscLight, Light3DError, LightBakeMode, PointLight3D, RectLight, ShadowBias,
    SpotLight3D,
};
use acacia_scripting_core::checked_write::read_component_with;
use acacia_scripting_core::types::FfiTextureRef;
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use glam::Vec2;

use super::record::{RecordError, set_record};

const DIRECTIONAL_OVERLAY: &str = "acacia.light3d.directional";
const DIRECTIONAL_MISSING: &str = "entity has no DirectionalLight3D component";
const POINT_OVERLAY: &str = "acacia.light3d.point";
const POINT_MISSING: &str = "entity has no PointLight3D component";
const SPOT_OVERLAY: &str = "acacia.light3d.spot";
const SPOT_MISSING: &str = "entity has no SpotLight3D component";
const RECT_OVERLAY: &str = "acacia.light3d.rect";
const RECT_MISSING: &str = "entity has no RectLight component";
const DISC_OVERLAY: &str = "acacia.light3d.disc";
const DISC_MISSING: &str = "entity has no DiscLight component";

fn decode_color(r: f32, g: f32, b: f32) -> Result<Color, Light3DError> {
    Color::try_new(r, g, b, 1.0).ok_or(Light3DError::ColorOutOfRange)
}

fn light_flags(
    casts_shadows: u8,
    contact_shadows: u8,
    use_color_temperature: u8,
    has_shadow_bias: u8,
) -> Result<(bool, bool, bool, bool), RecordError> {
    if casts_shadows > 1 || contact_shadows > 1 {
        return Err(RecordError::Undefined("light shadow flags must be 0 or 1"));
    }
    if use_color_temperature > 1 || has_shadow_bias > 1 {
        return Err(RecordError::Undefined("light boolean flags must be 0 or 1"));
    }
    Ok((
        casts_shadows != 0,
        contact_shadows != 0,
        use_color_temperature != 0,
        has_shadow_bias != 0,
    ))
}

fn decode_shadow_bias(has_shadow_bias: bool, depth: f32, slope: f32, normal: f32) -> Option<ShadowBias> {
    has_shadow_bias.then(|| {
        let mut bias = ShadowBias::default();
        bias.depth = depth;
        bias.slope = slope;
        bias.normal = normal;
        bias
    })
}

fn encode_shadow_bias(bias: Option<ShadowBias>) -> (u8, f32, f32, f32) {
    match bias {
        Some(bias) => (1, bias.depth, bias.slope, bias.normal),
        None => (0, 0.0, 0.0, 0.0),
    }
}

fn encode_bake_mode(mode: LightBakeMode) -> FfiLightBakeMode {
    match mode {
        LightBakeMode::Realtime => FfiLightBakeMode::REALTIME,
        LightBakeMode::Mixed => FfiLightBakeMode::MIXED,
        LightBakeMode::Baked => FfiLightBakeMode::BAKED,
    }
}

fn decode_texture_ref(field: &'static str, value: FfiTextureRef) -> Result<TextureRef, RecordError> {
    texture_ref_from_wire(value.kind, value.handle, asset_id_from_bytes(value.asset_id))
        .map_err(|error| RecordError::TextureRef(field, error))
}

fn decode_directional(
    current: &DirectionalLight3D,
    data: &FfiDirectionalLight3D,
) -> Result<DirectionalLight3D, RecordError> {
    let (casts_shadows, contact_shadows, use_color_temperature, has_shadow_bias) = light_flags(
        data.casts_shadows,
        data.contact_shadows,
        data.use_color_temperature,
        data.has_shadow_bias,
    )?;
    let atmosphere_light = match data.atmosphere_light {
        FfiAtmosphereLight::NONE => AtmosphereLight::None,
        FfiAtmosphereLight::PRIMARY => AtmosphereLight::Primary,
        FfiAtmosphereLight::SECONDARY => AtmosphereLight::Secondary,
        _ => return Err(RecordError::Undefined("invalid atmosphere light role")),
    };
    let cookie = decode_texture_ref("cookie", data.cookie)?;
    let shadow_bias = decode_shadow_bias(
        has_shadow_bias,
        data.shadow_bias_depth,
        data.shadow_bias_slope,
        data.shadow_bias_normal,
    );
    Ok(DirectionalLight3D::default()
        .with_atmosphere_light(atmosphere_light)
        .with_color(decode_color(data.color_r, data.color_g, data.color_b)?)?
        .with_intensity(data.intensity)?
        .with_use_color_temperature(use_color_temperature)
        .with_color_temperature(data.color_temperature)?
        .with_casts_shadows(casts_shadows)
        .with_contact_shadows(contact_shadows)
        .with_angular_diameter(data.angular_diameter)?
        .with_shadow_resolution(data.shadow_resolution)?
        .with_shadow_bias(shadow_bias)?
        .with_volumetric_intensity(data.volumetric_intensity)?
        .with_cookie(cookie)
        .with_cookie_size(Vec2::new(data.cookie_size_x, data.cookie_size_y))?
        .with_layer_mask(RenderLayerMask::new(data.layer_mask))
        .with_bake_mode(current.bake_mode()))
}

pub(crate) fn encode_directional(light: &DirectionalLight3D) -> FfiDirectionalLight3D {
    let color = light.color();
    let cookie_size = light.cookie_size();
    let (has_shadow_bias, shadow_bias_depth, shadow_bias_slope, shadow_bias_normal) =
        encode_shadow_bias(light.shadow_bias());
    FfiDirectionalLight3D {
        cookie: FfiTextureRef::from(light.cookie()),
        color_r: color.r(),
        color_g: color.g(),
        color_b: color.b(),
        intensity: light.intensity(),
        angular_diameter: light.angular_diameter(),
        color_temperature: light.color_temperature(),
        volumetric_intensity: light.volumetric_intensity(),
        shadow_bias_depth,
        shadow_bias_slope,
        shadow_bias_normal,
        cookie_size_x: cookie_size.x,
        cookie_size_y: cookie_size.y,
        shadow_resolution: light.shadow_resolution(),
        layer_mask: light.layer_mask().value(),
        casts_shadows: u8::from(light.casts_shadows()),
        contact_shadows: u8::from(light.contact_shadows()),
        atmosphere_light: match light.atmosphere_light() {
            AtmosphereLight::None => FfiAtmosphereLight::NONE,
            AtmosphereLight::Primary => FfiAtmosphereLight::PRIMARY,
            AtmosphereLight::Secondary => FfiAtmosphereLight::SECONDARY,
        },
        use_color_temperature: u8::from(light.use_color_temperature()),
        has_shadow_bias,
        bake_mode: encode_bake_mode(light.bake_mode()),
    }
}

fn decode_point(current: &PointLight3D, data: &FfiPointLight3D) -> Result<PointLight3D, RecordError> {
    let (casts_shadows, contact_shadows, use_color_temperature, has_shadow_bias) = light_flags(
        data.casts_shadows,
        data.contact_shadows,
        data.use_color_temperature,
        data.has_shadow_bias,
    )?;
    let cookie = decode_texture_ref("cookie", data.cookie)?;
    let ies_profile = decode_texture_ref("ies_profile", data.ies_profile)?;
    let shadow_bias = decode_shadow_bias(
        has_shadow_bias,
        data.shadow_bias_depth,
        data.shadow_bias_slope,
        data.shadow_bias_normal,
    );
    Ok(PointLight3D::default()
        .with_color(decode_color(data.color_r, data.color_g, data.color_b)?)?
        .with_intensity(data.intensity)?
        .with_use_color_temperature(use_color_temperature)
        .with_color_temperature(data.color_temperature)?
        .with_range(data.range)?
        .with_source_radius(data.source_radius)?
        .with_casts_shadows(casts_shadows)
        .with_contact_shadows(contact_shadows)
        .with_shadow_resolution(data.shadow_resolution)?
        .with_shadow_bias(shadow_bias)?
        .with_volumetric_intensity(data.volumetric_intensity)?
        .with_cookie(cookie)
        .with_ies_profile(ies_profile)
        .with_layer_mask(RenderLayerMask::new(data.layer_mask))
        .with_bake_mode(current.bake_mode()))
}

pub(crate) fn encode_point(light: &PointLight3D) -> FfiPointLight3D {
    let color = light.color();
    let (has_shadow_bias, shadow_bias_depth, shadow_bias_slope, shadow_bias_normal) =
        encode_shadow_bias(light.shadow_bias());
    FfiPointLight3D {
        cookie: FfiTextureRef::from(light.cookie()),
        ies_profile: FfiTextureRef::from(light.ies_profile()),
        color_r: color.r(),
        color_g: color.g(),
        color_b: color.b(),
        intensity: light.intensity(),
        range: light.range(),
        source_radius: light.source_radius(),
        color_temperature: light.color_temperature(),
        volumetric_intensity: light.volumetric_intensity(),
        shadow_bias_depth,
        shadow_bias_slope,
        shadow_bias_normal,
        shadow_resolution: light.shadow_resolution(),
        layer_mask: light.layer_mask().value(),
        casts_shadows: u8::from(light.casts_shadows()),
        contact_shadows: u8::from(light.contact_shadows()),
        use_color_temperature: u8::from(light.use_color_temperature()),
        has_shadow_bias,
        bake_mode: encode_bake_mode(light.bake_mode()),
    }
}

/// The builders refuse an inner angle above the outer one, so the record's
/// outer angle is set while the inner one is 0.
fn decode_spot(current: &SpotLight3D, data: &FfiSpotLight3D) -> Result<SpotLight3D, RecordError> {
    let (casts_shadows, contact_shadows, use_color_temperature, has_shadow_bias) = light_flags(
        data.casts_shadows,
        data.contact_shadows,
        data.use_color_temperature,
        data.has_shadow_bias,
    )?;
    let cookie = decode_texture_ref("cookie", data.cookie)?;
    let ies_profile = decode_texture_ref("ies_profile", data.ies_profile)?;
    let shadow_bias = decode_shadow_bias(
        has_shadow_bias,
        data.shadow_bias_depth,
        data.shadow_bias_slope,
        data.shadow_bias_normal,
    );
    Ok(SpotLight3D::default()
        .with_color(decode_color(data.color_r, data.color_g, data.color_b)?)?
        .with_intensity(data.intensity)?
        .with_use_color_temperature(use_color_temperature)
        .with_color_temperature(data.color_temperature)?
        .with_range(data.range)?
        .with_inner_angle(0.0)?
        .with_outer_angle(data.outer_angle)?
        .with_inner_angle(data.inner_angle)?
        .with_source_radius(data.source_radius)?
        .with_casts_shadows(casts_shadows)
        .with_contact_shadows(contact_shadows)
        .with_shadow_resolution(data.shadow_resolution)?
        .with_shadow_bias(shadow_bias)?
        .with_volumetric_intensity(data.volumetric_intensity)?
        .with_cookie(cookie)
        .with_ies_profile(ies_profile)
        .with_layer_mask(RenderLayerMask::new(data.layer_mask))
        .with_bake_mode(current.bake_mode()))
}

pub(crate) fn encode_spot(light: &SpotLight3D) -> FfiSpotLight3D {
    let color = light.color();
    let (has_shadow_bias, shadow_bias_depth, shadow_bias_slope, shadow_bias_normal) =
        encode_shadow_bias(light.shadow_bias());
    FfiSpotLight3D {
        cookie: FfiTextureRef::from(light.cookie()),
        ies_profile: FfiTextureRef::from(light.ies_profile()),
        color_r: color.r(),
        color_g: color.g(),
        color_b: color.b(),
        intensity: light.intensity(),
        range: light.range(),
        inner_angle: light.inner_angle(),
        outer_angle: light.outer_angle(),
        source_radius: light.source_radius(),
        color_temperature: light.color_temperature(),
        volumetric_intensity: light.volumetric_intensity(),
        shadow_bias_depth,
        shadow_bias_slope,
        shadow_bias_normal,
        shadow_resolution: light.shadow_resolution(),
        layer_mask: light.layer_mask().value(),
        casts_shadows: u8::from(light.casts_shadows()),
        contact_shadows: u8::from(light.contact_shadows()),
        use_color_temperature: u8::from(light.use_color_temperature()),
        has_shadow_bias,
        bake_mode: encode_bake_mode(light.bake_mode()),
    }
}

fn decode_rect(current: &RectLight, data: &FfiRectLight) -> Result<RectLight, RecordError> {
    let (casts_shadows, contact_shadows, use_color_temperature, has_shadow_bias) = light_flags(
        data.casts_shadows,
        data.contact_shadows,
        data.use_color_temperature,
        data.has_shadow_bias,
    )?;
    let cookie = decode_texture_ref("cookie", data.cookie)?;
    let shadow_bias = decode_shadow_bias(
        has_shadow_bias,
        data.shadow_bias_depth,
        data.shadow_bias_slope,
        data.shadow_bias_normal,
    );
    Ok(RectLight::default()
        .with_color(decode_color(data.color_r, data.color_g, data.color_b)?)?
        .with_intensity(data.intensity)?
        .with_use_color_temperature(use_color_temperature)
        .with_color_temperature(data.color_temperature)?
        .with_size(Vec2::new(data.size_x, data.size_y))?
        .with_casts_shadows(casts_shadows)
        .with_contact_shadows(contact_shadows)
        .with_shadow_resolution(data.shadow_resolution)?
        .with_shadow_bias(shadow_bias)?
        .with_cookie(cookie)
        .with_layer_mask(RenderLayerMask::new(data.layer_mask))
        .with_bake_mode(current.bake_mode()))
}

pub(crate) fn encode_rect(light: &RectLight) -> FfiRectLight {
    let color = light.color();
    let size = light.size();
    let (has_shadow_bias, shadow_bias_depth, shadow_bias_slope, shadow_bias_normal) =
        encode_shadow_bias(light.shadow_bias());
    FfiRectLight {
        cookie: FfiTextureRef::from(light.cookie()),
        color_r: color.r(),
        color_g: color.g(),
        color_b: color.b(),
        intensity: light.intensity(),
        size_x: size.x,
        size_y: size.y,
        color_temperature: light.color_temperature(),
        shadow_bias_depth,
        shadow_bias_slope,
        shadow_bias_normal,
        shadow_resolution: light.shadow_resolution(),
        layer_mask: light.layer_mask().value(),
        casts_shadows: u8::from(light.casts_shadows()),
        contact_shadows: u8::from(light.contact_shadows()),
        use_color_temperature: u8::from(light.use_color_temperature()),
        has_shadow_bias,
        bake_mode: encode_bake_mode(light.bake_mode()),
    }
}

fn decode_disc(current: &DiscLight, data: &FfiDiscLight) -> Result<DiscLight, RecordError> {
    let (casts_shadows, contact_shadows, use_color_temperature, has_shadow_bias) = light_flags(
        data.casts_shadows,
        data.contact_shadows,
        data.use_color_temperature,
        data.has_shadow_bias,
    )?;
    let shadow_bias = decode_shadow_bias(
        has_shadow_bias,
        data.shadow_bias_depth,
        data.shadow_bias_slope,
        data.shadow_bias_normal,
    );
    Ok(DiscLight::default()
        .with_color(decode_color(data.color_r, data.color_g, data.color_b)?)?
        .with_intensity(data.intensity)?
        .with_use_color_temperature(use_color_temperature)
        .with_color_temperature(data.color_temperature)?
        .with_radius(data.radius)?
        .with_casts_shadows(casts_shadows)
        .with_contact_shadows(contact_shadows)
        .with_shadow_resolution(data.shadow_resolution)?
        .with_shadow_bias(shadow_bias)?
        .with_layer_mask(RenderLayerMask::new(data.layer_mask))
        .with_bake_mode(current.bake_mode()))
}

pub(crate) fn encode_disc(light: &DiscLight) -> FfiDiscLight {
    let color = light.color();
    let (has_shadow_bias, shadow_bias_depth, shadow_bias_slope, shadow_bias_normal) =
        encode_shadow_bias(light.shadow_bias());
    FfiDiscLight {
        color_r: color.r(),
        color_g: color.g(),
        color_b: color.b(),
        intensity: light.intensity(),
        radius: light.radius(),
        color_temperature: light.color_temperature(),
        shadow_bias_depth,
        shadow_bias_slope,
        shadow_bias_normal,
        shadow_resolution: light.shadow_resolution(),
        layer_mask: light.layer_mask().value(),
        casts_shadows: u8::from(light.casts_shadows()),
        contact_shadows: u8::from(light.contact_shadows()),
        use_color_temperature: u8::from(light.use_color_temperature()),
        has_shadow_bias,
        bake_mode: encode_bake_mode(light.bake_mode()),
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
    read_component_with(acacia_core::Entity::from(entity), overlay_key, missing, |light: &C| {
        out.write(encode(light));
        StatusCode::Ok
    })
    .unwrap_or_else(|status| status)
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
        set_record(
            entity,
            data,
            DIRECTIONAL_OVERLAY,
            DIRECTIONAL_MISSING,
            decode_directional,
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
    acacia_ffi_abi::guard(|| set_record(entity, data, POINT_OVERLAY, POINT_MISSING, decode_point))
}

/// Read the entity's [`SpotLight3D`] into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_spot_light3d_get(entity: FfiEntity, out: Out<'_, FfiSpotLight3D>) -> StatusCode {
    acacia_ffi_abi::guard(|| get_light(entity, out, SPOT_OVERLAY, SPOT_MISSING, encode_spot))
}

/// Replace the entity's [`SpotLight3D`] with `data`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_spot_light3d_set(entity: FfiEntity, data: In<'_, FfiSpotLight3D>) -> StatusCode {
    acacia_ffi_abi::guard(|| set_record(entity, data, SPOT_OVERLAY, SPOT_MISSING, decode_spot))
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
    acacia_ffi_abi::guard(|| set_record(entity, data, RECT_OVERLAY, RECT_MISSING, decode_rect))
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
    acacia_ffi_abi::guard(|| set_record(entity, data, DISC_OVERLAY, DISC_MISSING, decode_disc))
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
