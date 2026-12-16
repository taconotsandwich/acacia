use acacia_binary::{Table, Value};

/// Which renderer shape a compiled config targets. Chooses the canonical feature
/// ranks the additive merge positions absent features by, and gates the concrete
/// feature built for context-sensitive ids (e.g. `acacia::ui_overlay`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcaciaRendererContext {
    Renderer3D,
    Renderer2D,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthoredFeatureDomain {
    Shared,
    Renderer2D,
    Renderer3D,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuthoredFeatureDescriptor {
    pub authored_type: &'static str,
    pub feature_id: &'static str,
    pub domain: AuthoredFeatureDomain,
    /// The engine package whose crate implements this feature's concrete
    /// `AcaciaRenderFeature`. A build that bakes an authored renderer referencing this
    /// feature must enable this package, or the runtime has no way to construct
    /// it. This is distinct from `domain`: `domain` records which renderer kind
    /// may *author* the feature, while this records which package *implements*
    /// it. `acacia::composite`, for example, is `Shared` (any renderer may
    /// author it) and implemented by the dimension-neutral `acacia-post`, so a
    /// 2D-only build reaches it without the `acacia-rendering3d` package.
    pub required_package: &'static str,
    pub replacement_supported: bool,
}

const fn descriptor(
    authored_type: &'static str,
    feature_id: &'static str,
    domain: AuthoredFeatureDomain,
    required_package: &'static str,
    replacement_supported: bool,
) -> AuthoredFeatureDescriptor {
    AuthoredFeatureDescriptor {
        authored_type,
        feature_id,
        domain,
        required_package,
        replacement_supported,
    }
}

const SHARED: AuthoredFeatureDomain = AuthoredFeatureDomain::Shared;
const RENDERER_2D: AuthoredFeatureDomain = AuthoredFeatureDomain::Renderer2D;
const RENDERER_3D: AuthoredFeatureDomain = AuthoredFeatureDomain::Renderer3D;

/// Engine package ids that implement authored render features. Each catalog
/// entry names the one whose crate constructs its `AcaciaRenderFeature`.
const PKG_POST: &str = "acacia-post";
const PKG_RENDER2D: &str = "acacia-rendering2d";
const PKG_RENDER3D: &str = "acacia-rendering3d";
const PKG_UI: &str = "acacia-ui";

const FEATURES: &[AuthoredFeatureDescriptor] = &[
    descriptor(
        "AcaciaShadowFeatureAsset",
        "acacia::shadow",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
    descriptor(
        "AcaciaLightClustersFeatureAsset",
        "acacia::light_clusters",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
    descriptor(
        "AcaciaGBufferFeatureAsset",
        "acacia::gbuffer",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
    descriptor(
        "AcaciaDepthCopyFeatureAsset",
        "acacia::depth_copy",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
    descriptor(
        "AcaciaDecalFeatureAsset",
        "acacia::decal",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
    descriptor(
        "AcaciaVolumetricFeatureAsset",
        "acacia::volumetric",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
    descriptor(
        "AcaciaSsaoFeatureAsset",
        "acacia::ssao",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
    descriptor(
        "AcaciaContactShadowFeatureAsset",
        "acacia::contact_shadow",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
    descriptor(
        "AcaciaSubsurfaceFeatureAsset",
        "acacia::subsurface",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
    descriptor(
        "AcaciaDeferredLightingFeatureAsset",
        "acacia::deferred_lighting",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
    descriptor(
        "AcaciaOpaqueFeatureAsset",
        "acacia::opaque",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
    descriptor("AcaciaSkyFeatureAsset", "acacia::sky", RENDERER_3D, PKG_RENDER3D, true),
    descriptor(
        "AcaciaTransparentFeatureAsset",
        "acacia::transparent",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
    descriptor(
        "AcaciaDepthOfFieldFeatureAsset",
        "acacia::depth_of_field",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
    descriptor(
        "AcaciaMotionBlurFeatureAsset",
        "acacia::motion_blur",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
    descriptor(
        "AcaciaTemporalAntiAliasingFeatureAsset",
        "acacia::temporal_anti_aliasing",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
    descriptor("AcaciaBloomFeatureAsset", "acacia::bloom", SHARED, PKG_POST, true),
    descriptor(
        "AcaciaColorGradingFeatureAsset",
        "acacia::color_grading",
        SHARED,
        PKG_POST,
        true,
    ),
    descriptor("AcaciaTonemapFeatureAsset", "acacia::tonemap", SHARED, PKG_POST, true),
    descriptor(
        "AcaciaAntiAliasingFeatureAsset",
        "acacia::anti_aliasing",
        SHARED,
        PKG_POST,
        true,
    ),
    descriptor(
        "AcaciaSpritesFeatureAsset",
        "acacia::sprites",
        RENDERER_2D,
        PKG_RENDER2D,
        true,
    ),
    descriptor(
        "AcaciaWorldSpritesFeatureAsset",
        "acacia::world_sprites",
        RENDERER_3D,
        PKG_RENDER2D,
        true,
    ),
    descriptor(
        "AcaciaUIWorldSpaceFeatureAsset",
        "acacia::ui_world_space",
        SHARED,
        PKG_UI,
        true,
    ),
    descriptor(
        "AcaciaUIScreenCameraFeatureAsset",
        "acacia::ui_screen_camera",
        SHARED,
        PKG_UI,
        true,
    ),
    descriptor(
        "AcaciaUIOverlayFeatureAsset",
        "acacia::ui_overlay",
        SHARED,
        PKG_UI,
        true,
    ),
    descriptor(
        "AcaciaCompositeFeatureAsset",
        "acacia::composite",
        SHARED,
        PKG_POST,
        true,
    ),
    descriptor(
        "AcaciaIndirectDrawFeatureAsset",
        "acacia::indirect_draw",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
];

fn short_type(authored_type: &str) -> &str {
    authored_type.strip_prefix("Acacia.Engine.").unwrap_or(authored_type)
}

/// The full authored-feature catalog: every feature id a compiled renderer may
/// reference, paired with its authored asset type, authoring domain, and the
/// package that implements it. Exposed so downstream parity tests can check that
/// a build's populated constructor registry covers exactly these features.
#[must_use]
pub fn authored_feature_catalog() -> &'static [AuthoredFeatureDescriptor] {
    FEATURES
}

#[must_use]
pub fn authored_feature_descriptor(authored_type: &str) -> Option<&'static AuthoredFeatureDescriptor> {
    let authored_type = short_type(authored_type);
    FEATURES
        .iter()
        .find(|descriptor| descriptor.authored_type == authored_type)
}

/// The engine package that implements the concrete `AcaciaRenderFeature` for a
/// canonical feature id (e.g. `acacia::composite`), or `None` if the id is not a
/// catalog feature. Build-time validation uses this to reject a baked renderer
/// that references a feature whose implementing package the build has not
/// enabled -- the runtime would otherwise have no way to construct it.
#[must_use]
pub fn authored_feature_required_package(feature_id: &str) -> Option<&'static str> {
    FEATURES
        .iter()
        .find(|descriptor| descriptor.feature_id == feature_id)
        .map(|descriptor| descriptor.required_package)
}

pub(crate) fn normalize_feature_settings(
    descriptor: &AuthoredFeatureDescriptor,
    source: &Table,
) -> Result<Table, super::FeatureSettingsError> {
    reject_unknown_fields(descriptor, source)?;
    let mut settings = Table::new();
    match descriptor.authored_type {
        "AcaciaShadowFeatureAsset" => {
            insert_u32(&mut settings, source, "atlas_size", 2048, 1, u32::MAX)?;
            insert_u32(&mut settings, source, "cascade_count", 4, 1, 4)?;
            insert_positive_f32(&mut settings, source, "max_distance", 100.0)?;
            insert_non_negative_f32(&mut settings, source, "depth_bias", 0.005)?;
            insert_non_negative_f32(&mut settings, source, "slope_bias", 1.5)?;
            insert_non_negative_f32(&mut settings, source, "normal_bias", 0.02)?;
            insert_enum(&mut settings, source, "filter", 1, &[0, 1, 2])?;
            insert_f32_range(&mut settings, source, "cascade_split_lambda", 0.5, 0.0, 1.0)?;
            insert_enum(&mut settings, source, "quality", 1, &[0, 1, 2, 3])?;
        }
        "AcaciaLightClustersFeatureAsset" => {
            insert_u32(&mut settings, source, "tile_size", 16, 1, u32::MAX)?;
            insert_u32(&mut settings, source, "cluster_count_z", 24, 1, u32::MAX)?;
            insert_u32(&mut settings, source, "max_lights_per_cluster", 64, 1, u32::MAX)?;
        }
        "AcaciaVolumetricFeatureAsset" => {
            insert_u32(&mut settings, source, "grid_width", 160, 1, 256)?;
            insert_u32(&mut settings, source, "grid_height", 90, 1, 256)?;
            insert_u32(&mut settings, source, "depth_slices", 64, 1, 256)?;
        }
        "AcaciaContactShadowFeatureAsset" => {
            insert_non_negative_f32(&mut settings, source, "length", 0.5)?;
            insert_non_negative_f32(&mut settings, source, "max_distance", 50.0)?;
            insert_non_negative_f32(&mut settings, source, "thickness", 0.1)?;
            insert_u32(&mut settings, source, "steps", 16, 1, 64)?;
            insert_bool(&mut settings, source, "half_resolution", true)?;
        }
        "AcaciaSsaoFeatureAsset" => {
            insert_non_negative_f32(&mut settings, source, "radius", 0.5)?;
            insert_non_negative_f32(&mut settings, source, "bias", 0.025)?;
            insert_u32(&mut settings, source, "sample_count", 32, 0, u32::MAX)?;
        }
        "AcaciaDepthOfFieldFeatureAsset" => {
            insert_f32_range(&mut settings, source, "max_blur_radius", 0.015, 0.0, 0.1)?;
        }
        "AcaciaMotionBlurFeatureAsset" => {
            insert_f32_range(&mut settings, source, "amount", 0.5, 0.0, 1.0)?;
            insert_f32_range(&mut settings, source, "max_blur_radius", 0.05, 0.0, 0.1)?;
            insert_u32(&mut settings, source, "sample_count", 16, 4, 64)?;
        }
        "AcaciaTemporalAntiAliasingFeatureAsset" => {
            insert_enum(&mut settings, source, "quality", 1, &[0, 1, 2])?;
            insert_f32_range(&mut settings, source, "sharpness", 0.0, 0.0, 1.0)?;
            insert_f32_range(&mut settings, source, "current_frame_weight", 0.1, 0.01, 1.0)?;
            insert_f32_range(&mut settings, source, "anti_flicker", 0.5, 0.0, 1.0)?;
        }
        "AcaciaBloomFeatureAsset" => {
            insert_non_negative_f32(&mut settings, source, "threshold", 1.0)?;
            insert_non_negative_f32(&mut settings, source, "intensity", 0.8)?;
            insert_f32_range(&mut settings, source, "scatter", 0.7, 0.0, 1.0)?;
            insert_u32(&mut settings, source, "max_iterations", 6, 1, u32::MAX)?;
        }
        "AcaciaColorGradingFeatureAsset" => {
            insert_enum(&mut settings, source, "mode", 1, &[0, 1])?;
            insert_finite_f32(&mut settings, source, "post_exposure", 0.0)?;
            insert_finite_f32(&mut settings, source, "contrast", 1.0)?;
            insert_finite_f32(&mut settings, source, "saturation", 1.0)?;
            insert_finite_f32(&mut settings, source, "temperature", 0.0)?;
            insert_finite_f32(&mut settings, source, "tint", 0.0)?;
            if source
                .get("lut")
                .and_then(Value::as_str)
                .is_some_and(|value| !value.is_empty())
            {
                return Err(super::FeatureSettingsError::UnsupportedLutColorGrading);
            }
        }
        "AcaciaAntiAliasingFeatureAsset" => {
            insert_enum(&mut settings, source, "mode", 1, &[0, 1])?;
            insert_u32(&mut settings, source, "quality", 2, 0, u32::MAX)?;
            insert_non_negative_f32(&mut settings, source, "sharpness", 0.2)?;
        }
        "AcaciaSkyFeatureAsset" => {
            insert_u32(&mut settings, source, "aerial_slices", 32, 1, 128)?;
            insert_enum(&mut settings, source, "environment_update", 0, &[0, 1])?;
            insert_enum(&mut settings, source, "clouds_quality", 0, &[0, 1, 2, 3])?;
        }
        "AcaciaTonemapFeatureAsset" => {
            insert_non_negative_f32(&mut settings, source, "contrast", 1.0)?;
        }
        "AcaciaIndirectDrawFeatureAsset" => {
            insert_u32(&mut settings, source, "max_draws", 100_000, 1, u32::MAX)?;
            insert_bool(&mut settings, source, "compact_draws", true)?;
        }
        _ => {}
    }
    Ok(settings)
}

fn allowed_fields(authored_type: &str) -> &'static [&'static str] {
    match authored_type {
        "AcaciaShadowFeatureAsset" => &[
            "atlas_size",
            "cascade_count",
            "max_distance",
            "depth_bias",
            "slope_bias",
            "normal_bias",
            "filter",
            "cascade_split_lambda",
            "quality",
        ],
        "AcaciaLightClustersFeatureAsset" => &["tile_size", "cluster_count_z", "max_lights_per_cluster"],
        "AcaciaVolumetricFeatureAsset" => &["grid_width", "grid_height", "depth_slices"],
        "AcaciaSsaoFeatureAsset" => &["radius", "bias", "sample_count"],
        "AcaciaDepthOfFieldFeatureAsset" => &["max_blur_radius"],
        "AcaciaMotionBlurFeatureAsset" => &["amount", "max_blur_radius", "sample_count"],
        "AcaciaTemporalAntiAliasingFeatureAsset" => &["quality", "sharpness", "current_frame_weight", "anti_flicker"],
        "AcaciaContactShadowFeatureAsset" => &["length", "max_distance", "steps", "thickness", "half_resolution"],
        "AcaciaBloomFeatureAsset" => &["threshold", "intensity", "scatter", "max_iterations"],
        "AcaciaColorGradingFeatureAsset" => &[
            "mode",
            "post_exposure",
            "contrast",
            "saturation",
            "temperature",
            "tint",
            "lut",
        ],
        "AcaciaAntiAliasingFeatureAsset" => &["mode", "quality", "sharpness"],
        "AcaciaSkyFeatureAsset" => &["aerial_slices", "environment_update", "clouds_quality"],
        "AcaciaTonemapFeatureAsset" => &["contrast"],
        "AcaciaIndirectDrawFeatureAsset" => &["max_draws", "compact_draws"],
        _ => &[],
    }
}

fn reject_unknown_fields(
    descriptor: &AuthoredFeatureDescriptor,
    source: &Table,
) -> Result<(), super::FeatureSettingsError> {
    let allowed = allowed_fields(descriptor.authored_type);
    for key in source.keys() {
        if matches!(key.as_str(), "type" | "enabled" | "order") || allowed.contains(&key.as_str()) {
            continue;
        }
        return Err(super::FeatureSettingsError::UnknownSetting {
            authored_type: descriptor.authored_type,
            key: key.clone(),
        });
    }
    Ok(())
}

fn source_u32(source: &Table, key: &'static str, default: u32) -> Result<u32, super::FeatureSettingsError> {
    let Some(value) = source.get(key) else {
        return Ok(default);
    };
    let Some(value) = value.as_integer() else {
        return Err(super::FeatureSettingsError::ExpectedUnsignedInteger { key });
    };
    u32::try_from(value).map_err(|_| super::FeatureSettingsError::OutsideU32Range { key })
}

fn source_f32(source: &Table, key: &'static str, default: f32) -> Result<f32, super::FeatureSettingsError> {
    let Some(value) = source.get(key) else {
        return Ok(default);
    };
    let value = value
        .as_float()
        .map(|value| value as f32)
        .or_else(|| value.as_integer().map(|value| value as f32))
        .ok_or(super::FeatureSettingsError::ExpectedNumber { key })?;
    if !value.is_finite() {
        return Err(super::FeatureSettingsError::NonFiniteNumber { key });
    }
    Ok(value)
}

fn insert_u32(
    out: &mut Table,
    source: &Table,
    key: &'static str,
    default: u32,
    min: u32,
    max: u32,
) -> Result<(), super::FeatureSettingsError> {
    let value = source_u32(source, key, default)?;
    if value < min || value > max {
        return Err(super::FeatureSettingsError::OutOfU32Range { key, min, max });
    }
    out.insert(key.to_string(), Value::Integer(i64::from(value)));
    Ok(())
}

fn insert_enum(
    out: &mut Table,
    source: &Table,
    key: &'static str,
    default: u32,
    allowed: &[u32],
) -> Result<(), super::FeatureSettingsError> {
    let value = source_u32(source, key, default)?;
    if !allowed.contains(&value) {
        return Err(super::FeatureSettingsError::UnsupportedEnumValue { key, value });
    }
    out.insert(key.to_string(), Value::Integer(i64::from(value)));
    Ok(())
}

fn insert_finite_f32(
    out: &mut Table,
    source: &Table,
    key: &'static str,
    default: f32,
) -> Result<(), super::FeatureSettingsError> {
    let value = source_f32(source, key, default)?;
    out.insert(key.to_string(), Value::Float(f64::from(value)));
    Ok(())
}

fn insert_non_negative_f32(
    out: &mut Table,
    source: &Table,
    key: &'static str,
    default: f32,
) -> Result<(), super::FeatureSettingsError> {
    let value = source_f32(source, key, default)?;
    if value < 0.0 {
        return Err(super::FeatureSettingsError::NegativeNumber { key });
    }
    out.insert(key.to_string(), Value::Float(f64::from(value)));
    Ok(())
}

fn insert_positive_f32(
    out: &mut Table,
    source: &Table,
    key: &'static str,
    default: f32,
) -> Result<(), super::FeatureSettingsError> {
    let value = source_f32(source, key, default)?;
    if value <= 0.0 {
        return Err(super::FeatureSettingsError::NonPositiveNumber { key });
    }
    out.insert(key.to_string(), Value::Float(f64::from(value)));
    Ok(())
}

fn insert_f32_range(
    out: &mut Table,
    source: &Table,
    key: &'static str,
    default: f32,
    min: f32,
    max: f32,
) -> Result<(), super::FeatureSettingsError> {
    let value = source_f32(source, key, default)?;
    if value < min || value > max {
        return Err(super::FeatureSettingsError::OutOfF32Range { key, min, max });
    }
    out.insert(key.to_string(), Value::Float(f64::from(value)));
    Ok(())
}

fn insert_bool(
    out: &mut Table,
    source: &Table,
    key: &'static str,
    default: bool,
) -> Result<(), super::FeatureSettingsError> {
    let value = match source.get(key) {
        Some(value) => value
            .as_bool()
            .ok_or(super::FeatureSettingsError::ExpectedBool { key })?,
        None => default,
    };
    out.insert(key.to_string(), Value::Boolean(value));
    Ok(())
}

#[cfg(test)]
#[path = "../tests/config/catalog/mod.rs"]
mod tests;
