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

use crate::material::{AlphaMode, Material, MaterialGpuSignature, MaterialPipelineKind};

mod pipeline;

pub use pipeline::LitPipelineRes;

/// Blinn-Phong material with diffuse and specular response to lights.
#[derive(Debug, Clone)]
pub struct LitMaterial {
    pub base_color: [f32; 4],
    pub albedo_texture: Option<Handle<Image>>,
    pub albedo_runtime_texture: Option<GpuHandle<RuntimeTexture>>,
    pub shininess: f32,
    pub alpha_mode: AlphaMode,
    pub tiling: [f32; 2],
    pub offset: [f32; 2],
}

#[cfg(test)]
mod tests;
impl acacia_core::Resource for LitMaterial {}
impl Asset for LitMaterial {}

impl Material for LitMaterial {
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
        self.alpha_mode
    }
    fn base_texture(&self) -> Option<&Handle<Image>> {
        self.albedo_texture.as_ref()
    }
    fn base_runtime_texture(&self) -> Option<GpuHandle<RuntimeTexture>> {
        self.albedo_runtime_texture
    }
    fn gpu_signature(&self, texture_ready: bool, texture_version: u64) -> MaterialGpuSignature {
        MaterialGpuSignature::new(
            MaterialPipelineKind::Lit,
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
                self.shininess,
                self.tiling[0],
                self.tiling[1],
                self.offset[0],
                self.offset[1],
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

impl Default for LitMaterial {
    fn default() -> Self {
        Self {
            base_color: [1.0, 1.0, 1.0, 1.0],
            albedo_texture: None,
            albedo_runtime_texture: None,
            shininess: 32.0,
            alpha_mode: AlphaMode::Opaque,
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
        }
    }
}

/// GPU-side uniform data for a lit material.
/// Must match the `LitMaterialUniforms` struct in `lit/forward.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LitMaterialUniforms {
    pub base_color: [f32; 4],
    pub shininess: f32,
    pub alpha_cutoff: f32,
    pub has_texture: u32,
    pub _padding: f32,
    pub tiling: [f32; 2],
    pub offset: [f32; 2],
}

impl LitMaterial {
    /// Build the GPU uniforms from this material's CPU-side data.
    pub fn to_uniforms(&self) -> LitMaterialUniforms {
        let alpha_cutoff = match self.alpha_mode {
            AlphaMode::Cutoff(c) => c,
            _ => 0.0,
        };
        LitMaterialUniforms {
            base_color: self.base_color,
            shininess: self.shininess,
            alpha_cutoff,
            has_texture: if self.albedo_texture.is_some() || self.albedo_runtime_texture.is_some() {
                1
            } else {
                0
            },
            _padding: 0.0,
            tiling: self.tiling,
            offset: self.offset,
        }
    }

    /// Build uniforms from raw parameters (used by engine when no full material is available).
    pub fn uniforms_from_params(
        base_color: [f32; 4],
        shininess: f32,
        alpha_cutoff: f32,
    ) -> LitMaterialUniforms {
        LitMaterialUniforms {
            base_color,
            shininess,
            alpha_cutoff,
            has_texture: 0,
            _padding: 0.0,
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
        }
    }

    /// Create the bind group layout for lit material (group 3):
    /// binding 0 = uniform buffer, binding 1 = texture, binding 2 = sampler.
    pub fn bind_group_layout(
        gpu: &GpuDevice,
        bind_groups: &mut BindGroupStore,
    ) -> BindGroupLayoutHandle {
        bind_groups.create_layout(
            gpu,
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("lit_material"),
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

    /// Create a bind group from raw uniforms (no full LitMaterial needed).
    #[allow(clippy::too_many_arguments)]
    pub fn create_bind_group_raw(
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        textures: &TextureStore,
        samplers: &SamplerCache,
        layout: BindGroupLayoutHandle,
        uniforms: &LitMaterialUniforms,
        texture_handle: TextureHandle,
        sampler_handle: SamplerHandle,
    ) -> (BufferHandle, BindGroupHandle) {
        let data = bytemuck::bytes_of(uniforms);
        let buffer = buffers.create_init(gpu, "lit_material", data, wgpu::BufferUsages::UNIFORM);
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
            .expect("failed to create lit material bind group");
        (buffer, bind_group)
    }

    /// Preprocess the lit forward shader from `shaders/lit/forward.wgsl`.
    pub fn shader_source() -> String {
        Self::shader_source_with_defines(&BTreeSet::new())
    }

    /// Preprocess the lit forward shader with custom variant defines.
    pub fn shader_source_with_defines(defines: &BTreeSet<String>) -> String {
        let mut provider = InMemorySourceProvider::new();
        provider.insert(
            "shaders/common/constants.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/constants.wgsl")),
        );
        provider.insert(
            "shaders/common/math.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/math.wgsl")),
        );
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
        provider.insert(
            "shaders/common/noise.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/noise.wgsl")),
        );
        provider.insert(
            "shaders/common/lod_dither.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/lod_dither.wgsl")),
        );
        provider.insert(
            "shaders/light/types.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/light/types.wgsl")),
        );
        let root_source = include_str!(concat!(env!("OUT_DIR"), "/shaders/lit/forward.wgsl"));
        let output = preprocess("shaders/lit/forward.wgsl", root_source, defines, &provider)
            .expect("lit shader preprocessing failed");
        output.wgsl
    }
}
