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
    let Some(uuid_str) = value else {
        return Ok(None);
    };
    let id: AssetId = uuid_str
        .parse()
        .map_err(|e: acacia_core::AssetIdParseError| AssetError::Deserialize(e.to_string()))?;
    ctx.add_dependency(id);
    Ok(Some(Handle::<Image>::new(id)))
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
        // A material "uses" sheen when any sheen color component is non-zero or a
        // sheen color texture is bound (a black tint with no texture contributes
        // nothing). Only then does it set the sheen lobe flag; a sheen-free
        // material keeps the bit clear and, absent any other lobe, the deferred
        // G-buffer routing. Old `.acaciadata` files (no sheen keys) load with a
        // black tint and no flag.
        if sheen_color.iter().any(|&c| c > 0.0) || sheen_color_texture.is_some() {
            lobe_flags |= crate::material::MATERIAL_FLAG_SHEEN;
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
            clearcoat_roughness_texture: parse_texture_handle(
                def.clearcoat_roughness_texture.as_deref(),
                ctx,
            )?,
            clearcoat_normal_texture: parse_texture_handle(
                def.clearcoat_normal_texture.as_deref(),
                ctx,
            )?,
            sheen_color,
            sheen_roughness: def.sheen_roughness.clamp(0.0, 1.0),
            sheen_color_texture,
            sheen_roughness_texture: parse_texture_handle(
                def.sheen_roughness_texture.as_deref(),
                ctx,
            )?,
            lobe_flags,
            samplers: [
                def.base_color_sampler,
                def.normal_sampler,
                def.metallic_roughness_sampler,
                def.occlusion_sampler,
                def.emissive_sampler,
                def.alpha_sampler,
                // Clearcoat and sheen slots reuse the repeat+linear default
                // sampler; the emitter does not author per-slot samplers for
                // the extension lobes.
                TextureSampler::default(),
                TextureSampler::default(),
                TextureSampler::default(),
                TextureSampler::default(),
                TextureSampler::default(),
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
        Material, MaterialPassMask, SamplerFilter, SamplerWrap, MATERIAL_FLAG_CLEARCOAT,
        MATERIAL_FLAG_SHEEN,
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
