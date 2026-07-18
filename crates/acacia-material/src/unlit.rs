use std::any::Any;
use std::collections::BTreeSet;

use acacia_core::Asset;
use acacia_ecs::Resource;
use acacia_gpu::{
    BindGroupEntry, BindGroupHandle, BindGroupLayoutHandle, BindGroupStore, BufferHandle,
    BufferStore, GpuDevice, Handle as GpuHandle, RuntimeTexture, SamplerCache, SamplerHandle,
    TextureHandle, TextureStore,
};
use acacia_image::Image;
use acacia_loader::Handle;
use acacia_mesh::SurfaceVertex;
use acacia_render::RenderTargetSettings;
use acacia_shader::{preprocess, InMemorySourceProvider};

use crate::material::{
    AlphaMode, Material, MaterialGpuSignature, MaterialPipelineKind, TextureSampler,
    PBR_TEXTURE_SLOT_COUNT,
};

mod fullscreen;
mod pipeline;

pub use fullscreen::FullscreenPipelineRes;
pub use pipeline::UnlitPipelineRes;

/// Flat-color or textured material with no lighting response.
#[derive(Debug, Clone)]
pub struct UnlitMaterial {
    pub base_color: [f32; 4],
    pub albedo_texture: Option<Handle<Image>>,
    pub albedo_runtime_texture: Option<GpuHandle<RuntimeTexture>>,
    pub alpha_mode: AlphaMode,
    pub tiling: [f32; 2],
    pub offset: [f32; 2],
    /// UV rotation in radians about the UV-space origin (0,0). Matches glTF
    /// `KHR_texture_transform` rotation; composed in KHR order (scale, then
    /// rotate, then translate) with `tiling`/`offset`. Default 0.0 is identity.
    pub uv_rotation: f32,
    pub double_sided: bool,
    /// Authored GPU sampler for the base-color texture.
    pub base_color_sampler: TextureSampler,
}

impl acacia_core::Resource for UnlitMaterial {}
impl Asset for UnlitMaterial {}

impl Material for UnlitMaterial {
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
        self.alpha_mode
    }
    fn double_sided(&self) -> bool {
        self.double_sided
    }
    fn base_texture(&self) -> Option<&Handle<Image>> {
        self.albedo_texture.as_ref()
    }
    fn base_runtime_texture(&self) -> Option<GpuHandle<RuntimeTexture>> {
        self.albedo_runtime_texture
    }
    fn set_base_runtime_texture(&mut self, texture: Option<GpuHandle<RuntimeTexture>>) {
        self.albedo_runtime_texture = texture;
    }
    fn texture_samplers(&self) -> [TextureSampler; PBR_TEXTURE_SLOT_COUNT] {
        let mut samplers = [TextureSampler::default(); PBR_TEXTURE_SLOT_COUNT];
        samplers[0] = self.base_color_sampler;
        samplers
    }
    fn gpu_signature(&self, texture_ready: bool, texture_version: u64) -> MaterialGpuSignature {
        MaterialGpuSignature::new(
            MaterialPipelineKind::Unlit,
            self.alpha_mode,
            self.albedo_texture.as_ref().map(Handle::id),
            self.albedo_runtime_texture.map(|texture| texture.to_bits()),
            texture_ready,
            texture_version,
            &[
                self.base_color[0],
                self.base_color[1],
                self.base_color[2],
                self.base_color[3],
                self.tiling[0],
                self.tiling[1],
                self.offset[0],
                self.offset[1],
                self.uv_rotation,
            ],
        )
    }
    fn create_gpu_bind_group(
        &self,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        textures: &TextureStore,
        samplers: &SamplerCache,
        layout: BindGroupLayoutHandle,
        texture: TextureHandle,
        sampler: SamplerHandle,
        texture_ready: bool,
    ) -> Option<(BufferHandle, BindGroupHandle)> {
        let mut uniforms = self.to_uniforms();
        uniforms.has_texture = u32::from(texture_ready);
        Some(Self::create_bind_group_raw(
            gpu,
            buffers,
            bind_groups,
            textures,
            samplers,
            layout,
            &uniforms,
            texture,
            sampler,
        ))
    }
}

impl Default for UnlitMaterial {
    fn default() -> Self {
        Self {
            base_color: [1.0, 1.0, 1.0, 1.0],
            albedo_texture: None,
            albedo_runtime_texture: None,
            alpha_mode: AlphaMode::Opaque,
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            uv_rotation: 0.0,
            double_sided: false,
            base_color_sampler: TextureSampler::default(),
        }
    }
}

/// GPU-side uniform data for an unlit material.
/// Must match the `MaterialUniforms` struct in `unlit.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UnlitMaterialUniforms {
    pub base_color: [f32; 4],
    pub tiling: [f32; 2],
    pub offset: [f32; 2],
    pub alpha_cutoff: f32,
    pub has_texture: u32,
    /// UV rotation in radians (glTF `KHR_texture_transform` convention). Occupies
    /// the first former `_padding` slot, so a default 0.0 keeps the bytes
    /// identical and the struct stays 48 bytes.
    pub uv_rotation: f32,
    pub _padding: f32,
}

impl UnlitMaterial {
    /// Build the GPU uniforms from this material's CPU-side data.
    pub fn to_uniforms(&self) -> UnlitMaterialUniforms {
        let alpha_cutoff = match self.alpha_mode {
            AlphaMode::Cutoff(c) => c,
            _ => 0.0,
        };
        UnlitMaterialUniforms {
            base_color: self.base_color,
            tiling: self.tiling,
            offset: self.offset,
            alpha_cutoff,
            has_texture: if self.albedo_texture.is_some() || self.albedo_runtime_texture.is_some() {
                1
            } else {
                0
            },
            uv_rotation: self.uv_rotation,
            _padding: 0.0,
        }
    }

    /// Build uniforms from raw parameters (used by engine when no full material is available).
    pub fn uniforms_from_color(base_color: [f32; 4]) -> UnlitMaterialUniforms {
        UnlitMaterialUniforms {
            base_color,
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            alpha_cutoff: 0.0,
            has_texture: 0,
            uv_rotation: 0.0,
            _padding: 0.0,
        }
    }

    /// Create the bind group layout for unlit material (group 3):
    /// binding 0 = uniform buffer, binding 1 = texture, binding 2 = sampler.
    pub fn bind_group_layout(
        gpu: &GpuDevice,
        bind_groups: &mut BindGroupStore,
    ) -> BindGroupLayoutHandle {
        bind_groups.create_layout(
            gpu,
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("unlit_material"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            },
        )
    }

    /// Create a bind group for this material's uniforms, texture, and sampler.
    ///
    /// `texture_handle` is the albedo texture or a white fallback.
    /// `sampler_handle` is the sampler to use for the texture.
    #[allow(clippy::too_many_arguments)]
    pub fn create_bind_group(
        &self,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        textures: &TextureStore,
        samplers: &SamplerCache,
        layout: BindGroupLayoutHandle,
        texture_handle: TextureHandle,
        sampler_handle: SamplerHandle,
    ) -> (BufferHandle, BindGroupHandle) {
        let uniforms = self.to_uniforms();
        Self::create_bind_group_raw(
            gpu,
            buffers,
            bind_groups,
            textures,
            samplers,
            layout,
            &uniforms,
            texture_handle,
            sampler_handle,
        )
    }

    /// Create a bind group from raw uniforms (no full UnlitMaterial needed).
    #[allow(clippy::too_many_arguments)]
    pub fn create_bind_group_raw(
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        textures: &TextureStore,
        samplers: &SamplerCache,
        layout: BindGroupLayoutHandle,
        uniforms: &UnlitMaterialUniforms,
        texture_handle: TextureHandle,
        sampler_handle: SamplerHandle,
    ) -> (BufferHandle, BindGroupHandle) {
        let data = bytemuck::bytes_of(uniforms);
        let buffer = buffers.create_init(gpu, "unlit_material", data, wgpu::BufferUsages::UNIFORM);
        let bind_group = bind_groups
            .create_group(
                gpu,
                layout,
                &[
                    BindGroupEntry::Buffer {
                        binding: 0,
                        handle: buffer,
                    },
                    BindGroupEntry::TextureView {
                        binding: 1,
                        handle: texture_handle,
                    },
                    BindGroupEntry::Sampler {
                        binding: 2,
                        handle: sampler_handle,
                    },
                ],
                buffers,
                textures,
                samplers,
            )
            .expect("failed to create unlit material bind group");
        (buffer, bind_group)
    }

    fn shader_source() -> String {
        Self::shader_source_with_defines(&BTreeSet::new())
    }

    /// Preprocess the unlit forward shader with custom variant defines (e.g.
    /// `GPU_DRIVEN_INSTANCING` for the GPU-driven instanced draw path).
    pub fn shader_source_with_defines(defines: &BTreeSet<String>) -> String {
        let mut provider = InMemorySourceProvider::new();
        provider.insert(
            "shaders/common/uniforms.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/uniforms.wgsl")),
        );
        provider.insert(
            "shaders/common/vertex.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/vertex.wgsl")),
        );
        provider.insert(
            "shaders/common/instance.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/instance.wgsl")),
        );
        let root_source = include_str!(concat!(env!("OUT_DIR"), "/shaders/unlit/unlit.wgsl"));
        let output = preprocess("shaders/unlit/unlit.wgsl", root_source, defines, &provider)
            .expect("unlit shader preprocessing failed");
        output.wgsl
    }
}

/// Create a 1x1 white RGBA8 texture for use as a fallback when no albedo texture is set.
pub fn create_white_fallback_texture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
) -> TextureHandle {
    let desc = acacia_gpu::TextureDescriptor {
        label: "white_fallback",
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
    };
    let handle = textures.create(gpu, &desc);
    textures
        .write(
            gpu,
            handle,
            &[255u8, 255, 255, 255],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        )
        .expect("failed to write white fallback texture");
    handle
}

#[cfg(test)]
mod tests;
