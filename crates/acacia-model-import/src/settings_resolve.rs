use std::collections::BTreeMap;

use acacia_asset::{AssetRegistryError, ImportExecuteRequest};
use acacia_core::AssetId;

use crate::{
    CubicSplineMode, MaterialPipeline, MaterialSettingsFile, ModelImportSettings,
    TextureColorSpacePolicy, canonical_model_texture_reference,
};

#[derive(Debug)]
pub struct ResolvedModelImportSettings {
    pub pipeline: MaterialPipeline,
    pub import_materials: bool,
    pub import_animations: bool,
    pub import_skinning: bool,
    pub import_morphs: bool,
    pub animation_sample_rate: f32,
    pub animation_loop: bool,
    pub scale: f32,
    pub flip_uv_v: bool,
    pub cubic_spline: CubicSplineMode,
    pub texture_color_space: TextureColorSpacePolicy,
    textures: BTreeMap<String, AssetId>,
    materials: BTreeMap<String, ResolvedMaterialOverride>,
}

#[derive(Debug, Clone)]
pub struct ResolvedMaterialOverride {
    pub base_color: [f32; 4],
    pub alpha_mode: String,
    pub metallic: f32,
    pub roughness: f32,
    pub emissive_color: [f32; 3],
    pub emissive_strength: f32,
    pub tiling: [f32; 2],
    pub offset: [f32; 2],
    pub albedo_texture: Option<AssetId>,
    pub normal_texture: Option<AssetId>,
    pub shade_texture: Option<AssetId>,
    pub shade_mask_texture: Option<AssetId>,
    pub matcap_texture: Option<AssetId>,
    pub matcap_mask_texture: Option<AssetId>,
    pub rim_mask_texture: Option<AssetId>,
    pub outline_mask_texture: Option<AssetId>,
    pub metallic_roughness_texture: Option<AssetId>,
    pub occlusion_texture: Option<AssetId>,
    pub emissive_texture: Option<AssetId>,
    pub alpha_texture: Option<AssetId>,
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

impl ResolvedModelImportSettings {
    pub fn resolve(
        raw: &ModelImportSettings,
        request: &ImportExecuteRequest,
    ) -> Result<Self, AssetRegistryError> {
        let textures = raw
            .textures
            .iter()
            .map(|(reference, asset_reference)| {
                Ok((
                    reference.clone(),
                    resolve_reference(request, reference, asset_reference)?,
                ))
            })
            .collect::<Result<_, AssetRegistryError>>()?;
        let materials = raw
            .materials
            .iter()
            .map(|(name, material)| Ok((name.clone(), resolve_material(request, name, material)?)))
            .collect::<Result<_, AssetRegistryError>>()?;

        Ok(Self {
            pipeline: raw.material_pipeline,
            import_materials: raw.import_materials,
            import_animations: raw.import_animations,
            import_skinning: raw.import_skinning,
            import_morphs: raw.import_morphs,
            animation_sample_rate: raw.animation_sample_rate,
            animation_loop: raw.animation_loop,
            scale: raw.scale,
            flip_uv_v: raw.flip_uv_v,
            cubic_spline: raw.cubic_spline,
            texture_color_space: raw.texture_color_space,
            textures,
            materials,
        })
    }

    #[must_use]
    pub fn texture_asset_id(&self, reference: &str) -> Option<AssetId> {
        self.textures
            .get(&canonical_model_texture_reference(reference))
            .copied()
    }

    #[must_use]
    pub fn material_settings(&self, material_name: &str) -> Option<&ResolvedMaterialOverride> {
        self.materials.get(material_name)
    }
}

fn resolve_material(
    request: &ImportExecuteRequest,
    name: &str,
    material: &MaterialSettingsFile,
) -> Result<ResolvedMaterialOverride, AssetRegistryError> {
    Ok(ResolvedMaterialOverride {
        base_color: material.base_color,
        alpha_mode: material.alpha_mode.clone(),
        metallic: material.metallic,
        roughness: material.roughness,
        emissive_color: material.emissive_color,
        emissive_strength: material.emissive_strength,
        tiling: material.tiling,
        offset: material.offset,
        albedo_texture: resolve_optional(request, name, material.albedo_texture.as_deref())?,
        normal_texture: resolve_optional(request, name, material.normal_texture.as_deref())?,
        shade_texture: resolve_optional(request, name, material.shade_texture.as_deref())?,
        shade_mask_texture: resolve_optional(
            request,
            name,
            material.shade_mask_texture.as_deref(),
        )?,
        matcap_texture: resolve_optional(request, name, material.matcap_texture.as_deref())?,
        matcap_mask_texture: resolve_optional(
            request,
            name,
            material.matcap_mask_texture.as_deref(),
        )?,
        rim_mask_texture: resolve_optional(request, name, material.rim_mask_texture.as_deref())?,
        outline_mask_texture: resolve_optional(
            request,
            name,
            material.outline_mask_texture.as_deref(),
        )?,
        metallic_roughness_texture: resolve_optional(
            request,
            name,
            material.metallic_roughness_texture.as_deref(),
        )?,
        occlusion_texture: resolve_optional(request, name, material.occlusion_texture.as_deref())?,
        emissive_texture: resolve_optional(request, name, material.emissive_texture.as_deref())?,
        alpha_texture: resolve_optional(request, name, material.alpha_texture.as_deref())?,
        shade_color: material.shade_color,
        rim_color: material.rim_color,
        outline_color: material.outline_color,
        shadow_strength: material.shadow_strength,
        shadow_threshold: material.shadow_threshold,
        shadow_softness: material.shadow_softness,
        matcap_strength: material.matcap_strength,
        rim_strength: material.rim_strength,
        rim_width: material.rim_width,
        outline_width: material.outline_width,
        double_sided: material.double_sided,
    })
}

fn resolve_optional(
    request: &ImportExecuteRequest,
    owner: &str,
    reference: Option<&str>,
) -> Result<Option<AssetId>, AssetRegistryError> {
    reference
        .map(|reference| resolve_reference(request, owner, reference))
        .transpose()
}

fn resolve_reference(
    request: &ImportExecuteRequest,
    owner: &str,
    reference: &str,
) -> Result<AssetId, AssetRegistryError> {
    request.resolve_asset_reference(reference).ok_or_else(|| {
        AssetRegistryError::Import(format!(
            "unresolved model texture asset reference for '{owner}': {reference}"
        ))
    })
}
