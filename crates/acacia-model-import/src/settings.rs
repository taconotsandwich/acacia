//! Shared model-import settings schema.
//!
//! [`ModelImportSettings`] is a field-for-field superset of the `.fbximport`
//! sidecar format (same field names, so existing sidecars keep deserializing)
//! extended with a `[lod]` table, a `cubic_spline` animation policy, and a
//! texture color-space policy. Frontends translate these raw settings into the
//! [`crate::document::ModelDocument`]; the emitter itself reads only
//! `generate_node` and `lod`.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// The deserialized model-import sidecar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelImportSettings {
    #[serde(default = "default_true")]
    pub generate_node: bool,
    #[serde(default = "default_true")]
    pub import_materials: bool,
    #[serde(default = "default_true")]
    pub import_animations: bool,
    #[serde(default = "default_true")]
    pub import_skinning: bool,
    #[serde(default = "default_true")]
    pub import_morphs: bool,
    #[serde(default = "default_sample_rate")]
    pub animation_sample_rate: f32,
    #[serde(default)]
    pub animation_loop: bool,
    #[serde(default = "default_scale")]
    pub scale: f32,
    #[serde(default)]
    pub flip_uv_v: bool,
    #[serde(default = "default_material_pipeline")]
    pub material_pipeline: String,
    /// How to handle cubic-spline animation sampling from formats that support
    /// it (glTF). Frontends resample to linear keyframes or keep native cubic
    /// keyframes accordingly.
    #[serde(default)]
    pub cubic_spline: CubicSplineMode,
    /// Default color-space assignment policy for imported textures.
    #[serde(default)]
    pub texture_color_space: TextureColorSpacePolicy,
    // Table-valued fields last so serialization never emits a value after a
    // table (a TOML syntax error).
    #[serde(default)]
    pub textures: HashMap<String, String>,
    #[serde(default)]
    pub materials: HashMap<String, MaterialSettingsFile>,
    #[serde(default)]
    pub lod: LodSettings,
}

impl Default for ModelImportSettings {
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
            cubic_spline: CubicSplineMode::default(),
            texture_color_space: TextureColorSpacePolicy::default(),
            textures: HashMap::new(),
            materials: HashMap::new(),
            lod: LodSettings::default(),
        }
    }
}

impl ModelImportSettings {
    pub fn asset_references(&self) -> Vec<String> {
        let mut references = self
            .textures
            .values()
            .map(|reference| reference.trim())
            .filter(|reference| !reference.is_empty())
            .map(str::to_owned)
            .collect::<Vec<_>>();
        for material in self.materials.values() {
            references.extend(material.asset_references().map(str::to_owned));
        }
        references.sort();
        references.dedup();
        references
    }
}

/// Per-material sidecar overrides. Mirrors the `.fbximport` `[materials.*]`
/// schema exactly.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MaterialSettingsFile {
    pub base_color: Option<[f32; 4]>,
    pub alpha_mode: Option<String>,
    pub metallic: Option<f32>,
    pub roughness: Option<f32>,
    pub emissive_color: Option<[f32; 3]>,
    pub emissive_strength: Option<f32>,
    pub tiling: Option<[f32; 2]>,
    pub offset: Option<[f32; 2]>,
    pub albedo_texture: Option<String>,
    pub normal_texture: Option<String>,
    pub shade_texture: Option<String>,
    pub shade_mask_texture: Option<String>,
    pub matcap_texture: Option<String>,
    pub matcap_mask_texture: Option<String>,
    pub metallic_roughness_texture: Option<String>,
    pub occlusion_texture: Option<String>,
    pub emissive_texture: Option<String>,
    pub alpha_texture: Option<String>,
    pub shade_color: Option<[f32; 4]>,
    pub rim_color: Option<[f32; 4]>,
    pub outline_color: Option<[f32; 4]>,
    pub shadow_strength: Option<f32>,
    pub shadow_threshold: Option<f32>,
    pub shadow_softness: Option<f32>,
    pub matcap_strength: Option<f32>,
    pub rim_strength: Option<f32>,
    pub rim_width: Option<f32>,
    pub outline_width: Option<f32>,
    pub double_sided: Option<bool>,
}

impl MaterialSettingsFile {
    fn asset_references(&self) -> impl Iterator<Item = &str> {
        [
            self.albedo_texture.as_deref(),
            self.normal_texture.as_deref(),
            self.shade_texture.as_deref(),
            self.shade_mask_texture.as_deref(),
            self.matcap_texture.as_deref(),
            self.matcap_mask_texture.as_deref(),
            self.metallic_roughness_texture.as_deref(),
            self.occlusion_texture.as_deref(),
            self.emissive_texture.as_deref(),
            self.alpha_texture.as_deref(),
        ]
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|reference| !reference.is_empty())
    }
}

/// Serde-friendly mirror of `acacia_mesh::LodGenConfig` (which is not itself
/// `Deserialize` and lives behind the `mesh` feature).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LodSettings {
    #[serde(default = "default_lod_enabled")]
    pub enabled: bool,
    #[serde(default = "default_lod_ratios")]
    pub target_ratios: Vec<f32>,
    #[serde(default = "default_lod_error")]
    pub target_error: f32,
    #[serde(default = "default_lod_thresholds")]
    pub screen_thresholds: Vec<f32>,
}

impl Default for LodSettings {
    fn default() -> Self {
        Self {
            enabled: default_lod_enabled(),
            target_ratios: default_lod_ratios(),
            target_error: default_lod_error(),
            screen_thresholds: default_lod_thresholds(),
        }
    }
}

#[cfg(feature = "mesh")]
impl LodSettings {
    pub fn to_lod_gen_config(&self) -> acacia_mesh::LodGenConfig {
        acacia_mesh::LodGenConfig {
            enabled: self.enabled,
            target_ratios: self.target_ratios.clone(),
            target_error: self.target_error,
            screen_thresholds: self.screen_thresholds.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CubicSplineMode {
    /// Resample cubic-spline channels down to linear keyframes.
    #[default]
    Resample,
    /// Preserve native cubic-spline keyframes.
    Keyframes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextureColorSpacePolicy {
    /// Assign color space per slot (base color / emissive as sRGB, data maps
    /// as linear).
    #[default]
    Auto,
    /// Force every texture to sRGB.
    Srgb,
    /// Force every texture to linear.
    Linear,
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

fn default_lod_enabled() -> bool {
    true
}

fn default_lod_ratios() -> Vec<f32> {
    vec![0.5, 0.25]
}

fn default_lod_error() -> f32 {
    0.02
}

fn default_lod_thresholds() -> Vec<f32> {
    vec![0.4, 0.15]
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIDECAR: &str = r#"
material_pipeline = "unlit"
import_morphs = false
scale = 0.01

[lod]
enabled = true
target_ratios = [0.6, 0.3, 0.1]

[materials.Hair]
albedo_texture = "textures/hair.png"
alpha_mode = "cutoff:0.35"
double_sided = true
"#;

    #[test]
    fn deserializes_fbximport_sidecar_superset() {
        let settings: ModelImportSettings = toml::from_str(SIDECAR).unwrap();

        // Explicit fields.
        assert_eq!(settings.material_pipeline, "unlit");
        assert!(!settings.import_morphs);
        assert_eq!(settings.scale, 0.01);

        // Defaults fill in the rest.
        assert!(settings.generate_node);
        assert!(settings.import_materials);
        assert_eq!(settings.animation_sample_rate, 30.0);
        assert_eq!(settings.cubic_spline, CubicSplineMode::Resample);
        assert_eq!(settings.texture_color_space, TextureColorSpacePolicy::Auto);

        // New [lod] table.
        assert!(settings.lod.enabled);
        assert_eq!(settings.lod.target_ratios, vec![0.6, 0.3, 0.1]);
        // Unspecified lod fields keep their defaults.
        assert_eq!(settings.lod.target_error, 0.02);
        assert_eq!(settings.lod.screen_thresholds, vec![0.4, 0.15]);

        // Material override table round-trips its keys.
        let hair = settings.materials.get("Hair").expect("Hair override");
        assert_eq!(hair.albedo_texture.as_deref(), Some("textures/hair.png"));
        assert_eq!(hair.alpha_mode.as_deref(), Some("cutoff:0.35"));
        assert_eq!(hair.double_sided, Some(true));
        // Unset override keys stay None.
        assert_eq!(hair.metallic, None);
    }

    #[test]
    fn serialize_deserialize_round_trip() {
        let settings: ModelImportSettings = toml::from_str(SIDECAR).unwrap();
        let text = toml::to_string(&settings).unwrap();
        let reparsed: ModelImportSettings = toml::from_str(&text).unwrap();
        assert_eq!(settings, reparsed);
    }

    #[test]
    fn cubic_spline_mode_parses() {
        let settings: ModelImportSettings = toml::from_str("cubic_spline = \"keyframes\"").unwrap();
        assert_eq!(settings.cubic_spline, CubicSplineMode::Keyframes);
    }

    #[test]
    fn asset_references_include_texture_and_material_slots_without_empty_defaults() {
        let mut settings = ModelImportSettings::default();
        settings.textures.insert(
            "albedo.png".to_owned(),
            " project://assets/albedo.png ".to_owned(),
        );
        settings
            .textures
            .insert("unused.png".to_owned(), " ".to_owned());
        settings.materials.insert(
            "Body".to_owned(),
            MaterialSettingsFile {
                albedo_texture: Some("project://assets/albedo.png".to_owned()),
                normal_texture: Some(" project://assets/normal.png ".to_owned()),
                emissive_texture: Some(String::new()),
                ..MaterialSettingsFile::default()
            },
        );

        assert_eq!(
            settings.asset_references(),
            [
                "project://assets/albedo.png".to_owned(),
                "project://assets/normal.png".to_owned(),
            ]
        );
    }
}
