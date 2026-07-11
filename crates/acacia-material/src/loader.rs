use acacia_core::AssetId;
use acacia_image::Image;
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_loader::Handle;
use serde::Deserialize;

use crate::material::{AlphaMode, TextureSampler};
use crate::pbr::PbrMaterial;
use crate::stylized::StylizedMaterial;
use crate::unlit::UnlitMaterial;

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
    // Clearcoat lobe (glTF KHR_materials_clearcoat / FBX coat). Absent keys
    // default to a coat-free material, so old `.acaciadata` files load
    // unchanged. The key names mirror the model-import emitter exactly.
    #[serde(default)]
    clearcoat: f32,
    #[serde(default)]
    clearcoat_roughness: f32,
    clearcoat_texture: Option<String>,
    clearcoat_roughness_texture: Option<String>,
    clearcoat_normal_texture: Option<String>,
    // Sheen lobe (glTF KHR_materials_sheen / FBX sheen). Absent keys default to
    // a sheen-free material (black tint), so old `.acaciadata` files load
    // unchanged. The key names mirror the model-import emitter exactly.
    #[serde(default)]
    sheen_color: [f32; 3],
    #[serde(default)]
    sheen_roughness: f32,
    sheen_color_texture: Option<String>,
    sheen_roughness_texture: Option<String>,
    // Index of refraction (glTF KHR_materials_ior). Absent key defaults to the
    // glTF-neutral 1.5 (F0 = 0.04), so old `.acaciadata` files load unchanged.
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
) -> Result<Option<Handle<Image>>, AssetError> {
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

fn texture_handle_from_id(id: Option<AssetId>, ctx: &mut LoadContext) -> Option<Handle<Image>> {
    id.map(|id| {
        ctx.add_dependency(id);
        Handle::<Image>::new(id)
    })
}

fn distinct_specular_texture_ids(
    factor: Option<AssetId>,
    color: Option<AssetId>,
) -> Option<(AssetId, AssetId)> {
    factor.zip(color).filter(|(factor, color)| factor != color)
}

/// Loads `.acaciadata` files with header `type = "acacia.material.unlit"`
/// into [`UnlitMaterial`].
pub struct MaterialLoader;

impl AssetLoader for MaterialLoader {
    type Asset = UnlitMaterial;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<UnlitMaterial, AssetError> {
        let text =
            std::str::from_utf8(bytes).map_err(|e| AssetError::Deserialize(e.to_string()))?;

        // The `type = "..."` envelope key is allowed via the
        // implicit-ignore behavior of serde (no `deny_unknown_fields`).
        let def: MaterialDef =
            toml::from_str(text).map_err(|e| AssetError::Deserialize(e.to_string()))?;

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

/// Loads `.acaciadata` files with header `type = "acacia.material.pbr"`
/// into [`PbrMaterial`].
pub struct PbrMaterialLoader;

impl AssetLoader for PbrMaterialLoader {
    type Asset = PbrMaterial;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<PbrMaterial, AssetError> {
        let text =
            std::str::from_utf8(bytes).map_err(|e| AssetError::Deserialize(e.to_string()))?;

        let def: PbrMaterialDef =
            toml::from_str(text).map_err(|e| AssetError::Deserialize(e.to_string()))?;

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
        // G-buffer routing. Old `.acaciadata` files (no sheen keys) load with a
        // black tint and no flag.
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

/// Loads `.acaciadata` files with header `type = "acacia.material.stylized"`
/// into [`StylizedMaterial`].
pub struct StylizedMaterialLoader;

impl AssetLoader for StylizedMaterialLoader {
    type Asset = StylizedMaterial;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<StylizedMaterial, AssetError> {
        let text =
            std::str::from_utf8(bytes).map_err(|e| AssetError::Deserialize(e.to_string()))?;

        let def: StylizedMaterialDef =
            toml::from_str(text).map_err(|e| AssetError::Deserialize(e.to_string()))?;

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
mod tests {
    use super::*;
    use crate::material::{
        Material, MaterialPassMask, SamplerFilter, SamplerWrap, MATERIAL_FLAG_ANISOTROPY,
        MATERIAL_FLAG_CLEARCOAT, MATERIAL_FLAG_SHEEN, MATERIAL_FLAG_SPECULAR,
        MATERIAL_FLAG_TRANSMISSION,
    };

    #[test]
    fn unlit_sampler_defaults_when_absent() {
        // Old .acaciadata files never wrote a sampler key; they must keep
        // loading with the repeat+linear default.
        let mut ctx = LoadContext::new(AssetId::new());
        let mat = MaterialLoader.load(b"", &mut ctx).unwrap();
        assert_eq!(mat.base_color_sampler, TextureSampler::default());
        assert_eq!(mat.base_color_sampler.wrap_u, SamplerWrap::Repeat);
        assert_eq!(mat.base_color_sampler.wrap_v, SamplerWrap::Repeat);
        assert_eq!(mat.base_color_sampler.mag, SamplerFilter::Linear);
        assert_eq!(mat.base_color_sampler.min, SamplerFilter::Linear);
        assert_eq!(mat.base_color_sampler.mip, SamplerFilter::Linear);
    }

    #[test]
    fn unlit_sampler_parsed_from_inline_table() {
        let toml = br#"
base_color_sampler = { wrap_u = "repeat", wrap_v = "clamp", mag = "linear", min = "linear", mip = "nearest" }
"#;
        let mut ctx = LoadContext::new(AssetId::new());
        let mat = MaterialLoader.load(toml, &mut ctx).unwrap();
        assert_eq!(mat.base_color_sampler.wrap_u, SamplerWrap::Repeat);
        assert_eq!(mat.base_color_sampler.wrap_v, SamplerWrap::Clamp);
        assert_eq!(mat.base_color_sampler.mag, SamplerFilter::Linear);
        assert_eq!(mat.base_color_sampler.min, SamplerFilter::Linear);
        assert_eq!(mat.base_color_sampler.mip, SamplerFilter::Nearest);
    }

    #[test]
    fn pbr_samplers_default_when_absent() {
        let mut ctx = LoadContext::new(AssetId::new());
        let mat = PbrMaterialLoader.load(b"", &mut ctx).unwrap();
        assert_eq!(
            mat.samplers,
            [TextureSampler::default(); crate::material::PBR_TEXTURE_SLOT_COUNT]
        );
    }

    #[test]
    fn pbr_samplers_parsed_per_slot() {
        let toml = br#"
base_color_sampler = { wrap_u = "repeat", wrap_v = "clamp", mag = "linear", min = "linear", mip = "nearest" }
normal_sampler = { wrap_u = "mirror", wrap_v = "mirror", mag = "nearest", min = "nearest", mip = "linear" }
clearcoat_sampler = { wrap_u = "clamp", wrap_v = "mirror", mag = "nearest", min = "linear", mip = "nearest" }
clearcoat_roughness_sampler = { wrap_u = "mirror", wrap_v = "repeat", mag = "linear", min = "nearest", mip = "linear" }
clearcoat_normal_sampler = { wrap_u = "repeat", wrap_v = "clamp", mag = "nearest", min = "nearest", mip = "nearest" }
sheen_color_sampler = { wrap_u = "clamp", wrap_v = "clamp", mag = "linear", min = "linear", mip = "nearest" }
sheen_roughness_sampler = { wrap_u = "mirror", wrap_v = "repeat", mag = "nearest", min = "linear", mip = "linear" }
"#;
        let mut ctx = LoadContext::new(AssetId::new());
        let mat = PbrMaterialLoader.load(toml, &mut ctx).unwrap();
        assert_eq!(mat.samplers[0].wrap_v, SamplerWrap::Clamp);
        assert_eq!(mat.samplers[0].mip, SamplerFilter::Nearest);
        assert_eq!(mat.samplers[1].wrap_u, SamplerWrap::Mirror);
        assert_eq!(mat.samplers[1].mag, SamplerFilter::Nearest);
        assert_eq!(mat.samplers[1].mip, SamplerFilter::Linear);
        // Slots without an explicit sampler key keep the default.
        assert_eq!(mat.samplers[2], TextureSampler::default());
        assert_eq!(mat.samplers[5], TextureSampler::default());
        assert_eq!(mat.samplers[6].wrap_u, SamplerWrap::Clamp);
        assert_eq!(mat.samplers[6].wrap_v, SamplerWrap::Mirror);
        assert_eq!(mat.samplers[6].mag, SamplerFilter::Nearest);
        assert_eq!(mat.samplers[7].wrap_u, SamplerWrap::Mirror);
        assert_eq!(mat.samplers[7].min, SamplerFilter::Nearest);
        assert_eq!(mat.samplers[8].wrap_v, SamplerWrap::Clamp);
        assert_eq!(mat.samplers[8].mip, SamplerFilter::Nearest);
        assert_eq!(mat.samplers[9].wrap_u, SamplerWrap::Clamp);
        assert_eq!(mat.samplers[9].wrap_v, SamplerWrap::Clamp);
        assert_eq!(mat.samplers[10].wrap_u, SamplerWrap::Mirror);
        assert_eq!(mat.samplers[10].mag, SamplerFilter::Nearest);
    }

    #[test]
    fn pbr_shared_extension_sampler_uses_first_bound_slot() {
        let toml = br#"
transmission_texture = "550e8400-e29b-41d4-a716-446655440040"
thickness_texture = "550e8400-e29b-41d4-a716-446655440041"
anisotropy_texture = "550e8400-e29b-41d4-a716-446655440042"
specular_sampler = { wrap_u = "repeat", wrap_v = "repeat", mag = "linear", min = "linear", mip = "linear" }
transmission_sampler = { wrap_u = "clamp", wrap_v = "mirror", mag = "nearest", min = "linear", mip = "nearest" }
thickness_sampler = { wrap_u = "mirror", wrap_v = "mirror", mag = "linear", min = "nearest", mip = "linear" }
anisotropy_sampler = { wrap_u = "repeat", wrap_v = "clamp", mag = "linear", min = "linear", mip = "linear" }
"#;
        let mut ctx = LoadContext::new(AssetId::new());
        let mat = PbrMaterialLoader.load(toml, &mut ctx).unwrap();

        let selected = mat.samplers[12];
        assert_eq!(selected.wrap_u, SamplerWrap::Clamp);
        assert_eq!(selected.wrap_v, SamplerWrap::Mirror);
        assert_eq!(selected.mag, SamplerFilter::Nearest);
        assert_eq!(selected.min, SamplerFilter::Linear);
        assert_eq!(selected.mip, SamplerFilter::Nearest);
        assert_eq!(mat.samplers[11], selected);
        assert_eq!(mat.samplers[13], selected);
        assert_eq!(mat.samplers[14], selected);
    }

    #[test]
    fn load_basic_material() {
        let toml = br#"base_color = [1.0, 0.0, 0.0, 1.0]"#;
        let mut ctx = LoadContext::new(AssetId::new());
        let mat = MaterialLoader.load(toml, &mut ctx).unwrap();
        assert_eq!(mat.base_color, [1.0, 0.0, 0.0, 1.0]);
        assert!(mat.albedo_texture.is_none());
        assert_eq!(mat.alpha_mode, AlphaMode::Opaque);
        assert!(ctx.dependencies.is_empty());
    }

    #[test]
    fn load_material_with_texture_dep() {
        let toml = br#"
base_color = [1.0, 1.0, 1.0, 1.0]
albedo_texture = "550e8400-e29b-41d4-a716-446655440000"
"#;
        let mut ctx = LoadContext::new(AssetId::new());
        let mat = MaterialLoader.load(toml, &mut ctx).unwrap();
        assert_eq!(ctx.dependencies.len(), 1);
        let expected_id: AssetId = "550e8400-e29b-41d4-a716-446655440000".parse().unwrap();
        assert_eq!(ctx.dependencies[0], expected_id);
        assert_eq!(
            mat.albedo_texture.as_ref().map(Handle::id),
            Some(expected_id)
        );
    }

    #[test]
    fn load_material_alpha_modes() {
        let opaque_toml = br#"alpha_mode = "opaque""#;
        let mut ctx = LoadContext::new(AssetId::new());
        let mat = MaterialLoader.load(opaque_toml, &mut ctx).unwrap();
        assert_eq!(mat.alpha_mode, AlphaMode::Opaque);

        let blend_toml = br#"alpha_mode = "blend""#;
        let mut ctx = LoadContext::new(AssetId::new());
        let mat = MaterialLoader.load(blend_toml, &mut ctx).unwrap();
        assert_eq!(mat.alpha_mode, AlphaMode::Blend);

        let cutoff_toml = br#"alpha_mode = "cutoff:0.5""#;
        let mut ctx = LoadContext::new(AssetId::new());
        let mat = MaterialLoader.load(cutoff_toml, &mut ctx).unwrap();
        assert_eq!(mat.alpha_mode, AlphaMode::Cutoff(0.5));
    }

    #[test]
    fn load_material_defaults() {
        let toml = b"";
        let mut ctx = LoadContext::new(AssetId::new());
        let mat = MaterialLoader.load(toml, &mut ctx).unwrap();
        assert_eq!(mat.base_color, [1.0, 1.0, 1.0, 1.0]);
        assert!(mat.albedo_texture.is_none());
        assert_eq!(mat.alpha_mode, AlphaMode::Opaque);
    }

    #[test]
    fn load_material_with_tiling_offset() {
        let toml = br#"
base_color = [1.0, 1.0, 1.0, 1.0]
tiling = [2.0, 3.0]
offset = [0.5, 0.25]
"#;
        let mut ctx = LoadContext::new(AssetId::new());
        let mat = MaterialLoader.load(toml, &mut ctx).unwrap();
        assert_eq!(mat.tiling, [2.0, 3.0]);
        assert_eq!(mat.offset, [0.5, 0.25]);
    }

    #[test]
    fn load_pbr_material_with_texture_deps() {
        let toml = br#"
base_color = [0.8, 0.7, 0.6, 1.0]
metallic = 0.25
roughness = 0.4
albedo_texture = "550e8400-e29b-41d4-a716-446655440000"
normal_texture = "550e8400-e29b-41d4-a716-446655440001"
emissive_texture = "550e8400-e29b-41d4-a716-446655440002"
alpha_texture = "550e8400-e29b-41d4-a716-446655440003"
emissive_color = [0.1, 0.2, 0.3]
emissive_strength = 2.0
"#;
        let mut ctx = LoadContext::new(AssetId::new());
        let mat = PbrMaterialLoader.load(toml, &mut ctx).unwrap();
        assert_eq!(mat.base_color, [0.8, 0.7, 0.6, 1.0]);
        assert_eq!(mat.metallic, 0.25);
        assert_eq!(mat.roughness, 0.4);
        assert_eq!(mat.emissive_color, [0.1, 0.2, 0.3]);
        assert_eq!(mat.emissive_strength, 2.0);
        assert_eq!(ctx.dependencies.len(), 4);
        assert!(mat.albedo_texture.is_some());
        assert!(mat.normal_texture.is_some());
        assert!(mat.emissive_texture.is_some());
        assert!(mat.alpha_texture.is_some());
    }

    #[test]
    fn double_sided_defaults_false_and_round_trips() {
        // Old .acaciadata files never wrote `double_sided`; they must keep
        // loading with the field defaulting to false.
        let mut ctx = LoadContext::new(AssetId::new());
        let unlit_default = MaterialLoader.load(b"", &mut ctx).unwrap();
        assert!(!unlit_default.double_sided);

        let mut ctx = LoadContext::new(AssetId::new());
        let unlit_on = MaterialLoader
            .load(b"double_sided = true", &mut ctx)
            .unwrap();
        assert!(unlit_on.double_sided);

        let mut ctx = LoadContext::new(AssetId::new());
        let pbr_default = PbrMaterialLoader.load(b"", &mut ctx).unwrap();
        assert!(!pbr_default.double_sided);

        let mut ctx = LoadContext::new(AssetId::new());
        let pbr_on = PbrMaterialLoader
            .load(b"double_sided = true", &mut ctx)
            .unwrap();
        assert!(pbr_on.double_sided);
    }

    #[test]
    fn uv_rotation_defaults_zero_and_round_trips() {
        // Old .acaciadata files never wrote `uv_rotation`; they must keep
        // loading with the field defaulting to 0.0 (identity).
        let mut ctx = LoadContext::new(AssetId::new());
        let unlit_default = MaterialLoader.load(b"", &mut ctx).unwrap();
        assert_eq!(unlit_default.uv_rotation, 0.0);

        let mut ctx = LoadContext::new(AssetId::new());
        let unlit_rot = MaterialLoader
            .load(b"uv_rotation = 1.5708", &mut ctx)
            .unwrap();
        assert_eq!(unlit_rot.uv_rotation, 1.5708);

        let mut ctx = LoadContext::new(AssetId::new());
        let pbr_default = PbrMaterialLoader.load(b"", &mut ctx).unwrap();
        assert_eq!(pbr_default.uv_rotation, 0.0);

        let mut ctx = LoadContext::new(AssetId::new());
        let pbr_rot = PbrMaterialLoader
            .load(b"uv_rotation = 1.5708", &mut ctx)
            .unwrap();
        assert_eq!(pbr_rot.uv_rotation, 1.5708);
    }

    #[test]
    fn clearcoat_defaults_absent_and_round_trips() {
        // Old .acaciadata files never wrote clearcoat keys; they must keep
        // loading coat-free (clearcoat 0, no lobe flag, deferred routing).
        let mut ctx = LoadContext::new(AssetId::new());
        let pbr_default = PbrMaterialLoader.load(b"", &mut ctx).unwrap();
        assert_eq!(pbr_default.clearcoat, 0.0);
        assert_eq!(pbr_default.clearcoat_roughness, 0.0);
        assert!(pbr_default.clearcoat_texture.is_none());
        assert!(pbr_default.clearcoat_roughness_texture.is_none());
        assert!(pbr_default.clearcoat_normal_texture.is_none());
        assert_eq!(pbr_default.lobe_flags, 0);
        assert!(!pbr_default.has_extension_lobes());
        // A coat-free material keeps the deferred G-buffer routing.
        assert!(pbr_default
            .pass_info()
            .passes
            .contains(MaterialPassMask::GBUFFER));

        // Authoring the coat parses the emitter's keys verbatim and flips the
        // lobe flag, which promotes the opaque draw to the forward path.
        let toml = br#"
clearcoat = 0.8
clearcoat_roughness = 0.2
clearcoat_texture = "550e8400-e29b-41d4-a716-446655440010"
clearcoat_roughness_texture = "550e8400-e29b-41d4-a716-446655440011"
clearcoat_normal_texture = "550e8400-e29b-41d4-a716-446655440012"
"#;
        let mut ctx = LoadContext::new(AssetId::new());
        let mat = PbrMaterialLoader.load(toml, &mut ctx).unwrap();
        assert_eq!(mat.clearcoat, 0.8);
        assert_eq!(mat.clearcoat_roughness, 0.2);
        assert!(mat.clearcoat_texture.is_some());
        assert!(mat.clearcoat_roughness_texture.is_some());
        assert!(mat.clearcoat_normal_texture.is_some());
        assert_eq!(ctx.dependencies.len(), 3);
        assert_eq!(mat.lobe_flags, MATERIAL_FLAG_CLEARCOAT);
        assert!(mat.has_extension_lobes());
        assert!(mat
            .pass_info()
            .passes
            .contains(MaterialPassMask::FORWARD_PBR));
        assert!(!mat.pass_info().passes.contains(MaterialPassMask::GBUFFER));
    }

    #[test]
    fn clearcoat_texture_alone_sets_lobe_flag() {
        // A coat strength texture with no scalar still uses clearcoat, so the
        // lobe flag (and forward routing) must engage.
        let toml = br#"
clearcoat_texture = "550e8400-e29b-41d4-a716-446655440010"
"#;
        let mut ctx = LoadContext::new(AssetId::new());
        let mat = PbrMaterialLoader.load(toml, &mut ctx).unwrap();
        assert_eq!(mat.clearcoat, 0.0);
        assert!(mat.clearcoat_texture.is_some());
        assert_eq!(mat.lobe_flags, MATERIAL_FLAG_CLEARCOAT);
    }

    #[test]
    fn sheen_defaults_absent_and_round_trips() {
        // Old .acaciadata files never wrote sheen keys; they must keep loading
        // sheen-free (black tint, no lobe flag, deferred routing).
        let mut ctx = LoadContext::new(AssetId::new());
        let pbr_default = PbrMaterialLoader.load(b"", &mut ctx).unwrap();
        assert_eq!(pbr_default.sheen_color, [0.0, 0.0, 0.0]);
        assert_eq!(pbr_default.sheen_roughness, 0.0);
        assert!(pbr_default.sheen_color_texture.is_none());
        assert!(pbr_default.sheen_roughness_texture.is_none());
        assert_eq!(pbr_default.lobe_flags, 0);
        assert!(!pbr_default.has_extension_lobes());
        assert!(pbr_default
            .pass_info()
            .passes
            .contains(MaterialPassMask::GBUFFER));

        // Authoring sheen parses the emitter's keys verbatim and flips the sheen
        // lobe flag, which promotes the opaque draw to the forward path.
        let toml = br#"
sheen_color = [0.9, 0.4, 0.1]
sheen_roughness = 0.3
sheen_color_texture = "550e8400-e29b-41d4-a716-446655440020"
sheen_roughness_texture = "550e8400-e29b-41d4-a716-446655440021"
"#;
        let mut ctx = LoadContext::new(AssetId::new());
        let mat = PbrMaterialLoader.load(toml, &mut ctx).unwrap();
        assert_eq!(mat.sheen_color, [0.9, 0.4, 0.1]);
        assert_eq!(mat.sheen_roughness, 0.3);
        assert!(mat.sheen_color_texture.is_some());
        assert!(mat.sheen_roughness_texture.is_some());
        assert_eq!(ctx.dependencies.len(), 2);
        assert_eq!(mat.lobe_flags, MATERIAL_FLAG_SHEEN);
        assert!(mat.has_extension_lobes());
        assert!(mat
            .pass_info()
            .passes
            .contains(MaterialPassMask::FORWARD_PBR));
        assert!(!mat.pass_info().passes.contains(MaterialPassMask::GBUFFER));
    }

    #[test]
    fn sheen_color_texture_alone_sets_lobe_flag() {
        // A sheen color texture with a black scalar tint still uses sheen, so the
        // lobe flag (and forward routing) must engage.
        let toml = br#"
sheen_color_texture = "550e8400-e29b-41d4-a716-446655440020"
"#;
        let mut ctx = LoadContext::new(AssetId::new());
        let mat = PbrMaterialLoader.load(toml, &mut ctx).unwrap();
        assert_eq!(mat.sheen_color, [0.0, 0.0, 0.0]);
        assert!(mat.sheen_color_texture.is_some());
        assert_eq!(mat.lobe_flags, MATERIAL_FLAG_SHEEN);
    }

    #[test]
    fn sheen_and_clearcoat_coexist_in_lobe_flags() {
        // Both lobes authored together must OR their flags; the material routes
        // forward and both scalar blocks reach the uniforms.
        let toml = br#"
clearcoat = 0.5
sheen_color = [0.2, 0.2, 0.8]
sheen_roughness = 0.4
"#;
        let mut ctx = LoadContext::new(AssetId::new());
        let mat = PbrMaterialLoader.load(toml, &mut ctx).unwrap();
        assert_eq!(
            mat.lobe_flags,
            MATERIAL_FLAG_CLEARCOAT | MATERIAL_FLAG_SHEEN
        );
        assert!(mat
            .pass_info()
            .passes
            .contains(MaterialPassMask::FORWARD_PBR));
    }

    #[test]
    fn specular_defaults_absent_and_round_trips() {
        // Old .acaciadata files never wrote IOR/specular keys; they must keep
        // loading neutral (ior 1.5, full-strength white specular, no lobe
        // flag, deferred routing).
        let mut ctx = LoadContext::new(AssetId::new());
        let pbr_default = PbrMaterialLoader.load(b"", &mut ctx).unwrap();
        assert_eq!(pbr_default.ior, 1.5);
        assert_eq!(pbr_default.specular, 1.0);
        assert_eq!(pbr_default.specular_color, [1.0, 1.0, 1.0]);
        assert!(pbr_default.specular_texture.is_none());
        assert_eq!(pbr_default.lobe_flags, 0);
        assert!(!pbr_default.has_extension_lobes());
        assert!(pbr_default
            .pass_info()
            .passes
            .contains(MaterialPassMask::GBUFFER));

        // Authoring the lobe parses the emitter's keys verbatim and flips the
        // specular flag, which promotes the opaque draw to the forward path.
        let toml = br#"
ior = 1.33
specular = 0.6
specular_color = [0.9, 0.8, 0.7]
specular_color_texture = "550e8400-e29b-41d4-a716-446655440030"
"#;
        let mut ctx = LoadContext::new(AssetId::new());
        let mat = PbrMaterialLoader.load(toml, &mut ctx).unwrap();
        assert_eq!(mat.ior, 1.33);
        assert_eq!(mat.specular, 0.6);
        assert_eq!(mat.specular_color, [0.9, 0.8, 0.7]);
        assert!(mat.specular_texture.is_some());
        assert_eq!(ctx.dependencies.len(), 1);
        assert_eq!(mat.lobe_flags, MATERIAL_FLAG_SPECULAR);
        assert!(mat.has_extension_lobes());
        assert!(mat
            .pass_info()
            .passes
            .contains(MaterialPassMask::FORWARD_PBR));
        assert!(!mat.pass_info().passes.contains(MaterialPassMask::GBUFFER));
    }

    #[test]
    fn non_default_ior_alone_sets_specular_flag() {
        // IOR alone changes the base F0, so it must engage the specular lobe
        // (and forward routing) even with the strength/tint left neutral.
        let mut ctx = LoadContext::new(AssetId::new());
        let mat = PbrMaterialLoader.load(b"ior = 1.33", &mut ctx).unwrap();
        assert_eq!(mat.ior, 1.33);
        assert_eq!(mat.specular, 1.0);
        assert_eq!(mat.lobe_flags, MATERIAL_FLAG_SPECULAR);
    }

    #[test]
    fn specular_texture_key_maps_to_combined_slot() {
        let strength_only = br#"
specular_texture = "550e8400-e29b-41d4-a716-446655440031"
"#;
        let mut ctx = LoadContext::new(AssetId::new());
        let mat = PbrMaterialLoader.load(strength_only, &mut ctx).unwrap();
        assert!(mat.specular_texture.is_some());
        assert_eq!(ctx.dependencies.len(), 1);
        assert_eq!(mat.lobe_flags, MATERIAL_FLAG_SPECULAR);

        let combined = br#"
specular_texture = "550e8400-e29b-41d4-a716-446655440031"
specular_color_texture = "550e8400-e29b-41d4-a716-446655440031"
"#;
        let mut ctx = LoadContext::new(AssetId::new());
        let mat = PbrMaterialLoader.load(combined, &mut ctx).unwrap();
        let combined_id: AssetId = "550e8400-e29b-41d4-a716-446655440031".parse().unwrap();
        assert_eq!(mat.specular_texture.as_ref().unwrap().id(), combined_id);
        assert_eq!(ctx.dependencies, vec![combined_id]);
        assert_eq!(
            distinct_specular_texture_ids(Some(combined_id), Some(combined_id)),
            None
        );

        let distinct = br#"
specular_texture = "550e8400-e29b-41d4-a716-446655440031"
specular_color_texture = "550e8400-e29b-41d4-a716-446655440032"
"#;
        let mut ctx = LoadContext::new(AssetId::new());
        let mat = PbrMaterialLoader.load(distinct, &mut ctx).unwrap();
        assert!(mat.specular_texture.is_some());
        assert_eq!(ctx.dependencies.len(), 1);
        let factor_id: AssetId = "550e8400-e29b-41d4-a716-446655440031".parse().unwrap();
        let color_id: AssetId = "550e8400-e29b-41d4-a716-446655440032".parse().unwrap();
        assert_eq!(ctx.dependencies[0], color_id);
        assert_eq!(
            distinct_specular_texture_ids(Some(factor_id), Some(color_id)),
            Some((factor_id, color_id))
        );
    }

    #[test]
    fn transmission_defaults_absent_and_round_trips() {
        // Old .acaciadata files never wrote transmission/volume keys; they
        // must keep loading solid (transmission 0, thickness 0, white
        // attenuation, distance 0 = infinity, no lobe flag, deferred routing).
        let mut ctx = LoadContext::new(AssetId::new());
        let pbr_default = PbrMaterialLoader.load(b"", &mut ctx).unwrap();
        assert_eq!(pbr_default.transmission, 0.0);
        assert!(pbr_default.transmission_texture.is_none());
        assert_eq!(pbr_default.thickness, 0.0);
        assert!(pbr_default.thickness_texture.is_none());
        assert_eq!(pbr_default.attenuation_color, [1.0, 1.0, 1.0]);
        assert_eq!(pbr_default.attenuation_distance, 0.0);
        assert_eq!(pbr_default.lobe_flags, 0);
        assert!(pbr_default
            .pass_info()
            .passes
            .contains(MaterialPassMask::GBUFFER));

        // Authoring the lobe parses the emitter's keys verbatim and flips the
        // transmission flag, which routes the opaque draw to the forward
        // transmissive pass (not GBUFFER, not TRANSPARENT).
        let toml = br#"
transmission = 0.9
transmission_texture = "550e8400-e29b-41d4-a716-446655440040"
thickness = 0.25
thickness_texture = "550e8400-e29b-41d4-a716-446655440041"
attenuation_color = [0.4, 0.9, 0.6]
attenuation_distance = 0.5
"#;
        let mut ctx = LoadContext::new(AssetId::new());
        let mat = PbrMaterialLoader.load(toml, &mut ctx).unwrap();
        assert_eq!(mat.transmission, 0.9);
        assert!(mat.transmission_texture.is_some());
        assert_eq!(mat.thickness, 0.25);
        assert!(mat.thickness_texture.is_some());
        assert_eq!(mat.attenuation_color, [0.4, 0.9, 0.6]);
        assert_eq!(mat.attenuation_distance, 0.5);
        assert_eq!(ctx.dependencies.len(), 2);
        assert_eq!(mat.lobe_flags, MATERIAL_FLAG_TRANSMISSION);
        assert!(mat
            .pass_info()
            .passes
            .contains(MaterialPassMask::FORWARD_TRANSMISSIVE));
        assert!(!mat.pass_info().passes.contains(MaterialPassMask::GBUFFER));
        assert!(!mat
            .pass_info()
            .passes
            .contains(MaterialPassMask::TRANSPARENT));
    }

    #[test]
    fn transmission_texture_alone_sets_lobe_flag() {
        // A transmission texture with a zero scalar still uses transmission,
        // so the lobe flag (and transmissive routing) must engage.
        let toml = br#"
transmission_texture = "550e8400-e29b-41d4-a716-446655440040"
"#;
        let mut ctx = LoadContext::new(AssetId::new());
        let mat = PbrMaterialLoader.load(toml, &mut ctx).unwrap();
        assert_eq!(mat.transmission, 0.0);
        assert!(mat.transmission_texture.is_some());
        assert_eq!(mat.lobe_flags, MATERIAL_FLAG_TRANSMISSION);
    }

    #[test]
    fn volume_keys_without_transmission_stay_deferred() {
        // Thickness/attenuation only shape how transmitted light travels;
        // without transmission there is no transmitted light, so volume keys
        // alone must not flip any lobe flag or leave the deferred path.
        let toml = br#"
thickness = 1.0
attenuation_color = [0.5, 0.5, 0.5]
attenuation_distance = 2.0
"#;
        let mut ctx = LoadContext::new(AssetId::new());
        let mat = PbrMaterialLoader.load(toml, &mut ctx).unwrap();
        assert_eq!(mat.thickness, 1.0);
        assert_eq!(mat.lobe_flags, 0);
        assert!(mat.pass_info().passes.contains(MaterialPassMask::GBUFFER));
    }

    #[test]
    fn anisotropy_defaults_absent_and_round_trips() {
        // Old .acaciadata files never wrote anisotropy keys; they must keep
        // loading isotropic (strength 0, rotation 0, no texture, no lobe flag,
        // deferred routing).
        let mut ctx = LoadContext::new(AssetId::new());
        let pbr_default = PbrMaterialLoader.load(b"", &mut ctx).unwrap();
        assert_eq!(pbr_default.anisotropy_strength, 0.0);
        assert_eq!(pbr_default.anisotropy_rotation, 0.0);
        assert!(pbr_default.anisotropy_texture.is_none());
        assert_eq!(pbr_default.lobe_flags, 0);
        assert!(pbr_default
            .pass_info()
            .passes
            .contains(MaterialPassMask::GBUFFER));

        // Authored anisotropy round-trips its contract keys and sets the
        // anisotropy lobe flag, routing the opaque draw to the forward path.
        let toml = br#"
anisotropy_strength = 0.75
anisotropy_rotation = 1.2
anisotropy_texture = "550e8400-e29b-41d4-a716-446655440050"
"#;
        let mut ctx = LoadContext::new(AssetId::new());
        let mat = PbrMaterialLoader.load(toml, &mut ctx).unwrap();
        assert_eq!(mat.anisotropy_strength, 0.75);
        assert_eq!(mat.anisotropy_rotation, 1.2);
        assert!(mat.anisotropy_texture.is_some());
        assert_eq!(mat.lobe_flags, MATERIAL_FLAG_ANISOTROPY);
        assert!(mat
            .pass_info()
            .passes
            .contains(MaterialPassMask::FORWARD_PBR));
        assert!(!mat.pass_info().passes.contains(MaterialPassMask::GBUFFER));
    }

    #[test]
    fn anisotropy_strength_clamps_to_signed_unit_range() {
        // The Filament/glTF strength is in [-1, 1]; the sign selects the
        // stretch axis. Out-of-range authored values clamp rather than reject.
        let toml = br#"
anisotropy_strength = -2.5
"#;
        let mut ctx = LoadContext::new(AssetId::new());
        let mat = PbrMaterialLoader.load(toml, &mut ctx).unwrap();
        assert_eq!(mat.anisotropy_strength, -1.0);
        assert_eq!(mat.lobe_flags, MATERIAL_FLAG_ANISOTROPY);
    }

    #[test]
    fn anisotropy_texture_alone_sets_lobe_flag() {
        // A direction/strength texture with a zero scalar still uses
        // anisotropy (the texture's B channel drives strength per texel), so
        // the lobe flag and forward routing must engage.
        let toml = br#"
anisotropy_texture = "550e8400-e29b-41d4-a716-446655440050"
"#;
        let mut ctx = LoadContext::new(AssetId::new());
        let mat = PbrMaterialLoader.load(toml, &mut ctx).unwrap();
        assert_eq!(mat.anisotropy_strength, 0.0);
        assert!(mat.anisotropy_texture.is_some());
        assert_eq!(mat.lobe_flags, MATERIAL_FLAG_ANISOTROPY);
    }

    #[test]
    fn anisotropy_rotation_alone_stays_isotropic() {
        // A rotation with no strength and no texture does not stretch an
        // isotropic highlight, so it must not flip the lobe flag or leave the
        // deferred path. The rotation value still round-trips for the case
        // where a later edit adds strength.
        let toml = br#"
anisotropy_rotation = 0.9
"#;
        let mut ctx = LoadContext::new(AssetId::new());
        let mat = PbrMaterialLoader.load(toml, &mut ctx).unwrap();
        assert_eq!(mat.anisotropy_rotation, 0.9);
        assert_eq!(mat.anisotropy_strength, 0.0);
        assert!(mat.anisotropy_texture.is_none());
        assert_eq!(mat.lobe_flags, 0);
        assert!(mat.pass_info().passes.contains(MaterialPassMask::GBUFFER));
    }

    #[test]
    fn load_stylized_material_with_texture_deps() {
        let toml = br#"
base_color = [0.9, 0.8, 0.7, 1.0]
shade_color = [0.5, 0.4, 0.7, 1.0]
rim_color = [0.8, 0.7, 1.0, 0.5]
outline_color = [0.02, 0.02, 0.03, 1.0]
albedo_texture = "550e8400-e29b-41d4-a716-446655440000"
normal_texture = "550e8400-e29b-41d4-a716-446655440001"
shade_texture = "550e8400-e29b-41d4-a716-446655440002"
shade_mask_texture = "550e8400-e29b-41d4-a716-446655440003"
matcap_texture = "550e8400-e29b-41d4-a716-446655440004"
matcap_mask_texture = "550e8400-e29b-41d4-a716-446655440005"
shadow_strength = 0.7
shadow_threshold = 0.45
shadow_softness = 0.12
matcap_strength = 0.35
rim_strength = 0.2
rim_width = 2.5
outline_width = 0.1
double_sided = false
"#;
        let mut ctx = LoadContext::new(AssetId::new());
        let mat = StylizedMaterialLoader.load(toml, &mut ctx).unwrap();
        assert_eq!(mat.base_color, [0.9, 0.8, 0.7, 1.0]);
        assert_eq!(mat.shade_color, [0.5, 0.4, 0.7, 1.0]);
        assert_eq!(mat.rim_color, [0.8, 0.7, 1.0, 0.5]);
        assert_eq!(mat.outline_color, [0.02, 0.02, 0.03, 1.0]);
        assert_eq!(mat.shadow_strength, 0.7);
        assert_eq!(mat.shadow_threshold, 0.45);
        assert_eq!(mat.shadow_softness, 0.12);
        assert_eq!(mat.matcap_strength, 0.35);
        assert_eq!(mat.rim_strength, 0.2);
        assert_eq!(mat.rim_width, 2.5);
        assert_eq!(mat.outline_width, 0.1);
        assert!(!mat.double_sided);
        assert_eq!(ctx.dependencies.len(), 6);
        assert!(mat.albedo_texture.is_some());
        assert!(mat.normal_texture.is_some());
        assert!(mat.shade_texture.is_some());
        assert!(mat.shade_mask_texture.is_some());
        assert!(mat.matcap_texture.is_some());
        assert!(mat.matcap_mask_texture.is_some());
    }

    #[test]
    fn load_invalid_toml_fails() {
        let toml = b"this is not valid toml {{{{";
        let mut ctx = LoadContext::new(AssetId::new());
        let result = MaterialLoader.load(toml, &mut ctx);
        assert!(result.is_err());
        match result.unwrap_err() {
            AssetError::Deserialize(_) => {}
            other => panic!("expected Deserialize error, got: {other:?}"),
        }
    }
}
