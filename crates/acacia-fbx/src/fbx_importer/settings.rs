use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{AssetRegistryError, ImportContext};
use acacia_core::AssetId;
use serde::Deserialize;

pub fn fbx_import_settings_path(path: &Path) -> PathBuf {
    path.with_extension("fbximport")
}

#[derive(Debug, Deserialize)]
struct FbxImportSettingsFile {
    #[serde(default = "default_true")]
    generate_node: bool,
    #[serde(default = "default_true")]
    import_materials: bool,
    #[serde(default = "default_true")]
    import_animations: bool,
    #[serde(default = "default_true")]
    import_skinning: bool,
    #[serde(default = "default_true")]
    import_morphs: bool,
    #[serde(default = "default_sample_rate")]
    animation_sample_rate: f32,
    #[serde(default)]
    animation_loop: bool,
    #[serde(default = "default_scale")]
    scale: f32,
    #[serde(default)]
    flip_uv_v: bool,
    #[serde(default = "default_material_pipeline")]
    material_pipeline: String,
    #[serde(default)]
    textures: HashMap<String, String>,
    #[serde(default)]
    materials: HashMap<String, MaterialSettingsFile>,
}

#[derive(Debug, Default, Deserialize)]
struct MaterialSettingsFile {
    base_color: Option<[f32; 4]>,
    alpha_mode: Option<String>,
    metallic: Option<f32>,
    roughness: Option<f32>,
    emissive_color: Option<[f32; 3]>,
    emissive_strength: Option<f32>,
    tiling: Option<[f32; 2]>,
    offset: Option<[f32; 2]>,
    albedo_texture: Option<String>,
    normal_texture: Option<String>,
    shade_texture: Option<String>,
    shade_mask_texture: Option<String>,
    matcap_texture: Option<String>,
    matcap_mask_texture: Option<String>,
    metallic_roughness_texture: Option<String>,
    occlusion_texture: Option<String>,
    emissive_texture: Option<String>,
    alpha_texture: Option<String>,
    shade_color: Option<[f32; 4]>,
    rim_color: Option<[f32; 4]>,
    outline_color: Option<[f32; 4]>,
    shadow_strength: Option<f32>,
    shadow_threshold: Option<f32>,
    shadow_softness: Option<f32>,
    matcap_strength: Option<f32>,
    rim_strength: Option<f32>,
    rim_width: Option<f32>,
    outline_width: Option<f32>,
    double_sided: Option<bool>,
}

impl Default for FbxImportSettingsFile {
    fn default() -> Self {
        Self {
            generate_node: true,
            import_materials: true,
            import_animations: true,
            import_skinning: true,
            import_morphs: true,
            animation_sample_rate: 30.0,
            animation_loop: false,
            scale: 1.0,
            flip_uv_v: false,
            material_pipeline: default_material_pipeline(),
            textures: HashMap::new(),
            materials: HashMap::new(),
        }
    }
}

#[derive(Debug)]
pub(super) struct FbxImportSettings {
    pub(super) generate_node: bool,
    pub(super) import_materials: bool,
    pub(super) import_animations: bool,
    pub(super) import_skinning: bool,
    pub(super) import_morphs: bool,
    pub(super) animation_sample_rate: f32,
    pub(super) animation_loop: bool,
    pub(super) scale: f32,
    pub(super) flip_uv_v: bool,
    pub(super) material_pipeline: FbxMaterialPipeline,
    pub(super) textures: HashMap<String, AssetId>,
    pub(super) materials: HashMap<String, MaterialSettings>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FbxMaterialPipeline {
    Pbr,
    Unlit,
    Stylized,
}

#[derive(Debug, Default, Clone)]
pub(super) struct MaterialSettings {
    pub(super) base_color: Option<[f32; 4]>,
    pub(super) alpha_mode: Option<String>,
    pub(super) metallic: Option<f32>,
    pub(super) roughness: Option<f32>,
    pub(super) emissive_color: Option<[f32; 3]>,
    pub(super) emissive_strength: Option<f32>,
    pub(super) tiling: Option<[f32; 2]>,
    pub(super) offset: Option<[f32; 2]>,
    pub(super) albedo_texture: Option<AssetId>,
    pub(super) normal_texture: Option<AssetId>,
    pub(super) shade_texture: Option<AssetId>,
    pub(super) shade_mask_texture: Option<AssetId>,
    pub(super) matcap_texture: Option<AssetId>,
    pub(super) matcap_mask_texture: Option<AssetId>,
    pub(super) metallic_roughness_texture: Option<AssetId>,
    pub(super) occlusion_texture: Option<AssetId>,
    pub(super) emissive_texture: Option<AssetId>,
    pub(super) alpha_texture: Option<AssetId>,
    pub(super) shade_color: Option<[f32; 4]>,
    pub(super) rim_color: Option<[f32; 4]>,
    pub(super) outline_color: Option<[f32; 4]>,
    pub(super) shadow_strength: Option<f32>,
    pub(super) shadow_threshold: Option<f32>,
    pub(super) shadow_softness: Option<f32>,
    pub(super) matcap_strength: Option<f32>,
    pub(super) rim_strength: Option<f32>,
    pub(super) rim_width: Option<f32>,
    pub(super) outline_width: Option<f32>,
    pub(super) double_sided: Option<bool>,
}

impl FbxImportSettings {
    pub(super) fn load(
        source_path: &Path,
        ctx: &ImportContext,
    ) -> Result<Self, AssetRegistryError> {
        let path = fbx_import_settings_path(source_path);
        let raw = if path.exists() {
            let text = fs::read_to_string(&path)?;
            toml::from_str::<FbxImportSettingsFile>(&text).map_err(|err| {
                AssetRegistryError::Import(format!(
                    "invalid FBX import settings {}: {err}",
                    path.display()
                ))
            })?
        } else {
            FbxImportSettingsFile::default()
        };

        let scale = if raw.scale.is_finite() && raw.scale > 0.0 {
            raw.scale
        } else {
            return Err(AssetRegistryError::Import(format!(
                "FBX import scale must be positive and finite: {}",
                raw.scale
            )));
        };
        let animation_sample_rate =
            if raw.animation_sample_rate.is_finite() && raw.animation_sample_rate > 0.0 {
                raw.animation_sample_rate
            } else {
                return Err(AssetRegistryError::Import(format!(
                    "FBX animation_sample_rate must be positive and finite: {}",
                    raw.animation_sample_rate
                )));
            };
        let material_pipeline = parse_material_pipeline(&raw.material_pipeline)?;

        let mut textures = HashMap::new();
        for (key, value) in raw.textures {
            let asset_id = resolve_import_asset_reference(
                ctx,
                &format!("FBX texture reference '{key}'"),
                "texture",
                &value,
            )?;
            let normalized = normalize_texture_reference(&key);
            textures.insert(normalized.clone(), asset_id);
            if let Some(file_name) = Path::new(&normalized)
                .file_name()
                .and_then(|name| name.to_str())
            {
                textures.entry(file_name.to_string()).or_insert(asset_id);
            }
        }

        let mut materials = HashMap::new();
        for (key, value) in raw.materials {
            let normalized = normalize_material_key(&key);
            validate_material_override(&key, &value)?;
            let settings = MaterialSettings {
                base_color: value.base_color,
                alpha_mode: value.alpha_mode,
                metallic: value.metallic,
                roughness: value.roughness,
                emissive_color: value.emissive_color,
                emissive_strength: value.emissive_strength,
                tiling: value.tiling,
                offset: value.offset,
                albedo_texture: parse_optional_asset_reference(
                    ctx,
                    &key,
                    "albedo_texture",
                    value.albedo_texture,
                )?,
                normal_texture: parse_optional_asset_reference(
                    ctx,
                    &key,
                    "normal_texture",
                    value.normal_texture,
                )?,
                shade_texture: parse_optional_asset_reference(
                    ctx,
                    &key,
                    "shade_texture",
                    value.shade_texture,
                )?,
                shade_mask_texture: parse_optional_asset_reference(
                    ctx,
                    &key,
                    "shade_mask_texture",
                    value.shade_mask_texture,
                )?,
                matcap_texture: parse_optional_asset_reference(
                    ctx,
                    &key,
                    "matcap_texture",
                    value.matcap_texture,
                )?,
                matcap_mask_texture: parse_optional_asset_reference(
                    ctx,
                    &key,
                    "matcap_mask_texture",
                    value.matcap_mask_texture,
                )?,
                metallic_roughness_texture: parse_optional_asset_reference(
                    ctx,
                    &key,
                    "metallic_roughness_texture",
                    value.metallic_roughness_texture,
                )?,
                occlusion_texture: parse_optional_asset_reference(
                    ctx,
                    &key,
                    "occlusion_texture",
                    value.occlusion_texture,
                )?,
                emissive_texture: parse_optional_asset_reference(
                    ctx,
                    &key,
                    "emissive_texture",
                    value.emissive_texture,
                )?,
                alpha_texture: parse_optional_asset_reference(
                    ctx,
                    &key,
                    "alpha_texture",
                    value.alpha_texture,
                )?,
                shade_color: value.shade_color,
                rim_color: value.rim_color,
                outline_color: value.outline_color,
                shadow_strength: value.shadow_strength,
                shadow_threshold: value.shadow_threshold,
                shadow_softness: value.shadow_softness,
                matcap_strength: value.matcap_strength,
                rim_strength: value.rim_strength,
                rim_width: value.rim_width,
                outline_width: value.outline_width,
                double_sided: value.double_sided,
            };
            materials.insert(normalized, settings);
        }

        Ok(Self {
            generate_node: raw.generate_node,
            import_materials: raw.import_materials,
            import_animations: raw.import_animations,
            import_skinning: raw.import_skinning,
            import_morphs: raw.import_morphs,
            animation_sample_rate,
            animation_loop: raw.animation_loop,
            scale,
            flip_uv_v: raw.flip_uv_v,
            material_pipeline,
            textures,
            materials,
        })
    }

    pub(super) fn texture_asset_id(&self, reference: &str) -> Option<AssetId> {
        let normalized = normalize_texture_reference(reference);
        self.textures.get(&normalized).copied().or_else(|| {
            Path::new(&normalized)
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| self.textures.get(name).copied())
        })
    }

    pub(super) fn material_settings(&self, material_name: &str) -> Option<&MaterialSettings> {
        let normalized = normalize_material_key(material_name);
        self.materials.get(&normalized).or_else(|| {
            self.materials
                .iter()
                .filter(|(key, _)| {
                    normalized.contains(key.as_str())
                        || key.contains(normalized.as_str())
                        || is_subsequence(key, &normalized)
                        || is_subsequence(&normalized, key)
                })
                .max_by_key(|(key, _)| key.len())
                .map(|(_, settings)| settings)
        })
    }
}

fn validate_material_override(
    material_name: &str,
    value: &MaterialSettingsFile,
) -> Result<(), AssetRegistryError> {
    if let Some(base_color) = value.base_color {
        validate_finite_range(material_name, "base_color", &base_color, 0.0, 1.0)?;
    }
    if let Some(color) = value.emissive_color {
        validate_finite_range(material_name, "emissive_color", &color, 0.0, f32::INFINITY)?;
    }
    if let Some(color) = value.shade_color {
        validate_finite_range(material_name, "shade_color", &color, 0.0, f32::INFINITY)?;
    }
    if let Some(color) = value.rim_color {
        validate_finite_range(material_name, "rim_color", &color, 0.0, f32::INFINITY)?;
    }
    if let Some(color) = value.outline_color {
        validate_finite_range(material_name, "outline_color", &color, 0.0, f32::INFINITY)?;
    }
    if let Some(tiling) = value.tiling {
        validate_finite_range(
            material_name,
            "tiling",
            &tiling,
            -f32::INFINITY,
            f32::INFINITY,
        )?;
    }
    if let Some(offset) = value.offset {
        validate_finite_range(
            material_name,
            "offset",
            &offset,
            -f32::INFINITY,
            f32::INFINITY,
        )?;
    }
    if let Some(metallic) = value.metallic {
        validate_finite_scalar(material_name, "metallic", metallic, 0.0, 1.0)?;
    }
    if let Some(roughness) = value.roughness {
        validate_finite_scalar(material_name, "roughness", roughness, 0.04, 1.0)?;
    }
    if let Some(emissive_strength) = value.emissive_strength {
        validate_finite_scalar(
            material_name,
            "emissive_strength",
            emissive_strength,
            0.0,
            f32::INFINITY,
        )?;
    }
    if let Some(value) = value.shadow_strength {
        validate_finite_scalar(material_name, "shadow_strength", value, 0.0, f32::INFINITY)?;
    }
    if let Some(value) = value.shadow_threshold {
        validate_finite_scalar(material_name, "shadow_threshold", value, 0.0, 1.0)?;
    }
    if let Some(value) = value.shadow_softness {
        validate_finite_scalar(material_name, "shadow_softness", value, 0.001, 1.0)?;
    }
    if let Some(value) = value.matcap_strength {
        validate_finite_scalar(material_name, "matcap_strength", value, 0.0, f32::INFINITY)?;
    }
    if let Some(value) = value.rim_strength {
        validate_finite_scalar(material_name, "rim_strength", value, 0.0, f32::INFINITY)?;
    }
    if let Some(value) = value.rim_width {
        validate_finite_scalar(material_name, "rim_width", value, 0.001, f32::INFINITY)?;
    }
    if let Some(value) = value.outline_width {
        validate_finite_scalar(material_name, "outline_width", value, 0.0, f32::INFINITY)?;
    }
    if let Some(alpha_mode) = &value.alpha_mode {
        validate_alpha_mode(material_name, alpha_mode)?;
    }
    Ok(())
}

fn validate_finite_range<const N: usize>(
    material_name: &str,
    field_name: &str,
    values: &[f32; N],
    min: f32,
    max: f32,
) -> Result<(), AssetRegistryError> {
    for value in values {
        validate_finite_scalar(material_name, field_name, *value, min, max)?;
    }
    Ok(())
}

fn validate_finite_scalar(
    material_name: &str,
    field_name: &str,
    value: f32,
    min: f32,
    max: f32,
) -> Result<(), AssetRegistryError> {
    if value.is_finite() && value >= min && value <= max {
        return Ok(());
    }
    Err(AssetRegistryError::Import(format!(
        "invalid {field_name} for FBX material '{material_name}': {value}"
    )))
}

fn validate_alpha_mode(material_name: &str, value: &str) -> Result<(), AssetRegistryError> {
    if value.is_empty() || value == "opaque" || value == "blend" {
        return Ok(());
    }
    if let Some(threshold) = value.strip_prefix("cutoff:") {
        let threshold: f32 = threshold
            .parse()
            .map_err(|err: std::num::ParseFloatError| {
                AssetRegistryError::Import(format!(
                    "invalid alpha_mode for FBX material '{material_name}': {err}"
                ))
            })?;
        return validate_finite_scalar(material_name, "alpha_mode cutoff", threshold, 0.0, 1.0);
    }
    Err(AssetRegistryError::Import(format!(
        "invalid alpha_mode for FBX material '{material_name}': {value}"
    )))
}

fn parse_optional_asset_reference(
    ctx: &ImportContext,
    material_name: &str,
    field_name: &str,
    value: Option<String>,
) -> Result<Option<AssetId>, AssetRegistryError> {
    value
        .map(|value| resolve_import_asset_reference(ctx, material_name, field_name, &value))
        .transpose()
}

fn resolve_import_asset_reference(
    ctx: &ImportContext,
    owner: &str,
    field_name: &str,
    value: &str,
) -> Result<AssetId, AssetRegistryError> {
    let value = value.trim();
    if value.is_empty() {
        return Err(AssetRegistryError::Import(format!(
            "empty {field_name} asset reference for {owner}"
        )));
    }
    ctx.resolve_asset_reference(value).ok_or_else(|| {
        AssetRegistryError::Import(format!(
            "unresolved {field_name} asset reference for {owner}: {value}"
        ))
    })
}

fn default_true() -> bool {
    true
}

fn default_scale() -> f32 {
    1.0
}

fn default_sample_rate() -> f32 {
    30.0
}

fn default_material_pipeline() -> String {
    "pbr".to_string()
}

fn parse_material_pipeline(value: &str) -> Result<FbxMaterialPipeline, AssetRegistryError> {
    match value.trim().to_ascii_lowercase().as_str() {
        "" | "pbr" => Ok(FbxMaterialPipeline::Pbr),
        "unlit" => Ok(FbxMaterialPipeline::Unlit),
        "stylized" | "toon" => Ok(FbxMaterialPipeline::Stylized),
        other => Err(AssetRegistryError::Import(format!(
            "FBX material_pipeline must be 'pbr', 'unlit', or 'stylized', got '{other}'"
        ))),
    }
}

pub(super) fn normalize_texture_reference(reference: &str) -> String {
    reference.trim().replace('\\', "/")
}

pub(super) fn normalize_material_key(name: &str) -> String {
    name.chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_lowercase())
        .collect()
}

pub(super) fn is_subsequence(needle: &str, haystack: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    let mut chars = needle.chars();
    let Some(mut current) = chars.next() else {
        return false;
    };
    for ch in haystack.chars() {
        if ch == current {
            if let Some(next) = chars.next() {
                current = next;
            } else {
                return true;
            }
        }
    }
    false
}
