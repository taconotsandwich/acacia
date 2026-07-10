//! Sidecar-settings resolution for the FBX frontend.
//!
//! The shared [`ModelImportSettings`] is a plain-deserialize schema. This module
//! turns it into a [`ResolvedSettings`]: material/texture references become
//! [`AssetId`]s (via [`ImportContext::resolve_asset_reference`]), overrides are
//! range-validated, and the `material_pipeline` string is parsed. Fuzzy material
//! and texture name matching mirrors the historical `.fbximport` behavior so
//! existing sidecars keep resolving identically.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use acacia_asset::{AssetRegistryError, ImportContext};
use acacia_core::AssetId;
use acacia_model_import::{
    MaterialPipeline, MaterialSettingsFile, ModelImportSettings, TextureColorSpacePolicy,
};

/// The `.fbximport` sidecar path for an FBX source file.
pub fn fbx_import_settings_path(path: &Path) -> PathBuf {
    path.with_extension("fbximport")
}

/// The `.objimport` sidecar path for an OBJ source file. OBJ and FBX share the
/// [`ModelImportSettings`] schema; only the sidecar extension differs.
pub fn obj_import_settings_path(path: &Path) -> PathBuf {
    path.with_extension("objimport")
}

/// Fully resolved import settings ready to shape a [`crate::frontend`] document.
#[derive(Debug)]
pub(crate) struct ResolvedSettings {
    pub(crate) pipeline: MaterialPipeline,
    pub(crate) import_materials: bool,
    pub(crate) import_animations: bool,
    pub(crate) import_skinning: bool,
    pub(crate) import_morphs: bool,
    pub(crate) animation_sample_rate: f32,
    pub(crate) animation_loop: bool,
    pub(crate) scale: f32,
    pub(crate) flip_uv_v: bool,
    pub(crate) texture_color_space: TextureColorSpacePolicy,
    textures: HashMap<String, AssetId>,
    materials: HashMap<String, ResolvedMaterialOverride>,
}

/// A per-material sidecar override with texture references resolved to ids.
#[derive(Debug, Default, Clone)]
pub(crate) struct ResolvedMaterialOverride {
    pub(crate) base_color: Option<[f32; 4]>,
    pub(crate) alpha_mode: Option<String>,
    pub(crate) metallic: Option<f32>,
    pub(crate) roughness: Option<f32>,
    pub(crate) emissive_color: Option<[f32; 3]>,
    pub(crate) emissive_strength: Option<f32>,
    pub(crate) tiling: Option<[f32; 2]>,
    pub(crate) offset: Option<[f32; 2]>,
    pub(crate) albedo_texture: Option<AssetId>,
    pub(crate) normal_texture: Option<AssetId>,
    pub(crate) shade_texture: Option<AssetId>,
    pub(crate) shade_mask_texture: Option<AssetId>,
    pub(crate) matcap_texture: Option<AssetId>,
    pub(crate) matcap_mask_texture: Option<AssetId>,
    pub(crate) metallic_roughness_texture: Option<AssetId>,
    pub(crate) occlusion_texture: Option<AssetId>,
    pub(crate) emissive_texture: Option<AssetId>,
    pub(crate) alpha_texture: Option<AssetId>,
    pub(crate) shade_color: Option<[f32; 4]>,
    pub(crate) rim_color: Option<[f32; 4]>,
    pub(crate) outline_color: Option<[f32; 4]>,
    pub(crate) shadow_strength: Option<f32>,
    pub(crate) shadow_threshold: Option<f32>,
    pub(crate) shadow_softness: Option<f32>,
    pub(crate) matcap_strength: Option<f32>,
    pub(crate) rim_strength: Option<f32>,
    pub(crate) rim_width: Option<f32>,
    pub(crate) outline_width: Option<f32>,
    pub(crate) double_sided: Option<bool>,
}

impl ResolvedSettings {
    /// `format` names the source format (`"FBX"`, `"OBJ"`, ...) purely for error
    /// messages; the resolution logic is format-independent.
    pub(crate) fn resolve(
        raw: &ModelImportSettings,
        ctx: &ImportContext,
        format: &str,
    ) -> Result<Self, AssetRegistryError> {
        let scale = if raw.scale.is_finite() && raw.scale > 0.0 {
            raw.scale
        } else {
            return Err(AssetRegistryError::Import(format!(
                "{format} import scale must be positive and finite: {}",
                raw.scale
            )));
        };
        let animation_sample_rate =
            if raw.animation_sample_rate.is_finite() && raw.animation_sample_rate > 0.0 {
                raw.animation_sample_rate
            } else {
                return Err(AssetRegistryError::Import(format!(
                    "{format} animation_sample_rate must be positive and finite: {}",
                    raw.animation_sample_rate
                )));
            };
        let pipeline = parse_material_pipeline(format, &raw.material_pipeline)?;

        let mut textures = HashMap::new();
        for (key, value) in &raw.textures {
            let asset_id =
                resolve_reference(ctx, &format!("{format} texture reference '{key}'"), value)?;
            let normalized = normalize_texture_reference(key);
            textures.insert(normalized.clone(), asset_id);
            if let Some(file_name) = Path::new(&normalized)
                .file_name()
                .and_then(|name| name.to_str())
            {
                textures.entry(file_name.to_string()).or_insert(asset_id);
            }
        }

        let mut materials = HashMap::new();
        for (key, value) in &raw.materials {
            validate_material_override(format, key, value)?;
            let resolved = ResolvedMaterialOverride {
                base_color: value.base_color,
                alpha_mode: value.alpha_mode.clone(),
                metallic: value.metallic,
                roughness: value.roughness,
                emissive_color: value.emissive_color,
                emissive_strength: value.emissive_strength,
                tiling: value.tiling,
                offset: value.offset,
                albedo_texture: resolve_optional(ctx, key, value.albedo_texture.as_deref())?,
                normal_texture: resolve_optional(ctx, key, value.normal_texture.as_deref())?,
                shade_texture: resolve_optional(ctx, key, value.shade_texture.as_deref())?,
                shade_mask_texture: resolve_optional(
                    ctx,
                    key,
                    value.shade_mask_texture.as_deref(),
                )?,
                matcap_texture: resolve_optional(ctx, key, value.matcap_texture.as_deref())?,
                matcap_mask_texture: resolve_optional(
                    ctx,
                    key,
                    value.matcap_mask_texture.as_deref(),
                )?,
                metallic_roughness_texture: resolve_optional(
                    ctx,
                    key,
                    value.metallic_roughness_texture.as_deref(),
                )?,
                occlusion_texture: resolve_optional(ctx, key, value.occlusion_texture.as_deref())?,
                emissive_texture: resolve_optional(ctx, key, value.emissive_texture.as_deref())?,
                alpha_texture: resolve_optional(ctx, key, value.alpha_texture.as_deref())?,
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
            materials.insert(normalize_material_key(key), resolved);
        }

        Ok(Self {
            pipeline,
            import_materials: raw.import_materials,
            import_animations: raw.import_animations,
            import_skinning: raw.import_skinning,
            import_morphs: raw.import_morphs,
            animation_sample_rate,
            animation_loop: raw.animation_loop,
            scale,
            flip_uv_v: raw.flip_uv_v,
            texture_color_space: raw.texture_color_space,
            textures,
            materials,
        })
    }

    /// Resolve an FBX texture path reference against the sidecar `[textures]`
    /// map, falling back to a bare file-name match.
    pub(crate) fn texture_asset_id(&self, reference: &str) -> Option<AssetId> {
        let normalized = normalize_texture_reference(reference);
        self.textures.get(&normalized).copied().or_else(|| {
            Path::new(&normalized)
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| self.textures.get(name).copied())
        })
    }

    /// Look up a per-material override by material name, exact-normalized first
    /// then fuzzily (substring / subsequence, longest key wins).
    pub(crate) fn material_settings(
        &self,
        material_name: &str,
    ) -> Option<&ResolvedMaterialOverride> {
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

fn resolve_optional(
    ctx: &ImportContext,
    material_name: &str,
    value: Option<&str>,
) -> Result<Option<AssetId>, AssetRegistryError> {
    value
        .map(|value| resolve_reference(ctx, material_name, value))
        .transpose()
}

fn resolve_reference(
    ctx: &ImportContext,
    owner: &str,
    value: &str,
) -> Result<AssetId, AssetRegistryError> {
    let value = value.trim();
    if value.is_empty() {
        return Err(AssetRegistryError::Import(format!(
            "empty texture asset reference for {owner}"
        )));
    }
    ctx.resolve_asset_reference(value).ok_or_else(|| {
        AssetRegistryError::Import(format!("unresolved asset reference for {owner}: {value}"))
    })
}

fn parse_material_pipeline(
    format: &str,
    value: &str,
) -> Result<MaterialPipeline, AssetRegistryError> {
    match value.trim().to_ascii_lowercase().as_str() {
        "" | "pbr" => Ok(MaterialPipeline::Pbr),
        "unlit" => Ok(MaterialPipeline::Unlit),
        "stylized" | "toon" => Ok(MaterialPipeline::Stylized),
        other => Err(AssetRegistryError::Import(format!(
            "{format} material_pipeline must be 'pbr', 'unlit', or 'stylized', got '{other}'"
        ))),
    }
}

fn validate_material_override(
    format: &str,
    material_name: &str,
    value: &MaterialSettingsFile,
) -> Result<(), AssetRegistryError> {
    if let Some(base_color) = value.base_color {
        validate_range(format, material_name, "base_color", &base_color, 0.0, 1.0)?;
    }
    if let Some(color) = value.emissive_color {
        validate_range(
            format,
            material_name,
            "emissive_color",
            &color,
            0.0,
            f32::INFINITY,
        )?;
    }
    if let Some(color) = value.shade_color {
        validate_range(
            format,
            material_name,
            "shade_color",
            &color,
            0.0,
            f32::INFINITY,
        )?;
    }
    if let Some(color) = value.rim_color {
        validate_range(
            format,
            material_name,
            "rim_color",
            &color,
            0.0,
            f32::INFINITY,
        )?;
    }
    if let Some(color) = value.outline_color {
        validate_range(
            format,
            material_name,
            "outline_color",
            &color,
            0.0,
            f32::INFINITY,
        )?;
    }
    if let Some(tiling) = value.tiling {
        validate_range(
            format,
            material_name,
            "tiling",
            &tiling,
            -f32::INFINITY,
            f32::INFINITY,
        )?;
    }
    if let Some(offset) = value.offset {
        validate_range(
            format,
            material_name,
            "offset",
            &offset,
            -f32::INFINITY,
            f32::INFINITY,
        )?;
    }
    if let Some(metallic) = value.metallic {
        validate_scalar(format, material_name, "metallic", metallic, 0.0, 1.0)?;
    }
    if let Some(roughness) = value.roughness {
        validate_scalar(format, material_name, "roughness", roughness, 0.04, 1.0)?;
    }
    if let Some(strength) = value.emissive_strength {
        validate_scalar(
            format,
            material_name,
            "emissive_strength",
            strength,
            0.0,
            f32::INFINITY,
        )?;
    }
    if let Some(v) = value.shadow_strength {
        validate_scalar(
            format,
            material_name,
            "shadow_strength",
            v,
            0.0,
            f32::INFINITY,
        )?;
    }
    if let Some(v) = value.shadow_threshold {
        validate_scalar(format, material_name, "shadow_threshold", v, 0.0, 1.0)?;
    }
    if let Some(v) = value.shadow_softness {
        validate_scalar(format, material_name, "shadow_softness", v, 0.001, 1.0)?;
    }
    if let Some(v) = value.matcap_strength {
        validate_scalar(
            format,
            material_name,
            "matcap_strength",
            v,
            0.0,
            f32::INFINITY,
        )?;
    }
    if let Some(v) = value.rim_strength {
        validate_scalar(format, material_name, "rim_strength", v, 0.0, f32::INFINITY)?;
    }
    if let Some(v) = value.rim_width {
        validate_scalar(format, material_name, "rim_width", v, 0.001, f32::INFINITY)?;
    }
    if let Some(v) = value.outline_width {
        validate_scalar(
            format,
            material_name,
            "outline_width",
            v,
            0.0,
            f32::INFINITY,
        )?;
    }
    if let Some(alpha_mode) = &value.alpha_mode {
        validate_alpha_mode(format, material_name, alpha_mode)?;
    }
    Ok(())
}

fn validate_range<const N: usize>(
    format: &str,
    material_name: &str,
    field_name: &str,
    values: &[f32; N],
    min: f32,
    max: f32,
) -> Result<(), AssetRegistryError> {
    for value in values {
        validate_scalar(format, material_name, field_name, *value, min, max)?;
    }
    Ok(())
}

fn validate_scalar(
    format: &str,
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
        "invalid {field_name} for {format} material '{material_name}': {value}"
    )))
}

fn validate_alpha_mode(
    format: &str,
    material_name: &str,
    value: &str,
) -> Result<(), AssetRegistryError> {
    if value.is_empty() || value == "opaque" || value == "blend" {
        return Ok(());
    }
    if let Some(threshold) = value.strip_prefix("cutoff:") {
        let threshold: f32 = threshold
            .parse()
            .map_err(|err: std::num::ParseFloatError| {
                AssetRegistryError::Import(format!(
                    "invalid alpha_mode for {format} material '{material_name}': {err}"
                ))
            })?;
        return validate_scalar(
            format,
            material_name,
            "alpha_mode cutoff",
            threshold,
            0.0,
            1.0,
        );
    }
    Err(AssetRegistryError::Import(format!(
        "invalid alpha_mode for {format} material '{material_name}': {value}"
    )))
}

pub(crate) fn normalize_texture_reference(reference: &str) -> String {
    reference.trim().replace('\\', "/")
}

fn normalize_material_key(name: &str) -> String {
    name.chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_lowercase())
        .collect()
}

fn is_subsequence(needle: &str, haystack: &str) -> bool {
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
