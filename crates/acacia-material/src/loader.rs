use acacia_core::AssetId;
use acacia_image::Texture;
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_loader::Handle;
use serde::Deserialize;

use crate::material::{AlphaMode, TextureSampler};
use crate::pbr::PbrMaterial;
use crate::stylized::StylizedMaterial;
use crate::unlit::UnlitMaterial;

mod authored;

pub use authored::{MaterialInstanceLoader, MaterialShaderLoader};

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
struct PbrMaterialDef {
    #[serde(default = "default_base_color")]
    base_color: [f32; 4],
    #[serde(default)]
    metallic: f32,
    #[serde(default = "default_roughness")]
    roughness: f32,
    #[serde(default)]
    alpha_mode: String,
    albedo_texture: Option<String>,
    normal_texture: Option<String>,
    metallic_roughness_texture: Option<String>,
    occlusion_texture: Option<String>,
    emissive_texture: Option<String>,
    alpha_texture: Option<String>,
    #[serde(default)]
    emissive_color: [f32; 3],
    #[serde(default = "default_normal_scale")]
    normal_scale: f32,
    #[serde(default = "default_occlusion_strength")]
    occlusion_strength: f32,
    #[serde(default = "default_emissive_strength")]
    emissive_strength: f32,
    #[serde(default = "default_tiling")]
    tiling: [f32; 2],
    #[serde(default = "default_offset")]
    offset: [f32; 2],
    #[serde(default)]
    uv_rotation: f32,
    #[serde(default)]
    double_sided: bool,
    // Clearcoat lobe (glTF KHR_materials_clearcoat / FBX coat). V1 defines
    // absent keys as a coat-free material. The key names mirror the
    // model-import emitter exactly.
    #[serde(default)]
    clearcoat: f32,
    #[serde(default)]
    clearcoat_roughness: f32,
    clearcoat_texture: Option<String>,
    clearcoat_roughness_texture: Option<String>,
    clearcoat_normal_texture: Option<String>,
    // Sheen lobe (glTF KHR_materials_sheen / FBX sheen). V1 defines absent
    // keys as a sheen-free material with a black tint. The key names mirror
    // the model-import emitter exactly.
    #[serde(default)]
    sheen_color: [f32; 3],
    #[serde(default)]
    sheen_roughness: f32,
    sheen_color_texture: Option<String>,
    sheen_roughness_texture: Option<String>,
    // Index of refraction (glTF KHR_materials_ior). V1 defines an absent key as
    // the glTF-neutral 1.5 (F0 = 0.04).
    #[serde(default = "default_ior")]
    ior: f32,
    // Specular lobe (glTF KHR_materials_specular). Absent keys default to a
    // neutral specular (full-strength white F0 scale). The emitter writes both
    // `specular_texture` (strength in A) and `specular_color_texture` (F0 tint
    // in RGB); the engine binds ONE combined map, preferring the color texture
    // (glTF exports typically point both references at the same image).
    #[serde(default = "default_true_f32")]
    specular: f32,
    #[serde(default = "default_white")]
    specular_color: [f32; 3],
    specular_texture: Option<String>,
    specular_color_texture: Option<String>,
    // Transmission lobe (glTF KHR_materials_transmission). Absent keys default
    // to a fully diffuse (non-transmissive) material.
    #[serde(default)]
    transmission: f32,
    transmission_texture: Option<String>,
    // Volume extension (glTF KHR_materials_volume). `attenuation_distance`
    // 0.0 is the serialized form of glTF's +infinity default (no absorption).
    #[serde(default)]
    thickness: f32,
    thickness_texture: Option<String>,
    #[serde(default = "default_white")]
    attenuation_color: [f32; 3],
    #[serde(default)]
    attenuation_distance: f32,
    // Anisotropy lobe (glTF KHR_materials_anisotropy / Filament convention).
    // Absent keys default to an isotropic material. `anisotropy_strength` is
    // clamped to [-1, 1] (sign selects the stretch axis); `anisotropy_rotation`
    // is in radians.
    #[serde(default)]
    anisotropy_strength: f32,
    #[serde(default)]
    anisotropy_rotation: f32,
    anisotropy_texture: Option<String>,
    #[serde(default)]
    base_color_sampler: TextureSampler,
    #[serde(default)]
    normal_sampler: TextureSampler,
    #[serde(default)]
    metallic_roughness_sampler: TextureSampler,
    #[serde(default)]
    occlusion_sampler: TextureSampler,
    #[serde(default)]
    emissive_sampler: TextureSampler,
    #[serde(default)]
    alpha_sampler: TextureSampler,
    #[serde(default)]
    clearcoat_sampler: TextureSampler,
    #[serde(default)]
    clearcoat_roughness_sampler: TextureSampler,
    #[serde(default)]
    clearcoat_normal_sampler: TextureSampler,
    #[serde(default)]
    sheen_color_sampler: TextureSampler,
    #[serde(default)]
    sheen_roughness_sampler: TextureSampler,
    #[serde(default)]
    specular_sampler: TextureSampler,
    #[serde(default)]
    transmission_sampler: TextureSampler,
    #[serde(default)]
    thickness_sampler: TextureSampler,
    #[serde(default)]
    anisotropy_sampler: TextureSampler,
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
    [0.72, 0.68, 0.82, 1.0]
}

fn default_rim_color() -> [f32; 4] {
    [0.85, 0.78, 1.0, 1.0]
}

fn default_outline_color() -> [f32; 4] {
    [0.025, 0.023, 0.032, 1.0]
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

fn parse_texture_handle(
    value: Option<&str>,
    ctx: &mut LoadContext,
) -> Result<Option<Handle<Texture>>, AssetError> {
    let id = parse_texture_asset_id(value)?;
    Ok(texture_handle_from_id(id, ctx))
}

fn parse_texture_asset_id(value: Option<&str>) -> Result<Option<AssetId>, AssetError> {
    let Some(value) = value else {
        return Ok(None);
    };
    value
        .parse()
        .map(Some)
        .map_err(|e: acacia_core::AssetIdParseError| AssetError::Deserialize(e.to_string()))
}

fn texture_handle_from_id(id: Option<AssetId>, ctx: &mut LoadContext) -> Option<Handle<Texture>> {
    id.map(|id| {
        ctx.add_dependency(id);
        Handle::<Texture>::new(id)
    })
}

fn decode_material_definition<T: serde::de::DeserializeOwned>(
    bytes: &[u8],
) -> Result<T, AssetError> {
    let value = acacia_binary::binary_value::decode(bytes)
        .map_err(|error| AssetError::Deserialize(error.to_string()))?;
    acacia_binary::from_value(value).map_err(|error| AssetError::Deserialize(error.to_string()))
}

fn distinct_specular_texture_ids(
    factor: Option<AssetId>,
    color: Option<AssetId>,
) -> Option<(AssetId, AssetId)> {
    factor.zip(color).filter(|(factor, color)| factor != color)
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

        let albedo_texture = parse_texture_handle(def.albedo_texture.as_deref(), ctx)?;

        Ok(UnlitMaterial {
            base_color: def.base_color,
            albedo_texture,
            albedo_runtime_texture: None,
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

/// Loads `.acaciadata` files with header `type = "acacia.material.pbrmaterial"`
/// into [`PbrMaterial`].
pub struct PbrMaterialLoader;

impl AssetLoader for PbrMaterialLoader {
    type Asset = PbrMaterial;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<PbrMaterial, AssetError> {
        let def: PbrMaterialDef = decode_material_definition(bytes)?;

        let clearcoat = def.clearcoat.clamp(0.0, 1.0);
        let clearcoat_texture = parse_texture_handle(def.clearcoat_texture.as_deref(), ctx)?;
        let clearcoat_roughness_texture =
            parse_texture_handle(def.clearcoat_roughness_texture.as_deref(), ctx)?;
        let clearcoat_normal_texture =
            parse_texture_handle(def.clearcoat_normal_texture.as_deref(), ctx)?;
        // A material "uses" clearcoat when the coat strength is non-zero or a
        // coat strength texture is bound; only then does it set the lobe flag
        // that promotes the opaque draw to the forward path. A coat-free
        // material keeps the clearcoat bit clear.
        let mut lobe_flags = if clearcoat > 0.0 || clearcoat_texture.is_some() {
            crate::material::MATERIAL_FLAG_CLEARCOAT
        } else {
            0
        };

        let sheen_color = [
            def.sheen_color[0].max(0.0),
            def.sheen_color[1].max(0.0),
            def.sheen_color[2].max(0.0),
        ];
        let sheen_color_texture = parse_texture_handle(def.sheen_color_texture.as_deref(), ctx)?;
        let sheen_roughness_texture =
            parse_texture_handle(def.sheen_roughness_texture.as_deref(), ctx)?;
        // A material "uses" sheen when any sheen color component is non-zero or a
        // sheen color texture is bound (a black tint with no texture contributes
        // nothing). Only then does it set the sheen lobe flag; a sheen-free
        // material keeps the bit clear and, absent any other lobe, the deferred
        // G-buffer routing. V1's absent-key value is a black tint with no flag.
        if sheen_color.iter().any(|&c| c > 0.0) || sheen_color_texture.is_some() {
            lobe_flags |= crate::material::MATERIAL_FLAG_SHEEN;
        }

        let ior = def.ior.max(1.0);
        let specular = def.specular.clamp(0.0, 1.0);
        let specular_color = [
            def.specular_color[0].max(0.0),
            def.specular_color[1].max(0.0),
            def.specular_color[2].max(0.0),
        ];
        let specular_factor_texture_id = parse_texture_asset_id(def.specular_texture.as_deref())?;
        let specular_color_texture_id =
            parse_texture_asset_id(def.specular_color_texture.as_deref())?;
        if let Some((factor_texture, color_texture)) =
            distinct_specular_texture_ids(specular_factor_texture_id, specular_color_texture_id)
        {
            tracing::warn!(
                %factor_texture,
                %color_texture,
                "PBR material uses distinct specular factor and color textures; the combined \
                 specular slot uses the color map's RGB and ignores the factor map's alpha"
            );
        }
        let specular_texture = texture_handle_from_id(
            specular_color_texture_id.or(specular_factor_texture_id),
            ctx,
        );
        // A material "uses" the specular lobe when any of its parameters is
        // non-neutral: a non-default IOR changes the base F0, and a specular
        // strength/tint away from (1.0, white) scales it. Neutral values leave
        // the bit clear so plain metallic-roughness materials keep the
        // deferred G-buffer routing with byte-identical output.
        if ior != 1.5
            || specular != 1.0
            || specular_color != [1.0, 1.0, 1.0]
            || specular_texture.is_some()
        {
            lobe_flags |= crate::material::MATERIAL_FLAG_SPECULAR;
        }

        let transmission = def.transmission.clamp(0.0, 1.0);
        let transmission_texture = parse_texture_handle(def.transmission_texture.as_deref(), ctx)?;
        // A material "uses" transmission when the factor is non-zero or a
        // transmission texture is bound. The flag routes the draw to the
        // forward transmissive pass (after the scene-color snapshot); this is
        // glass-like light transport, not alpha blending, so alpha mode is not
        // consulted here.
        if transmission > 0.0 || transmission_texture.is_some() {
            lobe_flags |= crate::material::MATERIAL_FLAG_TRANSMISSION;
        }

        let thickness_texture = parse_texture_handle(def.thickness_texture.as_deref(), ctx)?;

        let anisotropy_strength = def.anisotropy_strength.clamp(-1.0, 1.0);
        let anisotropy_texture = parse_texture_handle(def.anisotropy_texture.as_deref(), ctx)?;
        // A material "uses" anisotropy when the (clamped) strength is non-zero
        // or a direction/strength texture is bound. A rotation on its own does
        // not stretch an isotropic highlight, so it never sets the flag; the
        // material stays isotropic and keeps deferred G-buffer routing.
        if anisotropy_strength != 0.0 || anisotropy_texture.is_some() {
            lobe_flags |= crate::material::MATERIAL_FLAG_ANISOTROPY;
        }

        // Slots 11-14 share one hardware sampler. Select the first sampler for
        // an actually-bound texture in stable GPU slot order and normalize all
        // four CPU slots to that value so cache signatures and the bound handle
        // agree. Importers diagnose divergent source samplers; hand-authored
        // material files also get a runtime warning here.
        let shared_samplers = [
            ("specular", specular_texture.is_some(), def.specular_sampler),
            (
                "transmission",
                transmission_texture.is_some(),
                def.transmission_sampler,
            ),
            (
                "thickness",
                thickness_texture.is_some(),
                def.thickness_sampler,
            ),
            (
                "anisotropy",
                anisotropy_texture.is_some(),
                def.anisotropy_sampler,
            ),
        ];
        let selected_shared_sampler = shared_samplers
            .iter()
            .find_map(|(_, bound, sampler)| bound.then_some(*sampler))
            .unwrap_or_default();
        let divergent_shared_slots = shared_samplers
            .iter()
            .filter_map(|(slot, bound, sampler)| {
                (*bound && *sampler != selected_shared_sampler).then_some(*slot)
            })
            .collect::<Vec<_>>();
        if !divergent_shared_slots.is_empty() {
            tracing::warn!(
                slots = %divergent_shared_slots.join(", "),
                "PBR extension textures share one GPU sampler; using the first bound slot's sampler"
            );
        }

        Ok(PbrMaterial {
            base_color: def.base_color,
            metallic: def.metallic.clamp(0.0, 1.0),
            roughness: def.roughness.clamp(0.04, 1.0),
            albedo_texture: parse_texture_handle(def.albedo_texture.as_deref(), ctx)?,
            albedo_runtime_texture: None,
            normal_texture: parse_texture_handle(def.normal_texture.as_deref(), ctx)?,
            metallic_roughness_texture: parse_texture_handle(
                def.metallic_roughness_texture.as_deref(),
                ctx,
            )?,
            occlusion_texture: parse_texture_handle(def.occlusion_texture.as_deref(), ctx)?,
            emissive_color: def.emissive_color,
            emissive_texture: parse_texture_handle(def.emissive_texture.as_deref(), ctx)?,
            alpha_texture: parse_texture_handle(def.alpha_texture.as_deref(), ctx)?,
            normal_scale: def.normal_scale,
            occlusion_strength: def.occlusion_strength,
            emissive_strength: def.emissive_strength,
            alpha_mode: parse_alpha_mode(&def.alpha_mode)?,
            tiling: def.tiling,
            offset: def.offset,
            uv_rotation: def.uv_rotation,
            double_sided: def.double_sided,
            clearcoat,
            clearcoat_roughness: def.clearcoat_roughness.clamp(0.0, 1.0),
            clearcoat_texture,
            clearcoat_roughness_texture,
            clearcoat_normal_texture,
            sheen_color,
            sheen_roughness: def.sheen_roughness.clamp(0.0, 1.0),
            sheen_color_texture,
            sheen_roughness_texture,
            ior,
            specular,
            specular_color,
            specular_texture,
            transmission,
            transmission_texture,
            thickness: def.thickness.max(0.0),
            thickness_texture,
            attenuation_color: [
                def.attenuation_color[0].max(0.0),
                def.attenuation_color[1].max(0.0),
                def.attenuation_color[2].max(0.0),
            ],
            attenuation_distance: def.attenuation_distance.max(0.0),
            anisotropy_strength,
            anisotropy_rotation: def.anisotropy_rotation,
            anisotropy_texture,
            lobe_flags,
            samplers: [
                def.base_color_sampler,
                def.normal_sampler,
                def.metallic_roughness_sampler,
                def.occlusion_sampler,
                def.emissive_sampler,
                def.alpha_sampler,
                def.clearcoat_sampler,
                def.clearcoat_roughness_sampler,
                def.clearcoat_normal_sampler,
                def.sheen_color_sampler,
                def.sheen_roughness_sampler,
                selected_shared_sampler,
                selected_shared_sampler,
                selected_shared_sampler,
                selected_shared_sampler,
            ],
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
            base_color: def.base_color,
            shade_color: def.shade_color,
            rim_color: def.rim_color,
            outline_color: def.outline_color,
            albedo_texture: parse_texture_handle(def.albedo_texture.as_deref(), ctx)?,
            albedo_runtime_texture: None,
            normal_texture: parse_texture_handle(def.normal_texture.as_deref(), ctx)?,
            shade_texture: parse_texture_handle(def.shade_texture.as_deref(), ctx)?,
            shade_mask_texture: parse_texture_handle(def.shade_mask_texture.as_deref(), ctx)?,
            matcap_texture: parse_texture_handle(def.matcap_texture.as_deref(), ctx)?,
            matcap_mask_texture: parse_texture_handle(def.matcap_mask_texture.as_deref(), ctx)?,
            rim_mask_texture: parse_texture_handle(def.rim_mask_texture.as_deref(), ctx)?,
            outline_mask_texture: parse_texture_handle(def.outline_mask_texture.as_deref(), ctx)?,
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
