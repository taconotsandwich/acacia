use acacia_render::material::TextureSampler;

use super::*;

#[derive(Clone, Copy, Debug, Default)]
pub struct AssetTextureSource<'a> {
    pub asset: Option<&'a Handle<Texture>>,
    pub sampler: TextureSampler,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct UnlitTextureSources<'a> {
    pub base: AssetTextureSource<'a>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct LitTextureSources<'a> {
    pub base: AssetTextureSource<'a>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PbrTextureSources<'a> {
    pub base: AssetTextureSource<'a>,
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
    pub base: AssetTextureSource<'a>,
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

impl MaterialTextureSources<'_> {
    pub fn pipeline_kind(&self) -> MaterialPipelineKind {
        match self {
            Self::Unlit(_) => MaterialPipelineKind::Unlit,
            Self::Lit(_) => MaterialPipelineKind::Lit,
            Self::Pbr(_) => MaterialPipelineKind::Pbr,
            Self::Stylized(_) => MaterialPipelineKind::Stylized,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolvedTextureBinding {
    pub texture: GpuTextureId,
    pub sampler: GpuSamplerId,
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

    pub fn texture_handles(self) -> [GpuTextureId; PBR_TEXTURE_SLOT_COUNT] {
        self.slots().map(|binding| binding.texture)
    }

    pub fn sampler_handles(self) -> [GpuSamplerId; PBR_TEXTURE_SLOT_COUNT] {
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

    /// The binding of texture slot `slot`, numbered as `slots` orders them.
    pub(crate) fn slot_mut(&mut self, slot: usize) -> Option<&mut ResolvedTextureBinding> {
        match (self, slot) {
            (Self::Unlit(bindings), 0) => Some(&mut bindings.base),
            (Self::Lit(bindings), 0) => Some(&mut bindings.base),
            (Self::Pbr(bindings), slot) => match slot {
                0 => Some(&mut bindings.base),
                1 => Some(&mut bindings.normal),
                2 => Some(&mut bindings.metallic_roughness),
                3 => Some(&mut bindings.emissive),
                4 => Some(&mut bindings.clearcoat),
                5 => Some(&mut bindings.clearcoat_normal),
                6 => Some(&mut bindings.sheen_color),
                7 => Some(&mut bindings.specular),
                8 => Some(&mut bindings.transmission),
                9 => Some(&mut bindings.anisotropy),
                _ => None,
            },
            (Self::Stylized(bindings), slot) => match slot {
                0 => Some(&mut bindings.base),
                1 => Some(&mut bindings.normal),
                2 => Some(&mut bindings.shade),
                3 => Some(&mut bindings.shade_mask),
                4 => Some(&mut bindings.matcap),
                5 => Some(&mut bindings.matcap_mask),
                6 => Some(&mut bindings.rim_mask),
                7 => Some(&mut bindings.outline_mask),
                _ => None,
            },
            (Self::Unlit(_) | Self::Lit(_), _) => None,
        }
    }
}
