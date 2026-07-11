use std::any::Any;
use std::collections::HashMap;

use acacia_core::AssetId;
use acacia_ecs::Resource;
use acacia_gpu::{
    BindGroupHandle, BindGroupLayoutHandle, BindGroupStore, BufferHandle, BufferStore, GpuDevice,
    Handle as GpuHandle, RuntimeTexture, SamplerCache, SamplerHandle, TextureHandle, TextureStore,
};
use acacia_image::Image;
use acacia_loader::Handle;
use acacia_render::MaterialId;
use serde::{Deserialize, Serialize};

/// Alpha blending/cutoff mode.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AlphaMode {
    Opaque,
    Cutoff(f32),
    Blend,
}

/// Built-in GPU pipeline family used by a material.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaterialPipelineKind {
    Unlit,
    Lit,
    Pbr,
    Stylized,
}

pub const PBR_TEXTURE_BASE_COLOR: u32 = 1 << 0;
pub const PBR_TEXTURE_NORMAL: u32 = 1 << 1;
pub const PBR_TEXTURE_METALLIC_ROUGHNESS: u32 = 1 << 2;
pub const PBR_TEXTURE_OCCLUSION: u32 = 1 << 3;
pub const PBR_TEXTURE_EMISSIVE: u32 = 1 << 4;
pub const PBR_TEXTURE_ALPHA: u32 = 1 << 5;
/// Clearcoat lobe texture-ready bits (slots 6-8): coat strength (R),
/// coat roughness (G) and an independent coat normal map. These live in the
/// same `texture_flags.x` word as the core slots above and MUST stay in
/// lockstep with the mirrored `PBR_TEXTURE_CLEARCOAT*` constants in
/// `shaders/pbr/gbuffer.wgsl`.
pub const PBR_TEXTURE_CLEARCOAT: u32 = 1 << 6;
pub const PBR_TEXTURE_CLEARCOAT_ROUGHNESS: u32 = 1 << 7;
pub const PBR_TEXTURE_CLEARCOAT_NORMAL: u32 = 1 << 8;
/// Sheen lobe texture-ready bits (slots 9-10): sheen color (RGB) and sheen
/// roughness (single channel). These live in the same `texture_flags.x` word as
/// the core slots above and MUST stay in lockstep with the mirrored
/// `PBR_TEXTURE_SHEEN_*` constants in `shaders/pbr/gbuffer.wgsl`.
pub const PBR_TEXTURE_SHEEN_COLOR: u32 = 1 << 9;
pub const PBR_TEXTURE_SHEEN_ROUGHNESS: u32 = 1 << 10;
/// Specular/transmission/volume lobe texture-ready bits (slots 11-13):
/// combined specular (F0 color in RGB, strength in A), transmission factor
/// (single channel) and volume thickness (single channel). These live in the
/// same `texture_flags.x` word as the core slots above and MUST stay in
/// lockstep with the mirrored `PBR_TEXTURE_*` constants in
/// `shaders/pbr/gbuffer.wgsl`.
pub const PBR_TEXTURE_SPECULAR: u32 = 1 << 11;
pub const PBR_TEXTURE_TRANSMISSION: u32 = 1 << 12;
pub const PBR_TEXTURE_THICKNESS: u32 = 1 << 13;
/// Anisotropy lobe texture-ready bit (slot 14): the KHR_materials_anisotropy
/// direction/strength map (RG = tangent-space direction, B = strength
/// multiplier). Lives in the same `texture_flags.x` word as the core slots
/// above and MUST stay in lockstep with the mirrored `PBR_TEXTURE_ANISOTROPY`
/// constant in `shaders/pbr/gbuffer.wgsl`. Shares the `ext_sampler` binding
/// (26) with the specular/transmission/thickness slots.
pub const PBR_TEXTURE_ANISOTROPY: u32 = 1 << 14;
/// Number of GPU texture slots a PBR material binds. Core PBR uses 6
/// (base, normal, metallic-roughness, occlusion, emissive, alpha); the
/// clearcoat lobe adds 3 (strength, roughness, coat normal), the sheen lobe
/// adds 2 (sheen color, sheen roughness), the specular/transmission/volume
/// lobes add 3 (specular, transmission, thickness) and the anisotropy lobe adds
/// 1 (direction/strength map) for 15 total. Slots 0-10 each bind their own
/// sampler; slots 11-14 (specular, transmission, thickness, anisotropy) share
/// one sampler binding, so the material bind group uses 15 of the device's
/// 16-sampled-textures-per-stage budget and 12 of its 16-samplers-per-stage
/// budget. The transmissive forward pass adds one more sampled texture +
/// sampler (the scene-color snapshot) in its own bind group, landing at exactly
/// 16 sampled textures + 13 samplers for that fragment stage.
pub const PBR_TEXTURE_SLOT_COUNT: usize = 15;

/// Material flag bits packed into the `texture_flags.y` word (the shader's
/// material_flags slot). Bit 0 marks a double-sided material so the geometry
/// shader flips the shading normal on back faces.
///
/// The lobe bits below drive the forward material extension passes (clearcoat,
/// sheen, transmission, specular, anisotropy); each is set only when its
/// parameters are authored, promoting an opaque draw from the deferred G-buffer
/// to the forward path. Every lobe bit now has a live shader branch. This list
/// MUST stay in lockstep with the mirrored `MATERIAL_*` constants in
/// `shaders/pbr/gbuffer.wgsl` (identical bit values).
pub const MATERIAL_FLAG_DOUBLE_SIDED: u32 = 1 << 0;
pub const MATERIAL_FLAG_CLEARCOAT: u32 = 1 << 1;
pub const MATERIAL_FLAG_SHEEN: u32 = 1 << 2;
pub const MATERIAL_FLAG_TRANSMISSION: u32 = 1 << 3;
pub const MATERIAL_FLAG_SPECULAR: u32 = 1 << 4;
pub const MATERIAL_FLAG_ANISOTROPY: u32 = 1 << 5;

/// Union of every material-extension lobe bit (clearcoat, sheen, transmission,
/// specular, anisotropy). Excludes `MATERIAL_FLAG_DOUBLE_SIDED`, which is a
/// rasterizer flag, not a shading lobe. A PBR material with any of these bits
/// set routes to the forward-extended opaque path instead of the G-buffer.
pub const MATERIAL_LOBE_FLAGS: u32 = MATERIAL_FLAG_CLEARCOAT
    | MATERIAL_FLAG_SHEEN
    | MATERIAL_FLAG_TRANSMISSION
    | MATERIAL_FLAG_SPECULAR
    | MATERIAL_FLAG_ANISOTROPY;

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
    fn address_mode(self) -> wgpu::AddressMode {
        match self {
            SamplerWrap::Repeat => wgpu::AddressMode::Repeat,
            SamplerWrap::Clamp => wgpu::AddressMode::ClampToEdge,
            SamplerWrap::Mirror => wgpu::AddressMode::MirrorRepeat,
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
    fn filter_mode(self) -> wgpu::FilterMode {
        match self {
            SamplerFilter::Linear => wgpu::FilterMode::Linear,
            SamplerFilter::Nearest => wgpu::FilterMode::Nearest,
        }
    }

    fn mipmap_filter_mode(self) -> wgpu::MipmapFilterMode {
        match self {
            SamplerFilter::Linear => wgpu::MipmapFilterMode::Linear,
            SamplerFilter::Nearest => wgpu::MipmapFilterMode::Nearest,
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
    pub fn descriptor(&self) -> wgpu::SamplerDescriptor<'static> {
        wgpu::SamplerDescriptor {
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

/// Explicit render-pass participation bitset for a material.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MaterialPassMask(u32);

impl MaterialPassMask {
    pub const NONE: Self = Self(0);
    pub const DEPTH: Self = Self(1 << 0);
    pub const SHADOW: Self = Self(1 << 1);
    pub const FORWARD: Self = Self(1 << 2);
    pub const GBUFFER: Self = Self(1 << 3);
    pub const TRANSPARENT: Self = Self(1 << 4);
    /// Forward-extended opaque PBR pass. A metallic-roughness opaque material
    /// declaring one or more extension lobes routes here instead of `GBUFFER`,
    /// so its lobe shading composites forward over the deferred lighting result.
    pub const FORWARD_PBR: Self = Self(1 << 5);
    /// Forward transmissive pass. A PBR material with a transmission lobe
    /// routes here instead of `FORWARD_PBR`: it renders after the scene-color
    /// snapshot so refraction can sample everything opaque behind it.
    /// Transmission is glass/liquid light transport, NOT alpha blending: the
    /// material stays opaque for depth purposes, so this mask keeps the
    /// `DEPTH`+`SHADOW` prepasses that `TRANSPARENT` drops.
    pub const FORWARD_TRANSMISSIVE: Self = Self(1 << 6);

    pub const fn bits(self) -> u32 {
        self.0
    }

    pub const fn contains(self, pass: Self) -> bool {
        self.0 & pass.0 == pass.0
    }

    pub const fn union(self, pass: Self) -> Self {
        Self(self.0 | pass.0)
    }
}

/// Native material pass metadata used for routing and validation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MaterialPassInfo {
    pub pipeline: MaterialPipelineKind,
    pub alpha_mode: AlphaMode,
    pub passes: MaterialPassMask,
}

impl MaterialPassInfo {
    pub fn for_builtin(pipeline: MaterialPipelineKind, alpha_mode: AlphaMode) -> Self {
        Self::for_builtin_with_lobes(pipeline, alpha_mode, false, false)
    }

    /// Routing for a built-in material, accounting for extension lobes.
    ///
    /// When `has_extension_lobes` is true, an *opaque* PBR material routes to
    /// the forward-extended opaque path (`FORWARD_PBR`) instead of the deferred
    /// `GBUFFER`. When `has_transmission` is also true, the transmission lobe
    /// wins and the material routes to `FORWARD_TRANSMISSIVE` instead, which
    /// renders after the scene-color snapshot so refraction can see the opaque
    /// content behind it (any other lobes the material declares still shade in
    /// that pass). Every other case is byte-for-byte the same as the plain
    /// routing: plain opaque PBR keeps `GBUFFER`, and a transparent PBR material
    /// stays on `TRANSPARENT` even when it declares lobes (transparent lobe
    /// shading is handled by the existing forward-transparent pass). Non-PBR
    /// pipelines never carry lobes, so the flags have no effect on them.
    pub fn for_builtin_with_lobes(
        pipeline: MaterialPipelineKind,
        alpha_mode: AlphaMode,
        has_extension_lobes: bool,
        has_transmission: bool,
    ) -> Self {
        let opaque_depth = MaterialPassMask::DEPTH.union(MaterialPassMask::SHADOW);
        let passes = match (pipeline, alpha_mode) {
            (MaterialPipelineKind::Unlit, AlphaMode::Blend)
            | (MaterialPipelineKind::Lit, AlphaMode::Blend)
            | (MaterialPipelineKind::Stylized, AlphaMode::Blend) => {
                MaterialPassMask::FORWARD.union(MaterialPassMask::TRANSPARENT)
            }
            (MaterialPipelineKind::Unlit, _)
            | (MaterialPipelineKind::Lit, _)
            | (MaterialPipelineKind::Stylized, _) => opaque_depth.union(MaterialPassMask::FORWARD),
            (MaterialPipelineKind::Pbr, AlphaMode::Blend) => MaterialPassMask::TRANSPARENT,
            (MaterialPipelineKind::Pbr, _) if has_transmission => {
                opaque_depth.union(MaterialPassMask::FORWARD_TRANSMISSIVE)
            }
            (MaterialPipelineKind::Pbr, _) if has_extension_lobes => {
                opaque_depth.union(MaterialPassMask::FORWARD_PBR)
            }
            (MaterialPipelineKind::Pbr, _) => opaque_depth.union(MaterialPassMask::GBUFFER),
        };

        Self {
            pipeline,
            alpha_mode,
            passes,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MaterialGpuSignature {
    pub pipeline: MaterialPipelineKind,
    pub alpha_mode: u32,
    pub alpha_cutoff_bits: u32,
    pub base_texture: Option<AssetId>,
    pub normal_texture: Option<AssetId>,
    pub metallic_roughness_texture: Option<AssetId>,
    pub occlusion_texture: Option<AssetId>,
    pub emissive_texture: Option<AssetId>,
    pub alpha_texture: Option<AssetId>,
    pub runtime_texture: Option<u64>,
    pub texture_ready: bool,
    pub texture_version: u64,
    pub texture_ready_mask: u32,
    pub texture_versions: [u64; PBR_TEXTURE_SLOT_COUNT],
    /// Resolved GPU texture handles for every material texture slot. This
    /// catches same-ID material edits that switch an extension slot to another
    /// already-uploaded texture without changing scalar material values.
    pub texture_handles: [u64; PBR_TEXTURE_SLOT_COUNT],
    /// Resolved sampler handles for every material texture slot. Slots 11-14
    /// share one GPU binding and are normalized to slot 11 so the signature
    /// tracks the sampler state the bind group actually uses.
    pub sampler_handles: [u64; PBR_TEXTURE_SLOT_COUNT],
    // Change-detection payload of the material's scalar parameters. PBR fills
    // all 16 texture/color/tiling/offset scalars, `uv_rotation`, the two
    // clearcoat scalars (coat strength + coat roughness), the four sheen
    // scalars (sheen color RGB + sheen roughness), the eleven
    // specular/transmission/volume scalars (specular strength + specular color
    // RGB + transmission + thickness + ior + attenuation color RGB +
    // attenuation distance), and the two anisotropy scalars (strength +
    // rotation) for 36 total, so this must stay >= that count or an edit to
    // the last value would not rebuild the bind group.
    pub values: [u32; 36],
}

impl MaterialGpuSignature {
    pub fn new(
        pipeline: MaterialPipelineKind,
        alpha_mode: AlphaMode,
        base_texture: Option<AssetId>,
        runtime_texture: Option<u64>,
        texture_ready: bool,
        texture_version: u64,
        values: &[f32],
    ) -> Self {
        let mut texture_versions = [0; PBR_TEXTURE_SLOT_COUNT];
        texture_versions[0] = texture_version;
        let texture_ready_mask = if texture_ready {
            PBR_TEXTURE_BASE_COLOR
        } else {
            0
        };
        Self::new_with_texture_maps(
            pipeline,
            alpha_mode,
            base_texture,
            None,
            None,
            None,
            None,
            None,
            runtime_texture,
            texture_ready,
            texture_version,
            texture_ready_mask,
            texture_versions,
            values,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new_with_texture_maps(
        pipeline: MaterialPipelineKind,
        alpha_mode: AlphaMode,
        base_texture: Option<AssetId>,
        normal_texture: Option<AssetId>,
        metallic_roughness_texture: Option<AssetId>,
        occlusion_texture: Option<AssetId>,
        emissive_texture: Option<AssetId>,
        alpha_texture: Option<AssetId>,
        runtime_texture: Option<u64>,
        texture_ready: bool,
        texture_version: u64,
        texture_ready_mask: u32,
        texture_versions: [u64; PBR_TEXTURE_SLOT_COUNT],
        values: &[f32],
    ) -> Self {
        let (alpha_mode, alpha_cutoff_bits) = match alpha_mode {
            AlphaMode::Opaque => (0, 0),
            AlphaMode::Cutoff(cutoff) => (1, cutoff.to_bits()),
            AlphaMode::Blend => (2, 0),
        };
        let mut packed = [0; 36];
        for (index, value) in values.iter().take(packed.len()).enumerate() {
            packed[index] = value.to_bits();
        }

        Self {
            pipeline,
            alpha_mode,
            alpha_cutoff_bits,
            base_texture,
            normal_texture,
            metallic_roughness_texture,
            occlusion_texture,
            emissive_texture,
            alpha_texture,
            runtime_texture,
            texture_ready,
            texture_version,
            texture_ready_mask,
            texture_versions,
            texture_handles: [0; PBR_TEXTURE_SLOT_COUNT],
            sampler_handles: [0; PBR_TEXTURE_SLOT_COUNT],
            values: packed,
        }
    }

    pub fn with_texture_handles(
        mut self,
        textures: [TextureHandle; PBR_TEXTURE_SLOT_COUNT],
    ) -> Self {
        self.texture_handles = textures.map(TextureHandle::to_bits);
        self
    }

    pub fn with_sampler_handles(
        mut self,
        samplers: [SamplerHandle; PBR_TEXTURE_SLOT_COUNT],
    ) -> Self {
        self.sampler_handles = samplers.map(SamplerHandle::to_bits);
        for slot in 12..PBR_TEXTURE_SLOT_COUNT {
            self.sampler_handles[slot] = self.sampler_handles[11];
        }
        self
    }

    pub fn with_texture_bindings(self, bindings: &MaterialTextureBindings) -> Self {
        self.with_texture_handles(bindings.texture_handles())
            .with_sampler_handles(bindings.samplers)
    }
}

/// Marker trait for materials. Enables type-erased storage in MaterialStore.
pub trait Material: Send + Sync + 'static {
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
    fn pipeline_kind(&self) -> MaterialPipelineKind;
    fn alpha_mode(&self) -> AlphaMode;
    /// Whether the material renders both faces (disables back-face culling and
    /// flips the shading normal on back faces). Single-sided by default.
    fn double_sided(&self) -> bool {
        false
    }
    fn base_texture(&self) -> Option<&Handle<Image>> {
        None
    }
    fn base_runtime_texture(&self) -> Option<GpuHandle<RuntimeTexture>> {
        None
    }
    /// Drive the material's base-color from a live runtime texture (e.g. a video
    /// surface). Materials that support a runtime base texture override this to
    /// store the handle; the default is a no-op so unsupported materials simply
    /// ignore the request. Setting the same handle each frame is cheap: the GPU
    /// signature only changes when the handle itself does.
    fn set_base_runtime_texture(&mut self, _texture: Option<GpuHandle<RuntimeTexture>>) {}
    fn normal_texture(&self) -> Option<&Handle<Image>> {
        None
    }
    fn metallic_roughness_texture(&self) -> Option<&Handle<Image>> {
        None
    }
    fn occlusion_texture(&self) -> Option<&Handle<Image>> {
        None
    }
    fn emissive_texture(&self) -> Option<&Handle<Image>> {
        None
    }
    fn alpha_texture(&self) -> Option<&Handle<Image>> {
        None
    }
    /// Clearcoat lobe textures (strength/roughness/coat-normal). Only PBR
    /// materials with an authored clearcoat expose these; every other material
    /// leaves them `None`.
    fn clearcoat_texture(&self) -> Option<&Handle<Image>> {
        None
    }
    fn clearcoat_roughness_texture(&self) -> Option<&Handle<Image>> {
        None
    }
    fn clearcoat_normal_texture(&self) -> Option<&Handle<Image>> {
        None
    }
    /// Sheen lobe textures (sheen color / sheen roughness). Only PBR materials
    /// with an authored sheen expose these; every other material leaves them
    /// `None`.
    fn sheen_color_texture(&self) -> Option<&Handle<Image>> {
        None
    }
    fn sheen_roughness_texture(&self) -> Option<&Handle<Image>> {
        None
    }
    /// Combined specular lobe texture (F0 color in RGB, strength in A). Only
    /// PBR materials with an authored specular extension expose this; every
    /// other material leaves it `None`.
    fn specular_texture(&self) -> Option<&Handle<Image>> {
        None
    }
    /// Transmission factor texture (single channel). Only PBR materials with
    /// an authored transmission lobe expose this; every other material leaves
    /// it `None`.
    fn transmission_texture(&self) -> Option<&Handle<Image>> {
        None
    }
    /// Volume thickness texture (single channel). Only PBR materials with an
    /// authored volume expose this; every other material leaves it `None`.
    fn thickness_texture(&self) -> Option<&Handle<Image>> {
        None
    }
    /// Anisotropy direction/strength texture (RG=direction vector, B=strength).
    /// Only PBR materials with an authored anisotropy lobe expose this; every
    /// other material leaves it `None`.
    fn anisotropy_texture(&self) -> Option<&Handle<Image>> {
        None
    }

    /// Authored per-slot GPU samplers, indexed by PBR texture slot
    /// (0=base_color, 1=normal, 2=metallic_roughness, 3=occlusion, 4=emissive,
    /// 5=alpha, 6=clearcoat, 7=clearcoat_roughness, 8=clearcoat_normal,
    /// 9=sheen_color, 10=sheen_roughness, 11=specular, 12=transmission,
    /// 13=thickness, 14=anisotropy).
    /// Defaults to the repeat+linear sampler for every slot; concrete
    /// materials override to expose per-slot authored samplers.
    fn texture_samplers(&self) -> [TextureSampler; PBR_TEXTURE_SLOT_COUNT] {
        [TextureSampler::default(); PBR_TEXTURE_SLOT_COUNT]
    }

    /// Whether this material declares one or more forward-extended shading
    /// lobes (clearcoat, sheen, transmission, specular, anisotropy). Materials
    /// without extensions leave this `false`, so their routing is unchanged; a
    /// PBR material overrides it to consult its lobe flags, which promotes an
    /// opaque draw from the deferred G-buffer path to the forward-extended path.
    fn has_extension_lobes(&self) -> bool {
        false
    }

    /// Whether this material declares a transmission lobe. Takes precedence
    /// over `has_extension_lobes` in routing: a transmissive material renders
    /// in the forward transmissive pass (after the scene-color snapshot)
    /// rather than the forward-extended opaque pass, and its other lobes shade
    /// there.
    fn has_transmission(&self) -> bool {
        false
    }

    fn pass_info(&self) -> MaterialPassInfo {
        MaterialPassInfo::for_builtin_with_lobes(
            self.pipeline_kind(),
            self.alpha_mode(),
            self.has_extension_lobes(),
            self.has_transmission(),
        )
    }

    fn gpu_signature(&self, texture_ready: bool, texture_version: u64) -> MaterialGpuSignature {
        MaterialGpuSignature::new(
            self.pipeline_kind(),
            self.alpha_mode(),
            self.base_texture().map(Handle::id),
            self.base_runtime_texture().map(|texture| texture.to_bits()),
            texture_ready,
            texture_version,
            &[],
        )
    }

    fn gpu_signature_for_textures(
        &self,
        texture_bindings: &MaterialTextureBindings,
    ) -> MaterialGpuSignature {
        self.gpu_signature(texture_bindings.base_ready(), texture_bindings.versions[0])
            .with_texture_bindings(texture_bindings)
    }

    #[allow(clippy::too_many_arguments)]
    fn create_gpu_bind_group(
        &self,
        _gpu: &GpuDevice,
        _buffers: &mut BufferStore,
        _bind_groups: &mut BindGroupStore,
        _textures: &TextureStore,
        _samplers: &SamplerCache,
        _layout: BindGroupLayoutHandle,
        _texture: TextureHandle,
        _sampler: SamplerHandle,
        _texture_ready: bool,
    ) -> Option<(BufferHandle, BindGroupHandle)> {
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn create_gpu_bind_group_with_textures(
        &self,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        textures: &TextureStore,
        samplers: &SamplerCache,
        layout: BindGroupLayoutHandle,
        texture_bindings: MaterialTextureBindings,
    ) -> Option<(BufferHandle, BindGroupHandle)> {
        self.create_gpu_bind_group(
            gpu,
            buffers,
            bind_groups,
            textures,
            samplers,
            layout,
            texture_bindings.base,
            texture_bindings.samplers[0],
            texture_bindings.base_ready(),
        )
    }
}

/// ECS resource mapping MaterialId to type-erased materials.
pub struct MaterialStore {
    materials: HashMap<MaterialId, Box<dyn Material>>,
}

impl Resource for MaterialStore {}

impl MaterialStore {
    pub fn new() -> Self {
        Self {
            materials: HashMap::new(),
        }
    }

    pub fn insert<M: Material>(&mut self, id: MaterialId, material: M) {
        self.materials.insert(id, Box::new(material));
    }

    pub fn get<M: Material + 'static>(&self, id: MaterialId) -> Option<&M> {
        self.materials
            .get(&id)
            .and_then(|mat| mat.as_any().downcast_ref::<M>())
    }

    pub fn get_mut<M: Material + 'static>(&mut self, id: MaterialId) -> Option<&mut M> {
        self.materials
            .get_mut(&id)
            .and_then(|mat| mat.as_any_mut().downcast_mut::<M>())
    }

    pub fn remove(&mut self, id: MaterialId) -> bool {
        self.materials.remove(&id).is_some()
    }

    pub fn contains(&self, id: MaterialId) -> bool {
        self.materials.contains_key(&id)
    }

    pub fn pass_info(&self, id: MaterialId) -> Option<MaterialPassInfo> {
        self.materials.get(&id).map(|mat| mat.pass_info())
    }

    pub fn material(&self, id: MaterialId) -> Option<&dyn Material> {
        self.materials.get(&id).map(Box::as_ref)
    }

    pub fn iter(&self) -> impl Iterator<Item = (MaterialId, &dyn Material)> {
        self.materials
            .iter()
            .map(|(id, material)| (*id, material.as_ref()))
    }

    /// Type-erased mutable access to a stored material. Used to drive a
    /// material's base-color from a live runtime texture without knowing its
    /// concrete type (see [`Material::set_base_runtime_texture`]).
    pub fn material_mut(&mut self, id: MaterialId) -> Option<&mut dyn Material> {
        self.materials.get_mut(&id).map(Box::as_mut)
    }
}

impl Default for MaterialStore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;

    struct MatA {
        pub value: f32,
    }
    impl Material for MatA {
        fn as_any(&self) -> &dyn Any {
            self
        }
        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }
        fn pipeline_kind(&self) -> MaterialPipelineKind {
            MaterialPipelineKind::Unlit
        }
        fn alpha_mode(&self) -> AlphaMode {
            AlphaMode::Opaque
        }
    }

    struct MatB;
    impl Material for MatB {
        fn as_any(&self) -> &dyn Any {
            self
        }
        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }
        fn pipeline_kind(&self) -> MaterialPipelineKind {
            MaterialPipelineKind::Lit
        }
        fn alpha_mode(&self) -> AlphaMode {
            AlphaMode::Opaque
        }
    }

    #[test]
    fn insert_and_get() {
        let mut store = MaterialStore::new();
        let id = MaterialId(AssetId::new());
        store.insert(id, MatA { value: 42.0 });
        let got = store.get::<MatA>(id).unwrap();
        assert_eq!(got.value, 42.0);
    }

    #[test]
    fn get_wrong_type_returns_none() {
        let mut store = MaterialStore::new();
        let id = MaterialId(AssetId::new());
        store.insert(id, MatA { value: 1.0 });
        assert!(store.get::<MatB>(id).is_none());
    }

    #[test]
    fn contains_works() {
        let mut store = MaterialStore::new();
        let id = MaterialId(AssetId::new());
        assert!(!store.contains(id));
        store.insert(id, MatA { value: 0.0 });
        assert!(store.contains(id));
    }

    #[test]
    fn remove_works() {
        let mut store = MaterialStore::new();
        let id = MaterialId(AssetId::new());
        store.insert(id, MatA { value: 0.0 });
        assert!(store.remove(id));
        assert!(!store.contains(id));
        assert!(!store.remove(id));
    }

    #[test]
    fn pass_info_is_available_without_downcasting() {
        let mut store = MaterialStore::new();
        let id = MaterialId(AssetId::new());
        store.insert(id, MatA { value: 0.0 });

        let info = store.pass_info(id).unwrap();
        assert_eq!(info.pipeline, MaterialPipelineKind::Unlit);
        assert!(info.passes.contains(MaterialPassMask::FORWARD));
        assert!(info.passes.contains(MaterialPassMask::SHADOW));
    }

    #[test]
    fn blend_material_passes_are_transparent_and_not_shadow_casters() {
        let info = MaterialPassInfo::for_builtin(MaterialPipelineKind::Lit, AlphaMode::Blend);
        assert!(info.passes.contains(MaterialPassMask::FORWARD));
        assert!(info.passes.contains(MaterialPassMask::TRANSPARENT));
        assert!(!info.passes.contains(MaterialPassMask::SHADOW));
    }
}
