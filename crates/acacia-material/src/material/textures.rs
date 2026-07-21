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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MaterialTextureBindings {
    pub base: TextureHandle,
    pub normal: TextureHandle,
    pub metallic_roughness: TextureHandle,
    pub occlusion: TextureHandle,
    pub emissive: TextureHandle,
    pub alpha: TextureHandle,
    /// Clearcoat lobe textures (slots 6-8): coat strength, coat roughness and
    /// an independent coat normal map. Resolve to the base/white fallback when
    /// the material declares no clearcoat texture.
    pub clearcoat: TextureHandle,
    pub clearcoat_roughness: TextureHandle,
    pub clearcoat_normal: TextureHandle,
    /// Sheen lobe textures (slots 9-10): sheen color (RGB) and sheen roughness.
    /// Resolve to the base/white fallback when the material declares no sheen
    /// texture.
    pub sheen_color: TextureHandle,
    pub sheen_roughness: TextureHandle,
    /// Specular/transmission/volume lobe textures (slots 11-13): combined
    /// specular map (F0 color RGB, strength A), transmission factor and volume
    /// thickness. Resolve to the base/white fallback when the material declares
    /// no such texture.
    pub specular: TextureHandle,
    pub transmission: TextureHandle,
    pub thickness: TextureHandle,
    /// Anisotropy lobe direction/strength map (slot 14): RG = tangent-space
    /// direction, B = strength multiplier (KHR_materials_anisotropy). Resolves
    /// to the base/white fallback when the material declares no such texture.
    pub anisotropy: TextureHandle,
    /// Resolved GPU sampler per texture slot, indexed by PBR slot order
    /// (0=base_color, 1=normal, 2=metallic_roughness, 3=occlusion, 4=emissive,
    /// 5=alpha, 6=clearcoat, 7=clearcoat_roughness, 8=clearcoat_normal,
    /// 9=sheen_color, 10=sheen_roughness, 11=specular, 12=transmission,
    /// 13=thickness, 14=anisotropy). Slots 11-14 share one GPU sampler binding,
    /// so only `samplers[11]` of the last four is bound.
    pub samplers: [SamplerHandle; PBR_TEXTURE_SLOT_COUNT],
    pub ready_mask: u32,
    pub versions: [u64; PBR_TEXTURE_SLOT_COUNT],
}

impl MaterialTextureBindings {
    pub fn base_ready(self) -> bool {
        self.ready_mask & PBR_TEXTURE_BASE_COLOR != 0
    }

    pub fn texture_handles(self) -> [TextureHandle; PBR_TEXTURE_SLOT_COUNT] {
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
}
