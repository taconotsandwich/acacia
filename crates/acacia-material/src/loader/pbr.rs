use super::*;
use crate::{Eye, Hair, ShadingModel};

#[derive(Deserialize)]
struct PbrMaterialDef {
    lobe_flags: Option<u32>,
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
    emissive_texture: Option<String>,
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
    clearcoat_normal_texture: Option<String>,
    // Sheen lobe (glTF KHR_materials_sheen / FBX sheen). V1 defines absent
    // keys as a sheen-free material with a black tint. The key names mirror
    // the model-import emitter exactly.
    #[serde(default)]
    sheen_color: [f32; 3],
    #[serde(default)]
    sheen_roughness: f32,
    sheen_color_texture: Option<String>,
    // Index of refraction (glTF KHR_materials_ior). V1 defines an absent key as
    // the glTF-neutral 1.5 (F0 = 0.04).
    #[serde(default = "default_ior")]
    ior: f32,
    // Packed specular tint in RGB and strength in A.
    #[serde(default = "default_true_f32")]
    specular: f32,
    #[serde(default = "default_white")]
    specular_color: [f32; 3],
    specular_texture: Option<String>,
    // Transmission lobe (glTF KHR_materials_transmission). Absent keys default
    // to a fully diffuse (non-transmissive) material.
    #[serde(default)]
    transmission: f32,
    transmission_texture: Option<String>,
    // Volume extension (glTF KHR_materials_volume). `attenuation_distance`
    // 0.0 is the serialized form of glTF's +infinity default (no absorption).
    #[serde(default)]
    thickness: f32,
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
    // The shading model, "standard" when absent, "hair" or "eye". A Hair
    // surface runs its strands along the anisotropy direction, an Eye one
    // refracts through its cornea onto the iris the coat textures lay out;
    // neither has extension lobes.
    #[serde(default)]
    shading_model: String,
    #[serde(default = "default_hair_specular")]
    hair_specular: f32,
    #[serde(default = "default_hair_shift")]
    hair_shift: f32,
    #[serde(default)]
    hair_scatter: f32,
    #[serde(default = "default_cornea_ior")]
    cornea_ior: f32,
    #[serde(default)]
    iris_depth: f32,
    diffusion_profile: Option<String>,
    #[serde(default = "default_true_f32")]
    subsurface_mask: f32,
    #[serde(default = "default_true_f32")]
    subsurface_thickness: f32,
    #[serde(default)]
    base_color_sampler: TextureSampler,
    #[serde(default)]
    normal_sampler: TextureSampler,
    #[serde(default)]
    metallic_roughness_sampler: TextureSampler,
    #[serde(default)]
    emissive_sampler: TextureSampler,
    #[serde(default)]
    clearcoat_sampler: TextureSampler,
    #[serde(default)]
    clearcoat_normal_sampler: TextureSampler,
    #[serde(default)]
    sheen_color_sampler: TextureSampler,
    #[serde(default)]
    specular_sampler: TextureSampler,
    #[serde(default)]
    transmission_sampler: TextureSampler,
    #[serde(default)]
    anisotropy_sampler: TextureSampler,
}

fn default_hair_specular() -> f32 {
    Hair::default().specular
}

fn default_hair_shift() -> f32 {
    Hair::default().shift
}

fn default_cornea_ior() -> f32 {
    Eye::default().cornea_ior
}

fn parse_shading_model(s: &str) -> Result<ShadingModel, AssetError> {
    match s {
        "" | "standard" => Ok(ShadingModel::Standard),
        "hair" => Ok(ShadingModel::Hair),
        "eye" => Ok(ShadingModel::Eye),
        _ => Err(AssetError::Deserialize(format!("unknown shading_model: {s}"))),
    }
}

/// Loads `.acaciadata` files with header `type = "acacia.material.pbrmaterial"`
/// into [`PbrMaterial`].
pub struct PbrMaterialLoader;

impl AssetLoader for PbrMaterialLoader {
    type Asset = PbrMaterial;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<PbrMaterial, AssetError> {
        let def: PbrMaterialDef = decode_material_definition(bytes)?;

        let diffusion_profile = parse_asset_handle::<crate::DiffusionProfile>(def.diffusion_profile.as_deref(), ctx)?;
        let clearcoat = def.clearcoat.clamp(0.0, 1.0);
        let clearcoat_texture = parse_asset_handle(def.clearcoat_texture.as_deref(), ctx)?;
        let clearcoat_normal_texture = parse_asset_handle(def.clearcoat_normal_texture.as_deref(), ctx)?;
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
        let sheen_color_texture = parse_asset_handle(def.sheen_color_texture.as_deref(), ctx)?;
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
        let specular_texture = parse_asset_handle(def.specular_texture.as_deref(), ctx)?;
        // A material "uses" the specular lobe when its strength or tint is
        // away from (1.0, white): they scale the base F0, which the G-buffer
        // cannot carry. The IOR sets that F0, which the G-buffer does carry,
        // so it alone keeps the deferred routing.
        if specular != 1.0 || specular_color != [1.0, 1.0, 1.0] || specular_texture.is_some() {
            lobe_flags |= crate::material::MATERIAL_FLAG_SPECULAR;
        }

        let transmission = def.transmission.clamp(0.0, 1.0);
        let transmission_texture = parse_asset_handle(def.transmission_texture.as_deref(), ctx)?;
        // A material "uses" transmission when the factor is non-zero or a
        // transmission texture is bound. The flag routes the draw to the
        // forward transmissive pass (after the scene-color snapshot); this is
        // glass-like light transport, not alpha blending, so alpha mode is not
        // consulted here.
        if transmission > 0.0 || (transmission_texture.is_some() && diffusion_profile.is_none()) {
            lobe_flags |= crate::material::MATERIAL_FLAG_TRANSMISSION;
        }

        let anisotropy_strength = def.anisotropy_strength.clamp(-1.0, 1.0);
        let anisotropy_texture = parse_asset_handle(def.anisotropy_texture.as_deref(), ctx)?;
        // A material "uses" anisotropy when the (clamped) strength is non-zero
        // or a direction/strength texture is bound. A rotation on its own does
        // not stretch an isotropic highlight, so it never sets the flag; the
        // material stays isotropic and keeps deferred G-buffer routing.
        if anisotropy_strength != 0.0 || anisotropy_texture.is_some() {
            lobe_flags |= crate::material::MATERIAL_FLAG_ANISOTROPY;
        }

        let lobe_flags = def
            .lobe_flags
            .map_or(lobe_flags, |flags| flags & crate::material::MATERIAL_LOBE_FLAGS);
        let mut material = PbrMaterial {
            base_color: acacia_core::Color::new(
                def.base_color[0],
                def.base_color[1],
                def.base_color[2],
                def.base_color[3],
            ),
            metallic: def.metallic.clamp(0.0, 1.0),
            roughness: def.roughness.clamp(0.04, 1.0),
            albedo_texture: parse_asset_handle(def.albedo_texture.as_deref(), ctx)?,
            albedo_runtime_texture: None,
            normal_texture: parse_asset_handle(def.normal_texture.as_deref(), ctx)?,
            metallic_roughness_texture: parse_asset_handle(def.metallic_roughness_texture.as_deref(), ctx)?,
            emissive_color: def.emissive_color,
            emissive_texture: parse_asset_handle(def.emissive_texture.as_deref(), ctx)?,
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
            clearcoat_normal_texture,
            sheen_color,
            sheen_roughness: def.sheen_roughness.clamp(0.0, 1.0),
            sheen_color_texture,
            ior,
            specular,
            specular_color,
            specular_texture,
            transmission,
            transmission_texture,
            thickness: def.thickness.max(0.0),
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
            shading_model: parse_shading_model(&def.shading_model)?,
            hair_specular: def.hair_specular.clamp(0.0, 1.0),
            hair_shift: def.hair_shift,
            hair_scatter: def.hair_scatter.clamp(0.0, 1.0),
            cornea_ior: def.cornea_ior.max(1.0),
            iris_depth: def.iris_depth.max(0.0),
            diffusion_profile,
            subsurface_mask: def.subsurface_mask,
            subsurface_thickness: def.subsurface_thickness,
            samplers: [
                def.base_color_sampler,
                def.normal_sampler,
                def.metallic_roughness_sampler,
                def.emissive_sampler,
                def.clearcoat_sampler,
                def.clearcoat_normal_sampler,
                def.sheen_color_sampler,
                def.specular_sampler,
                def.transmission_sampler,
                def.anisotropy_sampler,
            ],
        };
        material
            .validate_subsurface()
            .map_err(|error| AssetError::Deserialize(error.to_owned()))?;
        material.normalize_samplers();
        Ok(material)
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}
