//! Diffuse irradiance cubemap for image-based lighting.

use std::collections::BTreeSet;

use acacia_ecs::Resource;
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayoutDescriptor, BindGroupLayoutEntry,
    BindingResource, BindingType, BufferBindingType, BufferInitDescriptor, ComputePassDescriptor,
    ComputePipelineDescriptor, PipelineCompilationOptions, PipelineLayoutDescriptor, Sampler,
    SamplerBindingType, ShaderModuleDescriptor, Texture, TextureDescriptor, TextureView,
    TextureViewDescriptor,
};
use acacia_gpu::{
    AddressMode, BufferUsages, GpuDevice, GpuError, GpuFilterMode, MipmapFilterMode,
    SamplerDescriptor, ShaderStages, StorageTextureAccess, TextureDimension, TextureFormat,
    TextureSampleType, TextureUsages, TextureViewDimension,
};
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};

pub const IRRADIANCE_FACE_SIZE: u32 = 32;

pub struct IblDiffuseIrradiance {
    pub texture: Texture,
    pub view: TextureView,
    pub sampler: Sampler,
}

impl Resource for IblDiffuseIrradiance {}

impl IblDiffuseIrradiance {
    pub fn new_empty(gpu: &GpuDevice) -> Result<Self, GpuError> {
        let texture = Self::create_destination(gpu)?;
        let view = Self::create_full_view(&texture);
        let sampler = Self::create_sampler(gpu)?;
        Ok(Self {
            texture,
            view,
            sampler,
        })
    }

    pub fn build_from(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        source_cube_view: &TextureView,
        rotation: f32,
    ) -> Result<Self, ShaderError> {
        let (rotation_sin, rotation_cos) = rotation.rem_euclid(360.0).to_radians().sin_cos();
        let texture = Self::create_destination(gpu).map_err(ShaderError::Gpu)?;
        let view = Self::create_full_view(&texture);
        let sampler = Self::create_sampler(gpu).map_err(ShaderError::Gpu)?;
        let source_sampler = gpu
            .create_sampler(&SamplerDescriptor {
                label: Some("ibl_irradiance_source_sampler"),
                address_mode_u: AddressMode::ClampToEdge,
                address_mode_v: AddressMode::ClampToEdge,
                address_mode_w: AddressMode::ClampToEdge,
                mag_filter: GpuFilterMode::Linear,
                min_filter: GpuFilterMode::Linear,
                mipmap_filter: MipmapFilterMode::Linear,
                ..Default::default()
            })
            .map_err(ShaderError::Gpu)?;

        let entries = ibl_bind_group_layout_entries();
        let bind_group_layout = gpu
            .create_bind_group_layout(&BindGroupLayoutDescriptor {
                label: Some("ibl_irradiance_bgl"),
                entries: &entries,
            })
            .map_err(ShaderError::Gpu)?;
        let key = VariantKey::new("ibl_irradiance", BTreeSet::new());
        let shader = gpu
            .create_shader_module(&ShaderModuleDescriptor {
                label: Some("ibl_irradiance_shader"),
                package: shaders.package(&key)?,
            })
            .map_err(ShaderError::Gpu)?;
        let pipeline_layout = gpu
            .create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some("ibl_irradiance_layout"),
                bind_group_layouts: &[Some(&bind_group_layout)],
                immediate_size: 0,
            })
            .map_err(ShaderError::Gpu)?;
        let pipeline = gpu
            .create_compute_pipeline(&ComputePipelineDescriptor {
                label: Some("ibl_irradiance_pipeline"),
                layout: Some(&pipeline_layout),
                module: &shader,
                entry_point: Some("cs_main"),
                compilation_options: PipelineCompilationOptions::default(),
                cache: None,
            })
            .map_err(ShaderError::Gpu)?;

        let params = [IRRADIANCE_FACE_SIZE as f32, rotation_sin, rotation_cos, 0.0];
        let params_buffer = gpu
            .create_buffer_init(&BufferInitDescriptor {
                label: Some("ibl_irradiance_params"),
                contents: bytemuck::bytes_of(&params),
                usage: BufferUsages::UNIFORM,
            })
            .map_err(ShaderError::Gpu)?;
        let face_view = texture.create_view(&TextureViewDescriptor {
            label: Some("ibl_irradiance_face_view"),
            format: Some(TextureFormat::Rgba16Float),
            dimension: Some(TextureViewDimension::D2Array),
            base_mip_level: 0,
            mip_level_count: Some(1),
            base_array_layer: 0,
            array_layer_count: Some(6),
            ..Default::default()
        });
        let bind_group = gpu
            .create_bind_group(&BindGroupDescriptor {
                label: Some("ibl_irradiance_bg"),
                layout: &bind_group_layout,
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: BindingResource::TextureView(source_cube_view),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: BindingResource::Sampler(&source_sampler),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: BindingResource::TextureView(&face_view),
                    },
                    BindGroupEntry {
                        binding: 3,
                        resource: params_buffer.as_entire_binding(),
                    },
                ],
            })
            .map_err(ShaderError::Gpu)?;

        let mut encoder = gpu.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
                label: Some("ibl_irradiance_pass"),
                ..Default::default()
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            let workgroups = IRRADIANCE_FACE_SIZE.div_ceil(8);
            pass.dispatch_workgroups(workgroups, workgroups, 6);
        }
        gpu.submit(encoder.finish()).map_err(ShaderError::Gpu)?;

        Ok(Self {
            texture,
            view,
            sampler,
        })
    }

    fn create_destination(gpu: &GpuDevice) -> Result<Texture, GpuError> {
        gpu.create_texture(&TextureDescriptor {
            label: Some("ibl_diffuse_irradiance"),
            size: acacia_gpu::Extent3d {
                width: IRRADIANCE_FACE_SIZE,
                height: IRRADIANCE_FACE_SIZE,
                depth_or_array_layers: 6,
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
    }

    fn create_full_view(texture: &Texture) -> TextureView {
        texture.create_view(&TextureViewDescriptor {
            label: Some("ibl_diffuse_irradiance_cube_view"),
            dimension: Some(TextureViewDimension::Cube),
            array_layer_count: Some(6),
            mip_level_count: Some(1),
            ..Default::default()
        })
    }

    fn create_sampler(gpu: &GpuDevice) -> Result<Sampler, GpuError> {
        gpu.create_sampler(&SamplerDescriptor {
            label: Some("ibl_diffuse_irradiance_sampler"),
            address_mode_u: AddressMode::ClampToEdge,
            address_mode_v: AddressMode::ClampToEdge,
            address_mode_w: AddressMode::ClampToEdge,
            mag_filter: GpuFilterMode::Linear,
            min_filter: GpuFilterMode::Linear,
            mipmap_filter: MipmapFilterMode::Linear,
            ..Default::default()
        })
    }
}

fn ibl_bind_group_layout_entries() -> [BindGroupLayoutEntry; 4] {
    [
        BindGroupLayoutEntry {
            binding: 0,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Texture {
                sample_type: TextureSampleType::Float { filterable: true },
                view_dimension: TextureViewDimension::Cube,
                multisampled: false,
            },
            count: None,
        },
        BindGroupLayoutEntry {
            binding: 1,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Sampler(SamplerBindingType::Filtering),
            count: None,
        },
        BindGroupLayoutEntry {
            binding: 2,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::StorageTexture {
                access: StorageTextureAccess::WriteOnly,
                format: TextureFormat::Rgba16Float,
                view_dimension: TextureViewDimension::D2Array,
            },
            count: None,
        },
        BindGroupLayoutEntry {
            binding: 3,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        },
    ]
}

#[cfg(test)]
#[path = "tests/ibl_irradiance/mod.rs"]
mod tests;
