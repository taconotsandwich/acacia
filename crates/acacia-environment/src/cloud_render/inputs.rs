use acacia_core::FilterMode;
use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, Buffer, BufferInitDescriptor,
    Sampler, Texture, TextureView,
};
use acacia_gpu::{GpuDevice, GpuError};
use acacia_rhi::{
    AddressMode, BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, BufferDescriptor,
    BufferUsages, SamplerBindingType, SamplerDescriptor, ShaderStages, TextureSampleType, TextureViewDescriptor,
    TextureViewDimension,
};

use super::params::GpuClouds;

pub(crate) struct CloudInputs {
    pub layout: BindGroupLayout,
    params: Buffer,
    empty_sky: Buffer,
    repeat: Sampler,
}

impl CloudInputs {
    pub fn new(gpu: &GpuDevice) -> Result<Self, GpuError> {
        let layout = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![
                uniform(0),
                texture(1, TextureViewDimension::D3),
                texture(2, TextureViewDimension::D3),
                texture(3, TextureViewDimension::D2),
                sampler(4),
                uniform(5),
            ])
            .with_label("cloud inputs"),
        )?;
        let repeat = gpu.create_sampler(&SamplerDescriptor {
            label: Some("cloud repeat".into()),
            address_mode_u: AddressMode::Repeat,
            address_mode_v: AddressMode::Repeat,
            address_mode_w: AddressMode::Repeat,
            min_filter: FilterMode::Linear,
            mag_filter: FilterMode::Linear,
            ..Default::default()
        })?;
        let params = gpu.create_buffer(&BufferDescriptor::labeled(
            "cloud parameters",
            std::mem::size_of::<GpuClouds>() as u64,
            BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        ))?;
        let empty_sky = gpu.create_buffer(&BufferDescriptor::labeled(
            "cloud empty sky",
            (acacia_light3d::ENVIRONMENT_SH_COEFFICIENTS * 16) as u64,
            BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        ))?;
        gpu.write_buffer(&empty_sky, 0, &[0; acacia_light3d::ENVIRONMENT_SH_COEFFICIENTS * 16])?;
        Ok(Self {
            layout,
            params,
            empty_sky,
            repeat,
        })
    }

    pub fn prepare(
        &self,
        gpu: &GpuDevice,
        params: &GpuClouds,
        noise: &[Texture; 2],
        weather: &TextureView,
        sky: Option<&Buffer>,
    ) -> Result<BindGroup, GpuError> {
        gpu.write_buffer(&self.params, 0, bytemuck::bytes_of(params))?;
        self.group(gpu, &self.params, noise, weather, sky)
    }

    /// Retain one immutable medium for dispatches encoded before any submit.
    pub fn snapshot(
        &self,
        gpu: &GpuDevice,
        params: &GpuClouds,
        noise: &[Texture; 2],
        weather: &TextureView,
        sky: Option<&Buffer>,
    ) -> Result<BindGroup, GpuError> {
        let buffer = gpu.create_buffer_init(&BufferInitDescriptor {
            label: Some("cloud field snapshot"),
            contents: bytemuck::bytes_of(params),
            usage: BufferUsages::UNIFORM,
        })?;
        self.group(gpu, &buffer, noise, weather, sky)
    }

    fn group(
        &self,
        gpu: &GpuDevice,
        params: &Buffer,
        noise: &[Texture; 2],
        weather: &TextureView,
        sky: Option<&Buffer>,
    ) -> Result<BindGroup, GpuError> {
        let views = noise
            .each_ref()
            .map(|texture| texture.create_view(&TextureViewDescriptor::default()));
        gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("cloud inputs"),
            layout: &self.layout,
            lifetime: acacia_rhi::BindGroupLifetime::Persistent,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: params.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(&views[0]),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::TextureView(&views[1]),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: BindingResource::TextureView(weather),
                },
                BindGroupEntry {
                    binding: 4,
                    resource: BindingResource::Sampler(&self.repeat),
                },
                BindGroupEntry {
                    binding: 5,
                    resource: sky.unwrap_or(&self.empty_sky).as_entire_binding(),
                },
            ],
        })
    }
}

pub(super) fn uniform(binding: u32) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

pub(super) fn texture(binding: u32, view_dimension: TextureViewDimension) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: true },
            view_dimension,
            multisampled: false,
        },
        count: None,
    }
}

pub(super) fn sampler(binding: u32) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Sampler(SamplerBindingType::Filtering),
        count: None,
    }
}
