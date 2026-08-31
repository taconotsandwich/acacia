use std::any::Any;
use std::collections::HashMap;

use acacia_core::AssetId;
use acacia_ecs::Resource;
use acacia_gpu::{
    BindGroupHandle, BindGroupLayoutHandle, BindGroupStore, BufferHandle, BufferStore, GpuDevice,
    Handle as GpuHandle, RuntimeTexture, SamplerCache, SamplerHandle, TextureHandle, TextureStore,
};
use acacia_image::Texture;
use acacia_loader::Handle;
use acacia_render3d::MaterialId;
use serde::{Deserialize, Serialize};

mod store;
mod textures;

pub use store::MaterialStore;
pub use textures::{
    AssetTextureSource, BaseTextureSource, LitTextureBindings, LitTextureSources,
    MaterialTextureBindings, MaterialTextureSources, PbrTextureBindings, PbrTextureSources,
    ResolvedTextureBinding, SamplerFilter, SamplerWrap, StylizedTextureBindings,
    StylizedTextureSources, TextureSampler, UnlitTextureBindings, UnlitTextureSources,
};

/// The bind-group layout handles every forward material pipeline (lit and PBR)
/// binds: camera (group 0), lights (group 1), model (group 2), and the
/// per-instance buffer (group 4). Grouped so the pipeline constructors take one
/// cohesive argument instead of four positional handles.
#[derive(Clone, Copy)]
pub struct ForwardPipelineLayouts {
    pub camera_bg_layout: BindGroupLayoutHandle,
    pub light_bg_layout: BindGroupLayoutHandle,
    pub model_bg_layout: BindGroupLayoutHandle,
    pub instance_bg_layout: BindGroupLayoutHandle,
}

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
    textures: MaterialTextureSignature,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TextureBindingSignature {
    asset_id: Option<AssetId>,
    runtime_id: Option<u64>,
    ready: bool,
    version: u64,
    texture: u64,
    sampler: u64,
}

impl From<ResolvedTextureBinding> for TextureBindingSignature {
    fn from(binding: ResolvedTextureBinding) -> Self {
        Self {
            asset_id: binding.asset_id,
            runtime_id: binding.runtime_id,
            ready: binding.ready,
            version: binding.version,
            texture: binding.texture.to_bits(),
            sampler: binding.sampler.to_bits(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MaterialTextureSignature {
    Unlit([TextureBindingSignature; 1]),
    Lit([TextureBindingSignature; 1]),
    Pbr([TextureBindingSignature; PBR_TEXTURE_SLOT_COUNT]),
    Stylized([TextureBindingSignature; 6]),
}

impl MaterialTextureSignature {
    fn from_bindings(bindings: MaterialTextureBindings) -> Self {
        match bindings {
            MaterialTextureBindings::Unlit(bindings) => {
                Self::Unlit(bindings.slots().map(Into::into))
            }
            MaterialTextureBindings::Lit(bindings) => Self::Lit(bindings.slots().map(Into::into)),
            MaterialTextureBindings::Pbr(bindings) => {
                let mut signatures: [TextureBindingSignature; PBR_TEXTURE_SLOT_COUNT] =
                    bindings.slots().map(Into::into);
                for slot in 12..PBR_TEXTURE_SLOT_COUNT {
                    signatures[slot].sampler = signatures[11].sampler;
                }
                Self::Pbr(signatures)
            }
            MaterialTextureBindings::Stylized(bindings) => {
                Self::Stylized(bindings.slots().map(Into::into))
            }
        }
    }
}

impl MaterialGpuSignature {
    pub fn new(
        pipeline: MaterialPipelineKind,
        alpha_mode: AlphaMode,
        texture_bindings: &MaterialTextureBindings,
        values: &[f32],
    ) -> Self {
        assert_eq!(pipeline, texture_bindings.pipeline_kind());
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
            textures: MaterialTextureSignature::from_bindings(*texture_bindings),
            values: packed,
        }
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
    /// Drive the material's base-color from a live runtime texture (e.g. a video
    /// surface). Materials that support a runtime base texture override this to
    /// store the handle; the default is a no-op so unsupported materials simply
    /// ignore the request. Setting the same handle each frame is cheap: the GPU
    /// signature only changes when the handle itself does.
    fn set_base_runtime_texture(&mut self, _texture: Option<GpuHandle<RuntimeTexture>>) {}
    fn texture_sources(&self) -> MaterialTextureSources<'_> {
        match self.pipeline_kind() {
            MaterialPipelineKind::Unlit => {
                MaterialTextureSources::Unlit(UnlitTextureSources::default())
            }
            MaterialPipelineKind::Lit => MaterialTextureSources::Lit(LitTextureSources::default()),
            MaterialPipelineKind::Pbr => MaterialTextureSources::Pbr(PbrTextureSources::default()),
            MaterialPipelineKind::Stylized => {
                MaterialTextureSources::Stylized(StylizedTextureSources::default())
            }
        }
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

    fn gpu_signature_for_textures(
        &self,
        texture_bindings: &MaterialTextureBindings,
    ) -> MaterialGpuSignature {
        MaterialGpuSignature::new(
            self.pipeline_kind(),
            self.alpha_mode(),
            texture_bindings,
            &[],
        )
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
        let base = texture_bindings.base();
        self.create_gpu_bind_group(
            gpu,
            buffers,
            bind_groups,
            textures,
            samplers,
            layout,
            base.texture,
            base.sampler,
            base.ready,
        )
    }
}

#[cfg(test)]
#[path = "tests/material/mod.rs"]
mod tests;
