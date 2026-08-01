//! BRDF LUT for image-based lighting (IBL).

use std::collections::BTreeSet;

use acacia_ecs::Resource;
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayoutDescriptor, BindGroupLayoutEntry,
    BindingResource, BindingType, ComputePassDescriptor, ComputePipelineDescriptor,
    PipelineCompilationOptions, PipelineLayoutDescriptor, Sampler, ShaderModuleDescriptor, Texture,
    TextureDescriptor, TextureView, TextureViewDescriptor,
};
use acacia_gpu::{
    AddressMode, GpuDevice, GpuFilterMode, SamplerDescriptor, ShaderStages, StorageTextureAccess,
    TextureDimension, TextureFormat, TextureUsages, TextureViewDimension,
};
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};

pub const BRDF_LUT_SIZE: u32 = 256;

pub struct IblBrdfLut {
    pub texture: Texture,
    pub view: TextureView,
    pub sampler: Sampler,
}

impl Resource for IblBrdfLut {}

impl IblBrdfLut {
    pub fn new(gpu: &GpuDevice, shaders: &ShaderLibrary) -> Result<Self, ShaderError> {
        let texture = gpu
            .create_texture(&TextureDescriptor {
                label: Some("ibl_brdf_lut"),
                size: acacia_gpu::Extent3d {
                    width: BRDF_LUT_SIZE,
                    height: BRDF_LUT_SIZE,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TextureFormat::Rgba16Float,
                usage: TextureUsages::STORAGE_BINDING
                    | TextureUsages::TEXTURE_BINDING
                    | TextureUsages::COPY_SRC,
                view_formats: &[],
            })
            .map_err(ShaderError::Gpu)?;
        let view = texture.create_view(&TextureViewDescriptor {
            label: Some("ibl_brdf_lut_view"),
            ..Default::default()
        });
        let sampler = gpu
            .create_sampler(&SamplerDescriptor {
                label: Some("ibl_brdf_lut_sampler"),
                address_mode_u: AddressMode::ClampToEdge,
                address_mode_v: AddressMode::ClampToEdge,
                address_mode_w: AddressMode::ClampToEdge,
                mag_filter: GpuFilterMode::Linear,
                min_filter: GpuFilterMode::Linear,
                ..Default::default()
            })
            .map_err(ShaderError::Gpu)?;

        let bind_group_layout = gpu
            .create_bind_group_layout(&BindGroupLayoutDescriptor {
                label: Some("ibl_brdf_lut_bgl"),
                entries: &[BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::StorageTexture {
                        access: StorageTextureAccess::WriteOnly,
                        format: TextureFormat::Rgba16Float,
                        view_dimension: TextureViewDimension::D2,
                    },
                    count: None,
                }],
            })
            .map_err(ShaderError::Gpu)?;
        let bind_group = gpu
            .create_bind_group(&BindGroupDescriptor {
                label: Some("ibl_brdf_lut_bg"),
                layout: &bind_group_layout,
                entries: &[BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&view),
                }],
            })
            .map_err(ShaderError::Gpu)?;

        let key = VariantKey::new("ibl_brdf_lut", BTreeSet::new());
        let package = shaders.package(&key)?;
        let shader = gpu
            .create_shader_module(&ShaderModuleDescriptor {
                label: Some("ibl_brdf_lut_shader"),
                package,
            })
            .map_err(ShaderError::Gpu)?;
        let pipeline_layout = gpu
            .create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some("ibl_brdf_lut_layout"),
                bind_group_layouts: &[Some(&bind_group_layout)],
                immediate_size: 0,
            })
            .map_err(ShaderError::Gpu)?;
        let pipeline = gpu
            .create_compute_pipeline(&ComputePipelineDescriptor {
                label: Some("ibl_brdf_lut_pipeline"),
                layout: Some(&pipeline_layout),
                module: &shader,
                entry_point: Some("cs_main"),
                compilation_options: PipelineCompilationOptions::default(),
                cache: None,
            })
            .map_err(ShaderError::Gpu)?;

        let mut encoder = gpu.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
                label: Some("ibl_brdf_lut_pass"),
                ..Default::default()
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            let workgroups = BRDF_LUT_SIZE.div_ceil(8);
            pass.dispatch_workgroups(workgroups, workgroups, 1);
        }
        gpu.submit(encoder.finish()).map_err(ShaderError::Gpu)?;

        Ok(Self {
            texture,
            view,
            sampler,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brdf_lut_size_constant() {
        assert_eq!(BRDF_LUT_SIZE, 256);
    }
}
