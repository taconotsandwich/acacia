//! Settings consumed by every model frontend.
//!
//! [`crate::decode_model_import_settings`] is the only conversion from catalog
//! settings into this typed representation.

use std::collections::BTreeMap;

use crate::MaterialPipeline;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelImportCapabilities {
    format_name: &'static str,
    animation: bool,
    cubic_spline: bool,
    lod: bool,
}

impl ModelImportCapabilities {
    pub const fn gltf(animation: bool, lod: bool) -> Self {
        Self {
            format_name: "glTF",
            animation,
            cubic_spline: animation,
            lod,
        }
    }

    pub const fn fbx(animation: bool, lod: bool) -> Self {
        Self {
            format_name: "FBX",
            animation,
            cubic_spline: false,
            lod,
        }
    }

    pub const fn obj(lod: bool) -> Self {
        Self {
            format_name: "OBJ",
            animation: false,
            cubic_spline: false,
            lod,
        }
    }

    pub const fn full() -> Self {
        Self::gltf(true, true)
    }

    pub const fn format_name(self) -> &'static str {
        self.format_name
    }

    pub const fn animation(self) -> bool {
        self.animation
    }

    pub const fn cubic_spline(self) -> bool {
        self.cubic_spline
    }

    pub const fn lod(self) -> bool {
        self.lod
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModelImportSettings {
    pub generate_node: bool,
    pub import_materials: bool,
    pub import_animations: bool,
    pub import_skinning: bool,
    pub import_morphs: bool,
    pub animation_sample_rate: f32,
    pub animation_loop: bool,
    pub scale: f32,
    pub flip_uv_v: bool,
    pub material_pipeline: MaterialPipeline,
    /// How to handle cubic-spline animation sampling from formats that support
    /// it (glTF). Frontends resample to linear keyframes or keep native cubic
    /// keyframes accordingly.
    pub cubic_spline: CubicSplineMode,
    /// Default color-space assignment policy for imported textures.
    pub texture_color_space: TextureColorSpacePolicy,
    pub textures: BTreeMap<String, String>,
    pub materials: BTreeMap<String, MaterialSettingsFile>,
    pub lod: LodSettings,
}

impl Default for ModelImportSettings {
    fn default() -> Self {
        let capabilities = ModelImportCapabilities::full();
        crate::decode_model_import_settings(
            &crate::model_import_settings_schema(capabilities).defaults(),
            capabilities,
        )
        .expect("the full model importer schema defaults must decode")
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

#[derive(Debug, Clone, PartialEq)]
pub struct MaterialSettingsFile {
    pub base_color: [f32; 4],
    pub alpha_mode: String,
    pub metallic: f32,
    pub roughness: f32,
    pub emissive_color: [f32; 3],
    pub emissive_strength: f32,
    pub tiling: [f32; 2],
    pub offset: [f32; 2],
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
    pub shade_color: [f32; 4],
    pub rim_color: [f32; 4],
    pub outline_color: [f32; 4],
    pub shadow_strength: f32,
    pub shadow_threshold: f32,
    pub shadow_softness: f32,
    pub matcap_strength: f32,
    pub rim_strength: f32,
    pub rim_width: f32,
    pub outline_width: f32,
    pub double_sided: bool,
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

/// Model-import representation of `acacia_mesh::LodGenConfig`.
#[derive(Debug, Clone, PartialEq)]
pub struct LodSettings {
    pub enabled: bool,
    pub target_ratios: Vec<f32>,
    pub target_error: f32,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CubicSplineMode {
    /// Resample cubic-spline channels down to linear keyframes.
    #[default]
    Resample,
    /// Preserve native cubic-spline keyframes.
    Keyframes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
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
                base_color: [1.0; 4],
                alpha_mode: "opaque".to_owned(),
                metallic: 0.0,
                roughness: 1.0,
                emissive_color: [0.0; 3],
                emissive_strength: 1.0,
                tiling: [1.0; 2],
                offset: [0.0; 2],
                albedo_texture: Some("project://assets/albedo.png".to_owned()),
                normal_texture: Some(" project://assets/normal.png ".to_owned()),
                shade_texture: None,
                shade_mask_texture: None,
                matcap_texture: None,
                matcap_mask_texture: None,
                metallic_roughness_texture: None,
                occlusion_texture: None,
                emissive_texture: Some(String::new()),
                alpha_texture: None,
                shade_color: [0.0; 4],
                rim_color: [0.0; 4],
                outline_color: [0.0; 4],
                shadow_strength: 0.0,
                shadow_threshold: 0.0,
                shadow_softness: 0.0,
                matcap_strength: 0.0,
                rim_strength: 0.0,
                rim_width: 0.0,
                outline_width: 0.0,
                double_sided: false,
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
