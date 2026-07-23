use acacia_binary::{Table, Value};

/// Which renderer shape a compiled config targets. Chooses the canonical feature
/// ranks the additive merge positions absent features by, and gates the concrete
/// feature built for context-sensitive ids (e.g. `acacia::ui_overlay`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RendererContext {
    Standard,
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
    pub replacement_supported: bool,
}

const fn descriptor(
    authored_type: &'static str,
    feature_id: &'static str,
    domain: AuthoredFeatureDomain,
    replacement_supported: bool,
) -> AuthoredFeatureDescriptor {
    AuthoredFeatureDescriptor {
        authored_type,
        feature_id,
        domain,
        replacement_supported,
    }
}

const SHARED: AuthoredFeatureDomain = AuthoredFeatureDomain::Shared;
const RENDERER_2D: AuthoredFeatureDomain = AuthoredFeatureDomain::Renderer2D;
const RENDERER_3D: AuthoredFeatureDomain = AuthoredFeatureDomain::Renderer3D;

const FEATURES: &[AuthoredFeatureDescriptor] = &[
    descriptor(
        "AcaciaShadowFeature",
        "acacia::shadow_csm",
        RENDERER_3D,
        true,
    ),
    descriptor(
        "AcaciaForwardPlusLightingFeature",
        "acacia::forward_plus_lighting",
        RENDERER_3D,
        true,
    ),
    descriptor("AcaciaGBufferFeature", "acacia::gbuffer", RENDERER_3D, true),
    descriptor(
        "AcaciaDepthCopyFeature",
        "acacia::depth_copy",
        RENDERER_3D,
        true,
    ),
    descriptor("AcaciaDecalFeature", "acacia::decals", RENDERER_3D, true),
    descriptor("AcaciaSsaoFeature", "acacia::ssao", RENDERER_3D, true),
    descriptor(
        "AcaciaDeferredLightingFeature",
        "acacia::deferred_lighting",
        RENDERER_3D,
        true,
    ),
    descriptor(
        "AcaciaOpaqueFeature",
        "acacia::opaque_unlit",
        RENDERER_3D,
        true,
    ),
    descriptor("AcaciaSkyboxFeature", "acacia::skybox", RENDERER_3D, true),
    descriptor(
        "AcaciaTransparentFeature",
        "acacia::transparent",
        RENDERER_3D,
        true,
    ),
    descriptor("AcaciaBloomFeature", "acacia::bloom", SHARED, true),
    descriptor(
        "AcaciaColorGradingFeature",
        "acacia::color_grading",
        SHARED,
        true,
    ),
    descriptor("AcaciaTonemapFeature", "acacia::tonemap", SHARED, true),
    descriptor(
        "AcaciaAntiAliasingFeature",
        "acacia::anti_aliasing",
        SHARED,
        true,
    ),
    descriptor(
        "AcaciaRender2DFeature",
        "acacia::render2d",
        RENDERER_2D,
        true,
    ),
    descriptor(
        "AcaciaUiWorldSpaceFeature",
        "acacia::ui_world_space",
        SHARED,
        true,
    ),
    descriptor(
        "AcaciaUiScreenCameraFeature",
        "acacia::ui_screen_camera",
        SHARED,
        true,
    ),
    descriptor("AcaciaUiOverlayFeature", "acacia::ui_overlay", SHARED, true),
    descriptor("AcaciaCompositeFeature", "acacia::composite", SHARED, true),
    descriptor(
        "AcaciaIndirectDrawFeature",
        "acacia::indirect_draw",
        RENDERER_3D,
        true,
    ),
];

fn short_type(authored_type: &str) -> &str {
    authored_type
        .strip_prefix("Acacia.Engine.")
        .unwrap_or(authored_type)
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
            insert_u32(&mut settings, source, "filter_radius", 1, 0, 2)?;
            insert_f32_range(&mut settings, source, "cascade_split_lambda", 0.5, 0.0, 1.0)?;
            insert_enum(&mut settings, source, "quality", 1, &[0, 1, 2, 3])?;
        }
        "AcaciaForwardPlusLightingFeature" => {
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
        "AcaciaSsaoFeature" => {
            insert_non_negative_f32(&mut settings, source, "radius", 0.5)?;
            insert_non_negative_f32(&mut settings, source, "bias", 0.025)?;
            insert_u32(&mut settings, source, "sample_count", 32, 0, u32::MAX)?;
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
        "AcaciaSkyboxFeature" => normalize_skybox(&mut settings, source)?,
        "AcaciaTonemapFeature" => {
            insert_non_negative_f32(&mut settings, source, "exposure", 1.0)?;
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
            "filter_radius",
            "cascade_split_lambda",
            "quality",
        ],
        "AcaciaForwardPlusLightingFeature" => {
            &["tile_size", "cluster_count_z", "max_lights_per_cluster"]
        }
        "AcaciaSsaoFeature" => &["radius", "bias", "sample_count"],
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
        "AcaciaSkyboxFeature" => &[
            "face_px",
            "face_nx",
            "face_py",
            "face_ny",
            "face_pz",
            "face_nz",
            "intensity",
        ],
        "AcaciaTonemapFeature" => &["exposure", "contrast"],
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

fn normalize_skybox(out: &mut Table, source: &Table) -> Result<(), String> {
    const FACES: [&str; 6] = [
        "face_px", "face_nx", "face_py", "face_ny", "face_pz", "face_nz",
    ];
    insert_non_negative_f32(out, source, "intensity", 1.0)?;
    let faces = FACES
        .iter()
        .map(|key| match source.get(*key) {
            Some(Value::String(value)) => Ok(value.clone()),
            Some(_) => Err(format!("setting \"{key}\" must be a string")),
            None => Ok(String::new()),
        })
        .collect::<Result<Vec<_>, _>>()?;
    if faces.iter().any(|face| !face.is_empty()) && faces.iter().any(String::is_empty) {
        return Err("skybox cubemap needs all six faces when any face is set".to_string());
    }
    for (key, value) in FACES.into_iter().zip(faces) {
        out.insert(key.to_string(), Value::String(value));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The canonical native-backed feature set the build-time compiler resolves,
    /// as `(managed authored type, engine feature id)` pairs. The managed side
    /// asserts the identical set from the other direction (its concrete feature
    /// classes and their `IsNativeBacked` flags) in the C# test
    /// `AcaciaRendererFeatureAssets_ExposeBuiltInFeatureIds`
    /// (dotnet/Acacia/Engine/Tests/ProjectSettingsTests.RendererFeatures.cs).
    /// Adding a native feature means updating both sides; whichever drifts fails.
    const CANONICAL: &[(&str, &str)] = &[
        ("AcaciaShadowFeature", "acacia::shadow_csm"),
        (
            "AcaciaForwardPlusLightingFeature",
            "acacia::forward_plus_lighting",
        ),
        ("AcaciaGBufferFeature", "acacia::gbuffer"),
        ("AcaciaDepthCopyFeature", "acacia::depth_copy"),
        ("AcaciaDecalFeature", "acacia::decals"),
        ("AcaciaSsaoFeature", "acacia::ssao"),
        ("AcaciaDeferredLightingFeature", "acacia::deferred_lighting"),
        ("AcaciaOpaqueFeature", "acacia::opaque_unlit"),
        ("AcaciaSkyboxFeature", "acacia::skybox"),
        ("AcaciaTransparentFeature", "acacia::transparent"),
        ("AcaciaBloomFeature", "acacia::bloom"),
        ("AcaciaColorGradingFeature", "acacia::color_grading"),
        ("AcaciaTonemapFeature", "acacia::tonemap"),
        ("AcaciaAntiAliasingFeature", "acacia::anti_aliasing"),
        ("AcaciaRender2DFeature", "acacia::render2d"),
        ("AcaciaUiWorldSpaceFeature", "acacia::ui_world_space"),
        ("AcaciaUiScreenCameraFeature", "acacia::ui_screen_camera"),
        ("AcaciaUiOverlayFeature", "acacia::ui_overlay"),
        ("AcaciaCompositeFeature", "acacia::composite"),
        ("AcaciaIndirectDrawFeature", "acacia::indirect_draw"),
    ];

    fn sorted<T: Clone + Ord>(mut values: Vec<T>) -> Vec<T> {
        values.sort();
        values
    }

    #[test]
    fn catalog_matches_canonical_native_backed_set() {
        let actual = sorted(
            FEATURES
                .iter()
                .map(|feature| (feature.authored_type, feature.feature_id))
                .collect(),
        );
        let expected = sorted(CANONICAL.to_vec());
        assert_eq!(actual, expected);
    }

    #[test]
    fn catalog_entries_are_unique() {
        let mut types = sorted(FEATURES.iter().map(|f| f.authored_type).collect());
        let mut ids = sorted(FEATURES.iter().map(|f| f.feature_id).collect());
        let type_count = types.len();
        let id_count = ids.len();
        types.dedup();
        ids.dedup();
        assert_eq!(
            types.len(),
            type_count,
            "duplicate authored type in catalog"
        );
        assert_eq!(ids.len(), id_count, "duplicate feature id in catalog");
    }

    #[test]
    fn every_descriptor_normalizes_default_settings() {
        // Each catalog entry the compiler may encounter must yield valid default
        // settings from an empty authored source, so an authored feature with no
        // overrides bakes cleanly.
        for feature in FEATURES {
            normalize_feature_settings(feature, &Table::new()).unwrap_or_else(|error| {
                panic!(
                    "{} failed to normalize defaults: {error}",
                    feature.authored_type
                )
            });
        }
    }

    #[test]
    fn lookup_resolves_fully_qualified_managed_type() {
        let descriptor = authored_feature_descriptor("Acacia.Engine.AcaciaGBufferFeature")
            .expect("fully qualified managed type resolves");
        assert_eq!(descriptor.feature_id, "acacia::gbuffer");
    }
}
