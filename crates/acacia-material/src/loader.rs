use acacia_core::{AlphaMode, AssetId, Color};
use acacia_loader::Handle;
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use serde::Deserialize;

use acacia_render::material::TextureSampler;

use crate::pbr::PbrMaterial;
use crate::stylized::{DEFAULT_OUTLINE_COLOR, DEFAULT_RIM_COLOR, DEFAULT_SHADE_COLOR, StylizedMaterial};
use crate::unlit::UnlitMaterial;

mod pbr;
pub use pbr::PbrMaterialLoader;

fn default_base_color() -> [f32; 4] {
    [1.0, 1.0, 1.0, 1.0]
}

fn default_tiling() -> [f32; 2] {
    [1.0, 1.0]
}

fn default_offset() -> [f32; 2] {
    [0.0, 0.0]
}

#[derive(Deserialize)]
struct MaterialDef {
    #[serde(default = "default_base_color")]
    base_color: [f32; 4],
    #[serde(default)]
    alpha_mode: String,
    albedo_texture: Option<String>,
    #[serde(default = "default_tiling")]
    tiling: [f32; 2],
    #[serde(default = "default_offset")]
    offset: [f32; 2],
    #[serde(default)]
    uv_rotation: f32,
    #[serde(default)]
    double_sided: bool,
    #[serde(default)]
    base_color_sampler: TextureSampler,
}

#[derive(Deserialize)]
struct StylizedMaterialDef {
    #[serde(default = "default_base_color")]
    base_color: [f32; 4],
    #[serde(default = "default_shade_color")]
    shade_color: [f32; 4],
    #[serde(default = "default_rim_color")]
    rim_color: [f32; 4],
    #[serde(default = "default_outline_color")]
    outline_color: [f32; 4],
    #[serde(default)]
    alpha_mode: String,
    albedo_texture: Option<String>,
    normal_texture: Option<String>,
    shade_texture: Option<String>,
    shade_mask_texture: Option<String>,
    matcap_texture: Option<String>,
    matcap_mask_texture: Option<String>,
    rim_mask_texture: Option<String>,
    outline_mask_texture: Option<String>,
    #[serde(default = "default_tiling")]
    tiling: [f32; 2],
    #[serde(default = "default_offset")]
    offset: [f32; 2],
    #[serde(default = "default_shadow_strength")]
    shadow_strength: f32,
    #[serde(default = "default_shadow_threshold")]
    shadow_threshold: f32,
    #[serde(default = "default_shadow_softness")]
    shadow_softness: f32,
    #[serde(default)]
    matcap_strength: f32,
    #[serde(default = "default_rim_strength")]
    rim_strength: f32,
    #[serde(default = "default_rim_width")]
    rim_width: f32,
    #[serde(default)]
    outline_width: f32,
    #[serde(default = "default_true")]
    double_sided: bool,
}

fn default_roughness() -> f32 {
    0.5
}

fn default_normal_scale() -> f32 {
    1.0
}

fn default_occlusion_strength() -> f32 {
    1.0
}

fn default_emissive_strength() -> f32 {
    1.0
}

fn default_true() -> bool {
    true
}

fn default_ior() -> f32 {
    1.5
}

fn default_true_f32() -> f32 {
    1.0
}

fn default_white() -> [f32; 3] {
    [1.0, 1.0, 1.0]
}

fn default_shade_color() -> [f32; 4] {
    channels(DEFAULT_SHADE_COLOR)
}

fn default_rim_color() -> [f32; 4] {
    channels(DEFAULT_RIM_COLOR)
}

fn default_outline_color() -> [f32; 4] {
    channels(DEFAULT_OUTLINE_COLOR)
}

const fn channels(color: Color) -> [f32; 4] {
    [color.r(), color.g(), color.b(), color.a()]
}

fn default_shadow_strength() -> f32 {
    0.45
}

fn default_shadow_threshold() -> f32 {
    0.55
}

fn default_shadow_softness() -> f32 {
    0.08
}

fn default_rim_strength() -> f32 {
    0.08
}

fn default_rim_width() -> f32 {
    1.8
}

fn parse_alpha_mode(s: &str) -> Result<AlphaMode, AssetError> {
    if s.is_empty() || s == "opaque" {
        return Ok(AlphaMode::Opaque);
    }
    if s == "blend" {
        return Ok(AlphaMode::Blend);
    }
    if let Some(threshold_str) = s.strip_prefix("cutoff:") {
        let threshold: f32 = threshold_str
            .parse()
            .map_err(|e: std::num::ParseFloatError| AssetError::Deserialize(e.to_string()))?;
        return Ok(AlphaMode::Cutoff(threshold));
    }
    Err(AssetError::Deserialize(format!("unknown alpha_mode: {s}")))
}

fn parse_asset_handle<T: acacia_core::Asset>(
    value: Option<&str>,
    ctx: &mut LoadContext,
) -> Result<Option<Handle<T>>, AssetError> {
    let id = parse_asset_id(value)?;
    Ok(asset_handle_from_id(id, ctx))
}

fn parse_asset_id(value: Option<&str>) -> Result<Option<AssetId>, AssetError> {
    let Some(value) = value else {
        return Ok(None);
    };
    value
        .parse()
        .map(Some)
        .map_err(|e: acacia_core::AssetIdParseError| AssetError::Deserialize(e.to_string()))
}

fn asset_handle_from_id<T: acacia_core::Asset>(id: Option<AssetId>, ctx: &mut LoadContext) -> Option<Handle<T>> {
    id.map(|id| {
        ctx.add_dependency(id);
        Handle::<T>::new(id)
    })
}

pub(crate) fn decode_material_definition<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, AssetError> {
    let value =
        acacia_binary::binary_value::decode(bytes).map_err(|error| AssetError::Deserialize(error.to_string()))?;
    acacia_binary::from_value(value).map_err(|error| AssetError::Deserialize(error.to_string()))
}

/// Loads `.acaciadata` files with header `type = "acacia.material.unlitmaterial"`
/// into [`UnlitMaterial`].
pub struct MaterialLoader;

impl AssetLoader for MaterialLoader {
    type Asset = UnlitMaterial;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<UnlitMaterial, AssetError> {
        // The `type = "..."` envelope key is allowed via serde's
        // implicit-ignore behavior (no `deny_unknown_fields`).
        let def: MaterialDef = decode_material_definition(bytes)?;

        let alpha_mode = parse_alpha_mode(&def.alpha_mode)?;

        let albedo_texture = parse_asset_handle(def.albedo_texture.as_deref(), ctx)?;

        Ok(UnlitMaterial {
            base_color: acacia_core::engine::color(
                def.base_color[0],
                def.base_color[1],
                def.base_color[2],
                def.base_color[3],
            ),
            albedo_texture,
            alpha_mode,
            tiling: def.tiling,
            offset: def.offset,
            uv_rotation: def.uv_rotation,
            double_sided: def.double_sided,
            base_color_sampler: def.base_color_sampler,
        })
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

/// Loads `.acaciadata` files with header `type = "acacia.material.stylizedmaterial"`
/// into [`StylizedMaterial`].
pub struct StylizedMaterialLoader;

impl AssetLoader for StylizedMaterialLoader {
    type Asset = StylizedMaterial;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<StylizedMaterial, AssetError> {
        let def: StylizedMaterialDef = decode_material_definition(bytes)?;

        Ok(StylizedMaterial {
            base_color: acacia_core::engine::color(
                def.base_color[0],
                def.base_color[1],
                def.base_color[2],
                def.base_color[3],
            ),
            shade_color: acacia_core::engine::color(
                def.shade_color[0],
                def.shade_color[1],
                def.shade_color[2],
                def.shade_color[3],
            ),
            rim_color: acacia_core::engine::color(
                def.rim_color[0],
                def.rim_color[1],
                def.rim_color[2],
                def.rim_color[3],
            ),
            outline_color: acacia_core::engine::color(
                def.outline_color[0],
                def.outline_color[1],
                def.outline_color[2],
                def.outline_color[3],
            ),
            albedo_texture: parse_asset_handle(def.albedo_texture.as_deref(), ctx)?,
            normal_texture_asset: parse_asset_handle(def.normal_texture.as_deref(), ctx)?,
            shade_texture_asset: parse_asset_handle(def.shade_texture.as_deref(), ctx)?,
            shade_mask_texture_asset: parse_asset_handle(def.shade_mask_texture.as_deref(), ctx)?,
            matcap_texture_asset: parse_asset_handle(def.matcap_texture.as_deref(), ctx)?,
            matcap_mask_texture_asset: parse_asset_handle(def.matcap_mask_texture.as_deref(), ctx)?,
            rim_mask_texture_asset: parse_asset_handle(def.rim_mask_texture.as_deref(), ctx)?,
            outline_mask_texture_asset: parse_asset_handle(def.outline_mask_texture.as_deref(), ctx)?,
            alpha_mode: parse_alpha_mode(&def.alpha_mode)?,
            tiling: def.tiling,
            offset: def.offset,
            shadow_strength: def.shadow_strength,
            shadow_threshold: def.shadow_threshold,
            shadow_softness: def.shadow_softness,
            matcap_strength: def.matcap_strength,
            rim_strength: def.rim_strength,
            rim_width: def.rim_width,
            outline_width: def.outline_width,
            double_sided: def.double_sided,
        })
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

#[cfg(test)]
#[path = "tests/loader/mod.rs"]
mod tests;
