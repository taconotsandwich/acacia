use std::collections::BTreeMap;

use acacia_asset::{AssetRegistryError, ImporterSettings};
use acacia_core::{MaterialPipelineKind, TextureColorSpace};

use crate::{
    CubicSplineMode, LightmapUVImportSettings, LodSettings, MaterialSettingsFile, ModelImportCapabilities,
    ModelImportSettings,
};

const DEFAULT_ANIMATION_SAMPLE_RATE: f32 = 30.0;
const DEFAULT_LOD_ERROR: f32 = 0.02;
const DEFAULT_LOD_RATIOS: [f32; 2] = [0.5, 0.25];
const DEFAULT_LOD_THRESHOLDS: [f32; 2] = [0.4, 0.15];

pub fn decode_model_import_settings(
    settings: &ImporterSettings,
    capabilities: ModelImportCapabilities,
) -> Result<ModelImportSettings, AssetRegistryError> {
    let settings = crate::model_import_settings_schema(capabilities).materialize_optional_defaults(settings)?;
    let values = settings.values();
    let decoded = ModelImportSettings {
        lightmap_uvs: LightmapUVImportSettings {
            generate_lightmap_uvs: read_boolean(values, "generate_lightmap_uvs")?,
            padding_texels: read_u32(values, "lightmap_uv_padding")?,
            resolution: read_u32(values, "lightmap_uv_resolution")?,
        },
        generate_node: read_boolean(values, "generate_node")?,
        import_materials: read_boolean(values, "import_materials")?,
        import_animations: read_boolean(values, "import_animations")?,
        import_skinning: read_boolean(values, "import_skinning")?,
        import_morphs: read_boolean(values, "import_morphs")?,
        animation_sample_rate: read_float(values, "animation_sample_rate")?,
        animation_loop: read_boolean(values, "animation_loop")?,
        #[cfg(feature = "animation")]
        animation_compression: crate::compression_settings::decode(values.get("animation_compression"))?,
        #[cfg(feature = "animation")]
        animation_streaming: crate::compression_settings::decode_streaming(values.get("animation_streaming"))?,
        scale: read_float(values, "scale")?,
        flip_uv_v: read_boolean(values, "flip_uv_v")?,
        material_pipeline: decode_material_pipeline(read_string(values, "material_pipeline")?)?,
        cubic_spline: decode_cubic_spline(read_string(values, "cubic_spline")?)?,
        texture_color_space: decode_texture_color_space(read_string(values, "texture_color_space")?)?,
        textures: decode_texture_overrides(read_table(values, "textures")?)?,
        materials: decode_material_overrides(read_table(values, "materials")?)?,
        morph_bindings: decode_morph_binding_overrides(read_table(values, "morph_bindings")?)?,
        lod: decode_lod(read_table(values, "lod")?)?,
    };
    validate_model_settings(&decoded, capabilities)?;
    Ok(decoded)
}

#[must_use]
pub fn canonical_model_texture_reference(reference: &str) -> String {
    reference.trim().replace('\\', "/")
}

fn decode_texture_overrides(
    values: &BTreeMap<String, acacia_binary::Value>,
) -> Result<BTreeMap<String, String>, AssetRegistryError> {
    let mut decoded = BTreeMap::new();
    let mut origins = BTreeMap::<String, String>::new();
    for (source_reference, value) in values {
        let canonical = canonical_model_texture_reference(source_reference);
        if canonical.is_empty() {
            return Err(invalid_setting("$.textures", "texture reference key must not be empty"));
        }
        if let Some(previous) = origins.insert(canonical.clone(), source_reference.clone()) {
            return Err(invalid_setting(
                "$.textures",
                &format!(
                    "texture reference keys '{previous}' and '{source_reference}' normalize to \
                     the same key '{canonical}'"
                ),
            ));
        }
        let asset_reference = value
            .as_str()
            .ok_or_else(|| invalid_setting("$.textures", "expected string"))?
            .trim();
        if asset_reference.is_empty() {
            return Err(invalid_setting(
                &format!("$.textures.{source_reference}"),
                "asset reference must not be empty",
            ));
        }
        decoded.insert(canonical, asset_reference.to_owned());
    }
    Ok(decoded)
}

/// Node name -> explicit generated class name. Both sides are trimmed and must
/// be non-empty; the class name is held to the C# identifier rules at emit
/// time, where a derived name is checked the same way.
fn decode_morph_binding_overrides(
    values: &BTreeMap<String, acacia_binary::Value>,
) -> Result<BTreeMap<String, String>, AssetRegistryError> {
    let mut decoded = BTreeMap::new();
    for (source_node_name, value) in values {
        let node_name = source_node_name.trim();
        if node_name.is_empty() {
            return Err(invalid_setting("$.morph_bindings", "node name key must not be empty"));
        }
        let class_name = value
            .as_str()
            .ok_or_else(|| invalid_setting("$.morph_bindings", "expected string"))?
            .trim();
        if class_name.is_empty() {
            return Err(invalid_setting(
                &format!("$.morph_bindings.{source_node_name}"),
                "class name must not be empty",
            ));
        }
        if decoded.insert(node_name.to_owned(), class_name.to_owned()).is_some() {
            return Err(invalid_setting(
                "$.morph_bindings",
                &format!("node name '{node_name}' is bound twice"),
            ));
        }
    }
    Ok(decoded)
}

fn decode_material_overrides(
    values: &BTreeMap<String, acacia_binary::Value>,
) -> Result<BTreeMap<String, MaterialSettingsFile>, AssetRegistryError> {
    values
        .iter()
        .map(|(name, value)| {
            let fields = value
                .as_table()
                .ok_or_else(|| invalid_setting("$.materials", "expected object"))?;
            Ok((name.clone(), decode_material_settings(name, fields)?))
        })
        .collect()
}

fn decode_material_settings(
    name: &str,
    values: &BTreeMap<String, acacia_binary::Value>,
) -> Result<MaterialSettingsFile, AssetRegistryError> {
    let path = format!("$.materials.{name}");
    let alpha_mode = read_string(values, "alpha_mode")?.trim().to_owned();
    validate_alpha_mode(&path, &alpha_mode)?;
    Ok(MaterialSettingsFile {
        base_color: color_array(values, "base_color", &path)?,
        alpha_mode,
        metallic: read_float(values, "metallic")?,
        roughness: read_float(values, "roughness")?,
        emissive_color: fixed_float_array(values, "emissive_color", &path)?,
        emissive_strength: read_float(values, "emissive_strength")?,
        tiling: fixed_float_array(values, "tiling", &path)?,
        offset: fixed_float_array(values, "offset", &path)?,
        albedo_texture: read_optional_reference(values, "albedo_texture")?,
        normal_texture: read_optional_reference(values, "normal_texture")?,
        shade_texture: read_optional_reference(values, "shade_texture")?,
        shade_mask_texture: read_optional_reference(values, "shade_mask_texture")?,
        matcap_texture: read_optional_reference(values, "matcap_texture")?,
        matcap_mask_texture: read_optional_reference(values, "matcap_mask_texture")?,
        rim_mask_texture: read_optional_reference(values, "rim_mask_texture")?,
        outline_mask_texture: read_optional_reference(values, "outline_mask_texture")?,
        metallic_roughness_texture: read_optional_reference(values, "metallic_roughness_texture")?,
        occlusion_texture: read_optional_reference(values, "occlusion_texture")?,
        emissive_texture: read_optional_reference(values, "emissive_texture")?,
        alpha_texture: read_optional_reference(values, "alpha_texture")?,
        shade_color: color_array(values, "shade_color", &path)?,
        rim_color: color_array(values, "rim_color", &path)?,
        outline_color: color_array(values, "outline_color", &path)?,
        shadow_strength: read_float(values, "shadow_strength")?,
        shadow_threshold: read_float(values, "shadow_threshold")?,
        shadow_softness: read_float(values, "shadow_softness")?,
        matcap_strength: read_float(values, "matcap_strength")?,
        rim_strength: read_float(values, "rim_strength")?,
        rim_width: read_float(values, "rim_width")?,
        outline_width: read_float(values, "outline_width")?,
        double_sided: read_boolean(values, "double_sided")?,
    })
}

fn decode_lod(values: &BTreeMap<String, acacia_binary::Value>) -> Result<LodSettings, AssetRegistryError> {
    Ok(LodSettings {
        enabled: read_boolean(values, "enabled")?,
        target_ratios: read_float_array(values, "target_ratios")?,
        target_error: read_float(values, "target_error")?,
        screen_thresholds: read_float_array(values, "screen_thresholds")?,
    })
}

fn validate_model_settings(
    settings: &ModelImportSettings,
    capabilities: ModelImportCapabilities,
) -> Result<(), AssetRegistryError> {
    validate_capabilities(settings, capabilities)?;
    validate_lod(&settings.lod)?;
    if settings.lightmap_uvs.padding_texels >= settings.lightmap_uvs.resolution / 2 {
        return Err(invalid_setting(
            "$.lightmap_uv_padding",
            "padding must be less than half the lightmap UV resolution",
        ));
    }
    #[cfg(feature = "animation")]
    if !settings.import_animations && settings.animation_streaming.enabled {
        return Err(invalid_setting(
            "$.animation_streaming",
            "disabled animation cannot stream clips",
        ));
    }
    #[cfg(feature = "animation")]
    if !settings.import_animations
        && settings.animation_compression != acacia_animation3d::ClipCompressionSettings::default()
    {
        return Err(invalid_setting(
            "$.animation_compression",
            "disabled animation requires default compression settings",
        ));
    }
    if !settings.import_animations
        && (settings.animation_sample_rate != DEFAULT_ANIMATION_SAMPLE_RATE
            || settings.animation_loop
            || settings.cubic_spline != CubicSplineMode::Resample)
    {
        return Err(invalid_setting(
            "$.import_animations",
            "disabled animation requires the canonical animation defaults",
        ));
    }
    if !settings.import_materials
        && (settings.material_pipeline != MaterialPipelineKind::Pbr
            || settings.texture_color_space.is_some()
            || !settings.textures.is_empty()
            || !settings.materials.is_empty())
    {
        return Err(invalid_setting(
            "$.import_materials",
            "disabled material import requires canonical empty material settings",
        ));
    }
    if !settings.import_morphs && !settings.morph_bindings.is_empty() {
        return Err(invalid_setting(
            "$.import_morphs",
            "disabled morph import requires empty morph binding overrides",
        ));
    }
    if !settings.lod.enabled
        && (settings.lod.target_ratios != DEFAULT_LOD_RATIOS
            || settings.lod.target_error != DEFAULT_LOD_ERROR
            || settings.lod.screen_thresholds != DEFAULT_LOD_THRESHOLDS)
    {
        return Err(invalid_setting(
            "$.lod",
            "disabled LOD generation requires canonical LOD defaults",
        ));
    }
    Ok(())
}

fn validate_capabilities(
    settings: &ModelImportSettings,
    capabilities: ModelImportCapabilities,
) -> Result<(), AssetRegistryError> {
    if !capabilities.animation() && (settings.import_animations || settings.import_skinning || settings.import_morphs) {
        return Err(invalid_setting(
            "$",
            &format!(
                "{} importer does not support animation, skinning, or morph settings",
                capabilities.format_name()
            ),
        ));
    }
    if !capabilities.cubic_spline() && settings.cubic_spline != CubicSplineMode::Resample {
        return Err(invalid_setting(
            "$.cubic_spline",
            &format!(
                "{} importer does not support cubic-spline keyframes",
                capabilities.format_name()
            ),
        ));
    }
    if !capabilities.lod() && settings.lod.enabled {
        return Err(invalid_setting(
            "$.lod.enabled",
            &format!(
                "{} importer was built without mesh LOD support",
                capabilities.format_name()
            ),
        ));
    }
    Ok(())
}

fn validate_lod(lod: &LodSettings) -> Result<(), AssetRegistryError> {
    if lod.target_ratios.len() != lod.screen_thresholds.len() {
        return Err(invalid_setting(
            "$.lod",
            "target_ratios and screen_thresholds must have identical lengths",
        ));
    }
    if lod.enabled && lod.target_ratios.is_empty() {
        return Err(invalid_setting(
            "$.lod.target_ratios",
            "enabled LOD generation requires at least one level",
        ));
    }
    validate_strictly_decreasing_unit_interval("$.lod.target_ratios", &lod.target_ratios)?;
    validate_strictly_decreasing_unit_interval("$.lod.screen_thresholds", &lod.screen_thresholds)?;
    if !lod.target_error.is_finite() || lod.target_error <= 0.0 {
        return Err(invalid_setting("$.lod.target_error", "must be positive and finite"));
    }
    Ok(())
}

fn validate_strictly_decreasing_unit_interval(path: &str, values: &[f32]) -> Result<(), AssetRegistryError> {
    if values
        .iter()
        .any(|value| !value.is_finite() || *value <= 0.0 || *value >= 1.0)
    {
        return Err(invalid_setting(path, "values must be finite and inside (0, 1)"));
    }
    if values.windows(2).any(|pair| pair[0] <= pair[1]) {
        return Err(invalid_setting(path, "values must be strictly decreasing"));
    }
    Ok(())
}

fn decode_material_pipeline(value: &str) -> Result<MaterialPipelineKind, AssetRegistryError> {
    match value {
        "pbr" => Ok(MaterialPipelineKind::Pbr),
        "unlit" => Ok(MaterialPipelineKind::Unlit),
        "stylized" => Ok(MaterialPipelineKind::Stylized),
        value => Err(invalid_setting("$.material_pipeline", value)),
    }
}

fn decode_cubic_spline(value: &str) -> Result<CubicSplineMode, AssetRegistryError> {
    match value {
        "resample" => Ok(CubicSplineMode::Resample),
        "keyframes" => Ok(CubicSplineMode::Keyframes),
        value => Err(invalid_setting("$.cubic_spline", value)),
    }
}

fn decode_texture_color_space(value: &str) -> Result<Option<TextureColorSpace>, AssetRegistryError> {
    match value {
        "auto" => Ok(None),
        "srgb" => Ok(Some(TextureColorSpace::Srgb)),
        "linear" => Ok(Some(TextureColorSpace::Linear)),
        value => Err(invalid_setting("$.texture_color_space", value)),
    }
}

fn validate_alpha_mode(path: &str, value: &str) -> Result<(), AssetRegistryError> {
    if value == "opaque" || value == "blend" {
        return Ok(());
    }
    if let Some(threshold) = value.strip_prefix("cutoff:") {
        let threshold = threshold.parse::<f32>().map_err(|error| {
            invalid_setting(
                &format!("{path}.alpha_mode"),
                &format!("invalid cutoff threshold: {error}"),
            )
        })?;
        if threshold.is_finite() && (0.0..=1.0).contains(&threshold) {
            return Ok(());
        }
    }
    Err(invalid_setting(
        &format!("{path}.alpha_mode"),
        "expected 'opaque', 'blend', or 'cutoff:<0..1>'",
    ))
}

fn read_optional_reference(
    values: &BTreeMap<String, acacia_binary::Value>,
    key: &str,
) -> Result<Option<String>, AssetRegistryError> {
    let Some(value) = values.get(key) else {
        return Ok(None);
    };
    let value = value
        .as_str()
        .ok_or_else(|| invalid_setting(&format!("$.{key}"), "expected string"))?
        .trim();
    Ok((!value.is_empty()).then(|| value.to_owned()))
}

fn read_boolean(values: &BTreeMap<String, acacia_binary::Value>, key: &str) -> Result<bool, AssetRegistryError> {
    values
        .get(key)
        .and_then(acacia_binary::Value::as_bool)
        .ok_or_else(|| invalid_setting(&format!("$.{key}"), "expected boolean"))
}

fn read_u32(values: &BTreeMap<String, acacia_binary::Value>, key: &str) -> Result<u32, AssetRegistryError> {
    values
        .get(key)
        .and_then(acacia_binary::Value::as_integer)
        .and_then(|value| u32::try_from(value).ok())
        .ok_or_else(|| invalid_setting(&format!("$.{key}"), "expected nonnegative integer"))
}

fn read_float(values: &BTreeMap<String, acacia_binary::Value>, key: &str) -> Result<f32, AssetRegistryError> {
    values
        .get(key)
        .and_then(acacia_binary::Value::as_float)
        .and_then(|value| {
            let value = value as f32;
            value.is_finite().then_some(value)
        })
        .ok_or_else(|| invalid_setting(&format!("$.{key}"), "expected finite f32"))
}

fn read_string<'a>(
    values: &'a BTreeMap<String, acacia_binary::Value>,
    key: &str,
) -> Result<&'a str, AssetRegistryError> {
    values
        .get(key)
        .and_then(acacia_binary::Value::as_str)
        .ok_or_else(|| invalid_setting(&format!("$.{key}"), "expected string"))
}

fn read_table<'a>(
    values: &'a BTreeMap<String, acacia_binary::Value>,
    key: &str,
) -> Result<&'a BTreeMap<String, acacia_binary::Value>, AssetRegistryError> {
    values
        .get(key)
        .and_then(acacia_binary::Value::as_table)
        .ok_or_else(|| invalid_setting(&format!("$.{key}"), "expected object"))
}

fn read_float_array(
    values: &BTreeMap<String, acacia_binary::Value>,
    key: &str,
) -> Result<Vec<f32>, AssetRegistryError> {
    values
        .get(key)
        .and_then(acacia_binary::Value::as_array)
        .ok_or_else(|| invalid_setting(&format!("$.{key}"), "expected float array"))?
        .iter()
        .map(|value| {
            value
                .as_float()
                .and_then(|value| {
                    let value = value as f32;
                    value.is_finite().then_some(value)
                })
                .ok_or_else(|| invalid_setting(&format!("$.{key}"), "expected finite f32 array"))
        })
        .collect()
}

fn color_array(
    values: &BTreeMap<String, acacia_binary::Value>,
    key: &str,
    parent_path: &str,
) -> Result<acacia_core::Color, AssetRegistryError> {
    let [r, g, b, a] = fixed_float_array(values, key, parent_path)?;
    acacia_core::Color::try_new(r, g, b, a)
        .ok_or_else(|| invalid_setting(&format!("{parent_path}.{key}"), "expected color channels in 0..=1"))
}

fn fixed_float_array<const N: usize>(
    values: &BTreeMap<String, acacia_binary::Value>,
    key: &str,
    parent_path: &str,
) -> Result<[f32; N], AssetRegistryError> {
    let values = read_float_array(values, key)?;
    values.try_into().map_err(|values: Vec<f32>| {
        invalid_setting(
            &format!("{parent_path}.{key}"),
            &format!("expected {N} floats, got {}", values.len()),
        )
    })
}

fn invalid_setting(path: &str, reason: &str) -> AssetRegistryError {
    AssetRegistryError::Import(format!("invalid model importer setting {path}: {reason}"))
}

#[cfg(test)]
#[path = "tests/settings_decode/mod.rs"]
mod tests;
