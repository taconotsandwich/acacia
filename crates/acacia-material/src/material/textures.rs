use acacia_core::{FilterMode, TextureWrapMode};

use super::*;

fn address_mode(wrap: TextureWrapMode) -> acacia_gpu::api::AddressMode {
    match wrap {
        TextureWrapMode::Repeat => acacia_gpu::api::AddressMode::Repeat,
        TextureWrapMode::Clamp => acacia_gpu::api::AddressMode::ClampToEdge,
        TextureWrapMode::Mirror => acacia_gpu::api::AddressMode::MirrorRepeat,
    }
}

fn default_linear_filter() -> FilterMode {
    FilterMode::Linear
}

/// Authored per-texture GPU sampler settings for a single 3D material texture
/// slot. Defaults to repeat wrap on both axes with linear mag/min/mip filtering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextureSampler {
    #[serde(default)]
    pub wrap_u: TextureWrapMode,
    #[serde(default)]
    pub wrap_v: TextureWrapMode,
    #[serde(default = "default_linear_filter")]
    pub mag: FilterMode,
    #[serde(default = "default_linear_filter")]
    pub min: FilterMode,
    #[serde(default = "default_linear_filter")]
    pub mip: FilterMode,
}

impl Default for TextureSampler {
    fn default() -> Self {
        Self {
            wrap_u: TextureWrapMode::Repeat,
            wrap_v: TextureWrapMode::Repeat,
            mag: FilterMode::Linear,
            min: FilterMode::Linear,
            mip: FilterMode::Linear,
        }
    }
}

impl TextureSampler {
    /// The wgpu sampler descriptor for these settings. Deduplicated by
    /// [`SamplerCache`] on the descriptor contents (the label is not hashed).
    pub fn descriptor(&self) -> acacia_gpu::api::SamplerDescriptor<'static> {
        acacia_gpu::api::SamplerDescriptor {
            label: Some("material_texture_sampler"),
            address_mode_u: address_mode(self.wrap_u),
            address_mode_v: address_mode(self.wrap_v),
            mag_filter: self.mag,
            min_filter: self.min,
            mipmap_filter: self.mip,
            ..Default::default()
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct BaseTextureSource<'a> {
    pub asset: Option<&'a Handle<Texture>>,
    pub runtime: Option<GpuHandle<RuntimeTexture>>,
    pub sampler: TextureSampler,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct AssetTextureSource<'a> {
    pub asset: Option<&'a Handle<Texture>>,
    pub sampler: TextureSampler,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct UnlitTextureSources<'a> {
    pub base: BaseTextureSource<'a>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct LitTextureSources<'a> {
    pub base: BaseTextureSource<'a>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PbrTextureSources<'a> {
    pub base: BaseTextureSource<'a>,
    pub normal: AssetTextureSource<'a>,
    pub metallic_roughness: AssetTextureSource<'a>,
    pub emissive: AssetTextureSource<'a>,
    pub clearcoat: AssetTextureSource<'a>,
    pub clearcoat_normal: AssetTextureSource<'a>,
    pub sheen_color: AssetTextureSource<'a>,
    pub specular: AssetTextureSource<'a>,
    pub transmission: AssetTextureSource<'a>,
    pub anisotropy: AssetTextureSource<'a>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct StylizedTextureSources<'a> {
    pub base: BaseTextureSource<'a>,
    pub normal: AssetTextureSource<'a>,
    pub shade: AssetTextureSource<'a>,
    pub shade_mask: AssetTextureSource<'a>,
    pub matcap: AssetTextureSource<'a>,
    pub matcap_mask: AssetTextureSource<'a>,
    pub rim_mask: AssetTextureSource<'a>,
    pub outline_mask: AssetTextureSource<'a>,
}

#[derive(Clone, Copy, Debug)]
pub enum MaterialTextureSources<'a> {
    Unlit(UnlitTextureSources<'a>),
    Lit(LitTextureSources<'a>),
    Pbr(PbrTextureSources<'a>),
    Stylized(StylizedTextureSources<'a>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolvedTextureBinding {
    pub texture: TextureHandle,
    pub sampler: SamplerHandle,
    pub ready: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnlitTextureBindings {
    pub base: ResolvedTextureBinding,
}

impl UnlitTextureBindings {
    pub fn slots(self) -> [ResolvedTextureBinding; 1] {
        [self.base]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LitTextureBindings {
    pub base: ResolvedTextureBinding,
}

impl LitTextureBindings {
    pub fn slots(self) -> [ResolvedTextureBinding; 1] {
        [self.base]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PbrTextureBindings {
    pub base: ResolvedTextureBinding,
    pub normal: ResolvedTextureBinding,
    pub metallic_roughness: ResolvedTextureBinding,
    pub emissive: ResolvedTextureBinding,
    pub clearcoat: ResolvedTextureBinding,
    pub clearcoat_normal: ResolvedTextureBinding,
    pub sheen_color: ResolvedTextureBinding,
    pub specular: ResolvedTextureBinding,
    pub transmission: ResolvedTextureBinding,
    pub anisotropy: ResolvedTextureBinding,
}

impl PbrTextureBindings {
    pub fn slots(self) -> [ResolvedTextureBinding; PBR_TEXTURE_SLOT_COUNT] {
        [
            self.base,
            self.normal,
            self.metallic_roughness,
            self.emissive,
            self.clearcoat,
            self.clearcoat_normal,
            self.sheen_color,
            self.specular,
            self.transmission,
            self.anisotropy,
        ]
    }

    pub fn texture_handles(self) -> [TextureHandle; PBR_TEXTURE_SLOT_COUNT] {
        self.slots().map(|binding| binding.texture)
    }

    pub fn sampler_handles(self) -> [SamplerHandle; PBR_TEXTURE_SLOT_COUNT] {
        self.slots().map(|binding| binding.sampler)
    }

    pub fn ready_mask(self) -> u32 {
        self.slots()
            .into_iter()
            .enumerate()
            .fold(0, |mask, (slot, binding)| mask | (u32::from(binding.ready) << slot))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StylizedTextureBindings {
    pub base: ResolvedTextureBinding,
    pub normal: ResolvedTextureBinding,
    pub shade: ResolvedTextureBinding,
    pub shade_mask: ResolvedTextureBinding,
    pub matcap: ResolvedTextureBinding,
    pub matcap_mask: ResolvedTextureBinding,
    pub rim_mask: ResolvedTextureBinding,
    pub outline_mask: ResolvedTextureBinding,
}

impl StylizedTextureBindings {
    pub fn slots(self) -> [ResolvedTextureBinding; 8] {
        [
            self.base,
            self.normal,
            self.shade,
            self.shade_mask,
            self.matcap,
            self.matcap_mask,
            self.rim_mask,
            self.outline_mask,
        ]
    }

    pub fn ready_mask(self) -> u32 {
        self.slots()
            .into_iter()
            .enumerate()
            .fold(0, |mask, (slot, binding)| mask | (u32::from(binding.ready) << slot))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaterialTextureBindings {
    Unlit(UnlitTextureBindings),
    Lit(LitTextureBindings),
    Pbr(PbrTextureBindings),
    Stylized(StylizedTextureBindings),
}

impl MaterialTextureBindings {
    pub fn pipeline_kind(self) -> MaterialPipelineKind {
        match self {
            Self::Unlit(_) => MaterialPipelineKind::Unlit,
            Self::Lit(_) => MaterialPipelineKind::Lit,
            Self::Pbr(_) => MaterialPipelineKind::Pbr,
            Self::Stylized(_) => MaterialPipelineKind::Stylized,
        }
    }

    pub fn base(self) -> ResolvedTextureBinding {
        match self {
            Self::Unlit(bindings) => bindings.base,
            Self::Lit(bindings) => bindings.base,
            Self::Pbr(bindings) => bindings.base,
            Self::Stylized(bindings) => bindings.base,
        }
    }
}
