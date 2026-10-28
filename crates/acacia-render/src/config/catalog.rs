use acacia_binary::{Table, Value};

/// Which renderer shape a compiled config targets. Chooses the canonical feature
/// ranks the additive merge positions absent features by, and gates the concrete
/// feature built for context-sensitive ids (e.g. `acacia::ui_overlay`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RendererContext {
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
    /// `RenderFeature`. A build that bakes an authored renderer referencing this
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
/// entry names the one whose crate constructs its `RenderFeature`.
const PKG_POST: &str = "acacia-post";
const PKG_RENDER2D: &str = "acacia-rendering2d";
const PKG_RENDER3D: &str = "acacia-rendering3d";
const PKG_UI: &str = "acacia-ui";

const FEATURES: &[AuthoredFeatureDescriptor] = &[
    descriptor(
        "AcaciaShadowFeature",
        "acacia::shadow_csm",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
    descriptor(
        "AcaciaLightClustersFeature",
        "acacia::light_clusters",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
    descriptor(
        "AcaciaGBufferFeature",
        "acacia::gbuffer",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
    descriptor(
        "AcaciaDepthCopyFeature",
        "acacia::depth_copy",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
    descriptor(
        "AcaciaDecalFeature",
        "acacia::decals",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
    descriptor(
        "AcaciaVolumetricFeature",
        "acacia::volumetric",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
    descriptor(
        "AcaciaSsaoFeature",
        "acacia::ssao",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
    descriptor(
        "AcaciaContactShadowFeature",
        "acacia::contact_shadows",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
    descriptor(
        "AcaciaSubsurfaceFeature",
        "acacia::subsurface",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
    descriptor(
        "AcaciaDeferredLightingFeature",
        "acacia::deferred_lighting",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
    descriptor(
        "AcaciaOpaqueFeature",
        "acacia::opaque_unlit",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
    descriptor(
        "AcaciaSkyFeature",
        "acacia::sky",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
    descriptor(
        "AcaciaTransparentFeature",
        "acacia::transparent",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
    descriptor(
        "AcaciaDepthOfFieldFeature",
        "acacia::depth_of_field",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
    descriptor(
        "AcaciaMotionBlurFeature",
        "acacia::motion_blur",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
    descriptor(
        "AcaciaTemporalAntiAliasingFeature",
        "acacia::temporal_aa",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
    descriptor(
        "AcaciaBloomFeature",
        "acacia::bloom",
        SHARED,
        PKG_POST,
        true,
    ),
    descriptor(
        "AcaciaColorGradingFeature",
        "acacia::color_grading",
        SHARED,
        PKG_POST,
        true,
    ),
    descriptor(
        "AcaciaTonemapFeature",
        "acacia::tonemap",
        SHARED,
        PKG_POST,
        true,
    ),
    descriptor(
        "AcaciaAntiAliasingFeature",
        "acacia::anti_aliasing",
        SHARED,
        PKG_POST,
        true,
    ),
    descriptor(
        "AcaciaSpritesFeature",
        "acacia::sprites",
        RENDERER_2D,
        PKG_RENDER2D,
        true,
    ),
    descriptor(
        "AcaciaWorldSpritesFeature",
        "acacia::world_sprites",
        RENDERER_3D,
        PKG_RENDER2D,
        true,
    ),
    descriptor(
        "AcaciaUiWorldSpaceFeature",
        "acacia::ui_world_space",
        SHARED,
        PKG_UI,
        true,
    ),
    descriptor(
        "AcaciaUiScreenCameraFeature",
        "acacia::ui_screen_camera",
        SHARED,
        PKG_UI,
        true,
    ),
    descriptor(
        "AcaciaUiOverlayFeature",
        "acacia::ui_overlay",
        SHARED,
        PKG_UI,
        true,
    ),
    descriptor(
        "AcaciaCompositeFeature",
        "acacia::composite",
        SHARED,
        PKG_POST,
        true,
    ),
    descriptor(
        "AcaciaIndirectDrawFeature",
        "acacia::indirect_draw",
        RENDERER_3D,
        PKG_RENDER3D,
        true,
    ),
];

fn short_type(authored_type: &str) -> &str {
    authored_type
        .strip_prefix("Acacia.Engine.")
        .unwrap_or(authored_type)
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
pub fn authored_feature_descriptor(
    authored_type: &str,
) -> Option<&'static AuthoredFeatureDescriptor> {
    let authored_type = short_type(authored_type);
    FEATURES
        .iter()
        .find(|descriptor| descriptor.authored_type == authored_type)
}

/// The engine package that implements the concrete `RenderFeature` for a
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
) -> Result<Table, String> {
    reject_unknown_fields(descriptor, source)?;
    let mut settings = Table::new();
    match descriptor.authored_type {
        "AcaciaShadowFeature" => {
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
        "AcaciaLightClustersFeature" => {
            insert_u32(&mut settings, source, "tile_size", 16, 1, u32::MAX)?;
            insert_u32(&mut settings, source, "cluster_count_z", 24, 1, u32::MAX)?;
            insert_u32(
                &mut settings,
                source,
                "max_lights_per_cluster",
                64,
                1,
                u32::MAX,
            )?;
        }
        "AcaciaVolumetricFeature" => {
            insert_u32(&mut settings, source, "grid_width", 160, 1, 256)?;
            insert_u32(&mut settings, source, "grid_height", 90, 1, 256)?;
            insert_u32(&mut settings, source, "depth_slices", 64, 1, 256)?;
        }
        "AcaciaContactShadowFeature" => {
            insert_non_negative_f32(&mut settings, source, "length", 0.5)?;
            insert_non_negative_f32(&mut settings, source, "max_distance", 50.0)?;
            insert_non_negative_f32(&mut settings, source, "thickness", 0.1)?;
            insert_u32(&mut settings, source, "steps", 16, 1, 64)?;
            insert_bool(&mut settings, source, "half_resolution", true)?;
        }
        "AcaciaSsaoFeature" => {
            insert_non_negative_f32(&mut settings, source, "radius", 0.5)?;
            insert_non_negative_f32(&mut settings, source, "bias", 0.025)?;
            insert_u32(&mut settings, source, "sample_count", 32, 0, u32::MAX)?;
        }
        "AcaciaDepthOfFieldFeature" => {
            insert_f32_range(&mut settings, source, "max_blur_radius", 0.015, 0.0, 0.1)?;
        }
        "AcaciaMotionBlurFeature" => {
            insert_f32_range(&mut settings, source, "amount", 0.5, 0.0, 1.0)?;
            insert_f32_range(&mut settings, source, "max_blur_radius", 0.05, 0.0, 0.1)?;
            insert_u32(&mut settings, source, "sample_count", 16, 4, 64)?;
        }
        "AcaciaTemporalAntiAliasingFeature" => {
            insert_enum(&mut settings, source, "quality", 1, &[0, 1, 2])?;
            insert_f32_range(&mut settings, source, "sharpness", 0.0, 0.0, 1.0)?;
            insert_f32_range(
                &mut settings,
                source,
                "current_frame_weight",
                0.1,
                0.01,
                1.0,
            )?;
            insert_f32_range(&mut settings, source, "anti_flicker", 0.5, 0.0, 1.0)?;
        }
        "AcaciaBloomFeature" => {
            insert_non_negative_f32(&mut settings, source, "threshold", 1.0)?;
            insert_non_negative_f32(&mut settings, source, "intensity", 0.8)?;
            insert_f32_range(&mut settings, source, "scatter", 0.7, 0.0, 1.0)?;
            insert_u32(&mut settings, source, "max_iterations", 6, 1, u32::MAX)?;
        }
        "AcaciaColorGradingFeature" => {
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
                return Err("setting \"lut\" uses unsupported LUT color grading".to_string());
            }
        }
        "AcaciaAntiAliasingFeature" => {
            insert_enum(&mut settings, source, "mode", 1, &[0, 1])?;
            insert_u32(&mut settings, source, "quality", 2, 0, u32::MAX)?;
            insert_non_negative_f32(&mut settings, source, "sharpness", 0.2)?;
        }
        "AcaciaSkyFeature" => {
            insert_u32(&mut settings, source, "aerial_slices", 32, 1, 128)?;
            insert_enum(&mut settings, source, "environment_update", 0, &[0, 1])?;
            insert_enum(&mut settings, source, "clouds_quality", 0, &[0, 1, 2, 3])?;
        }
        "AcaciaTonemapFeature" => {
            insert_non_negative_f32(&mut settings, source, "contrast", 1.0)?;
        }
        "AcaciaIndirectDrawFeature" => {
            insert_u32(&mut settings, source, "max_draws", 100_000, 1, u32::MAX)?;
            insert_bool(&mut settings, source, "compact_draws", true)?;
        }
        _ => {}
    }
    Ok(settings)
}

fn allowed_fields(authored_type: &str) -> &'static [&'static str] {
    match authored_type {
        "AcaciaShadowFeature" => &[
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
        "AcaciaLightClustersFeature" => &["tile_size", "cluster_count_z", "max_lights_per_cluster"],
        "AcaciaVolumetricFeature" => &["grid_width", "grid_height", "depth_slices"],
        "AcaciaSsaoFeature" => &["radius", "bias", "sample_count"],
        "AcaciaDepthOfFieldFeature" => &["max_blur_radius"],
        "AcaciaMotionBlurFeature" => &["amount", "max_blur_radius", "sample_count"],
        "AcaciaTemporalAntiAliasingFeature" => &[
            "quality",
            "sharpness",
            "current_frame_weight",
            "anti_flicker",
        ],
        "AcaciaContactShadowFeature" => &[
            "length",
            "max_distance",
            "steps",
            "thickness",
            "half_resolution",
        ],
        "AcaciaBloomFeature" => &["threshold", "intensity", "scatter", "max_iterations"],
        "AcaciaColorGradingFeature" => &[
            "mode",
            "post_exposure",
            "contrast",
            "saturation",
            "temperature",
            "tint",
            "lut",
        ],
        "AcaciaAntiAliasingFeature" => &["mode", "quality", "sharpness"],
        "AcaciaSkyFeature" => &["aerial_slices", "environment_update", "clouds_quality"],
        "AcaciaTonemapFeature" => &["contrast"],
        "AcaciaIndirectDrawFeature" => &["max_draws", "compact_draws"],
        _ => &[],
    }
}

fn reject_unknown_fields(
    descriptor: &AuthoredFeatureDescriptor,
    source: &Table,
) -> Result<(), String> {
    let allowed = allowed_fields(descriptor.authored_type);
    for key in source.keys() {
        if matches!(key.as_str(), "type" | "enabled" | "order") || allowed.contains(&key.as_str()) {
            continue;
        }
        return Err(format!(
            "{} has unknown setting \"{key}\"",
            descriptor.authored_type
        ));
    }
    Ok(())
}

fn source_u32(source: &Table, key: &str, default: u32) -> Result<u32, String> {
    let Some(value) = source.get(key) else {
        return Ok(default);
    };
    let Some(value) = value.as_integer() else {
        return Err(format!("setting \"{key}\" must be an unsigned integer"));
    };
    u32::try_from(value).map_err(|_| format!("setting \"{key}\" is outside the u32 range"))
}

fn source_f32(source: &Table, key: &str, default: f32) -> Result<f32, String> {
    let Some(value) = source.get(key) else {
        return Ok(default);
    };
    let value = value
        .as_float()
        .map(|value| value as f32)
        .or_else(|| value.as_integer().map(|value| value as f32))
        .ok_or_else(|| format!("setting \"{key}\" must be a number"))?;
    if !value.is_finite() {
        return Err(format!("setting \"{key}\" must be finite"));
    }
    Ok(value)
}

fn insert_u32(
    out: &mut Table,
    source: &Table,
    key: &str,
    default: u32,
    min: u32,
    max: u32,
) -> Result<(), String> {
    let value = source_u32(source, key, default)?;
    if value < min || value > max {
        return Err(format!("setting \"{key}\" must be between {min} and {max}"));
    }
    out.insert(key.to_string(), Value::Integer(i64::from(value)));
    Ok(())
}

fn insert_enum(
    out: &mut Table,
    source: &Table,
    key: &str,
    default: u32,
    allowed: &[u32],
) -> Result<(), String> {
    let value = source_u32(source, key, default)?;
    if !allowed.contains(&value) {
        return Err(format!("setting \"{key}\" has unsupported value {value}"));
    }
    out.insert(key.to_string(), Value::Integer(i64::from(value)));
    Ok(())
}

fn insert_finite_f32(
    out: &mut Table,
    source: &Table,
    key: &str,
    default: f32,
) -> Result<(), String> {
    let value = source_f32(source, key, default)?;
    out.insert(key.to_string(), Value::Float(f64::from(value)));
    Ok(())
}

fn insert_non_negative_f32(
    out: &mut Table,
    source: &Table,
    key: &str,
    default: f32,
) -> Result<(), String> {
    let value = source_f32(source, key, default)?;
    if value < 0.0 {
        return Err(format!("setting \"{key}\" must be non-negative"));
    }
    out.insert(key.to_string(), Value::Float(f64::from(value)));
    Ok(())
}

fn insert_positive_f32(
    out: &mut Table,
    source: &Table,
    key: &str,
    default: f32,
) -> Result<(), String> {
    let value = source_f32(source, key, default)?;
    if value <= 0.0 {
        return Err(format!("setting \"{key}\" must be greater than zero"));
    }
    out.insert(key.to_string(), Value::Float(f64::from(value)));
    Ok(())
}

fn insert_f32_range(
    out: &mut Table,
    source: &Table,
    key: &str,
    default: f32,
    min: f32,
    max: f32,
) -> Result<(), String> {
    let value = source_f32(source, key, default)?;
    if value < min || value > max {
        return Err(format!("setting \"{key}\" must be between {min} and {max}"));
    }
    out.insert(key.to_string(), Value::Float(f64::from(value)));
    Ok(())
}

fn insert_bool(out: &mut Table, source: &Table, key: &str, default: bool) -> Result<(), String> {
    let value = match source.get(key) {
        Some(value) => value
            .as_bool()
            .ok_or_else(|| format!("setting \"{key}\" must be a boolean"))?,
        None => default,
    };
    out.insert(key.to_string(), Value::Boolean(value));
    Ok(())
}

#[cfg(test)]
#[path = "../tests/config/catalog/mod.rs"]
mod tests;
