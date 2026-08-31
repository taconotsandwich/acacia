use super::*;

/// Per-texture GPU sampler wrap mode for a 3D material texture slot.
///
/// Mirrors the sprite pipeline's `SpriteWrap` serde style but defaults to the
/// 3D convention (`Repeat`) so authored meshes with UVs outside `[0, 1]` tile
/// as expected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SamplerWrap {
    /// Tile the texture: UV outside `[0, 1]` wraps around.
    #[default]
    Repeat,
    /// Clamp UV outside `[0, 1]` to the edge texel.
    Clamp,
    /// Mirror at each unit boundary.
    Mirror,
}

impl SamplerWrap {
    fn address_mode(self) -> acacia_gpu::api::AddressMode {
        match self {
            SamplerWrap::Repeat => acacia_gpu::api::AddressMode::Repeat,
            SamplerWrap::Clamp => acacia_gpu::api::AddressMode::ClampToEdge,
            SamplerWrap::Mirror => acacia_gpu::api::AddressMode::MirrorRepeat,
        }
    }
}

/// Per-texture GPU sampler filter mode for a 3D material texture slot.
///
/// Mirrors the sprite pipeline's `SpriteFilter` serde style but defaults to the
/// 3D convention (`Linear`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SamplerFilter {
    /// Bilinear sampling.
    #[default]
    Linear,
    /// Nearest-neighbour sampling.
    Nearest,
}

impl SamplerFilter {
    fn filter_mode(self) -> acacia_gpu::api::FilterMode {
        match self {
            SamplerFilter::Linear => acacia_gpu::api::FilterMode::Linear,
            SamplerFilter::Nearest => acacia_gpu::api::FilterMode::Nearest,
        }
    }

    fn mipmap_filter_mode(self) -> acacia_gpu::api::MipmapFilterMode {
        match self {
            SamplerFilter::Linear => acacia_gpu::api::MipmapFilterMode::Linear,
            SamplerFilter::Nearest => acacia_gpu::api::MipmapFilterMode::Nearest,
        }
    }
}

/// Authored per-texture GPU sampler settings for a single 3D material texture
/// slot. Defaults to repeat wrap on both axes with linear mag/min/mip filtering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TextureSampler {
    #[serde(default)]
    pub wrap_u: SamplerWrap,
    #[serde(default)]
    pub wrap_v: SamplerWrap,
    #[serde(default)]
    pub mag: SamplerFilter,
    #[serde(default)]
    pub min: SamplerFilter,
    #[serde(default)]
    pub mip: SamplerFilter,
}

impl TextureSampler {
    /// The wgpu sampler descriptor for these settings. Deduplicated by
    /// [`SamplerCache`] on the descriptor contents (the label is not hashed).
    pub fn descriptor(&self) -> acacia_gpu::api::SamplerDescriptor<'static> {
        acacia_gpu::api::SamplerDescriptor {
            label: Some("material_texture_sampler"),
            address_mode_u: self.wrap_u.address_mode(),
            address_mode_v: self.wrap_v.address_mode(),
            mag_filter: self.mag.filter_mode(),
            min_filter: self.min.filter_mode(),
            mipmap_filter: self.mip.mipmap_filter_mode(),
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
    pub occlusion: AssetTextureSource<'a>,
    pub emissive: AssetTextureSource<'a>,
    pub alpha: AssetTextureSource<'a>,
    pub clearcoat: AssetTextureSource<'a>,
    pub clearcoat_roughness: AssetTextureSource<'a>,
    pub clearcoat_normal: AssetTextureSource<'a>,
    pub sheen_color: AssetTextureSource<'a>,
    pub sheen_roughness: AssetTextureSource<'a>,
    pub specular: AssetTextureSource<'a>,
    pub transmission: AssetTextureSource<'a>,
    pub thickness: AssetTextureSource<'a>,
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
    pub asset_id: Option<AssetId>,
    pub runtime_id: Option<u64>,
    pub ready: bool,
    pub version: u64,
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
    pub occlusion: ResolvedTextureBinding,
    pub emissive: ResolvedTextureBinding,
    pub alpha: ResolvedTextureBinding,
    pub clearcoat: ResolvedTextureBinding,
    pub clearcoat_roughness: ResolvedTextureBinding,
    pub clearcoat_normal: ResolvedTextureBinding,
    pub sheen_color: ResolvedTextureBinding,
    pub sheen_roughness: ResolvedTextureBinding,
    pub specular: ResolvedTextureBinding,
    pub transmission: ResolvedTextureBinding,
    pub thickness: ResolvedTextureBinding,
    pub anisotropy: ResolvedTextureBinding,
}

impl PbrTextureBindings {
    pub fn slots(self) -> [ResolvedTextureBinding; PBR_TEXTURE_SLOT_COUNT] {
        [
            self.base,
            self.normal,
            self.metallic_roughness,
            self.occlusion,
            self.emissive,
            self.alpha,
            self.clearcoat,
            self.clearcoat_roughness,
            self.clearcoat_normal,
            self.sheen_color,
            self.sheen_roughness,
            self.specular,
            self.transmission,
            self.thickness,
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
            .fold(0, |mask, (slot, binding)| {
                mask | (u32::from(binding.ready) << slot)
            })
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
            .fold(0, |mask, (slot, binding)| {
                mask | (u32::from(binding.ready) << slot)
            })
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
