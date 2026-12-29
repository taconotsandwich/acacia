//! One projection pipeline and scratch allocation, with a target for each
//! distinct radiance field the environment needs.

use acacia_gpu::GpuDevice;
use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, Buffer, ComputePass,
    ComputePipeline, Sampler, Texture,
};
use acacia_light3d::ENVIRONMENT_SH_COEFFICIENTS;
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, BufferDescriptor, BufferUsages,
    SamplerDescriptor, ShaderStages, TextureSampleType, TextureViewDescriptor, TextureViewDimension,
};
use acacia_shader::{ShaderError, ShaderLibrary};

use super::gpu::{CAPTURE_SIZE, capture_pipeline, sampler_entry};

const TILE_TEXELS: u32 = 16;
const TILES: u32 = CAPTURE_SIZE.div_ceil(TILE_TEXELS);
const SH_BYTES: u64 = (ENVIRONMENT_SH_COEFFICIENTS * 16) as u64;

pub(super) struct ShProjection {
    tiles: ComputePipeline,
    sum: ComputePipeline,
    layout: BindGroupLayout,
    scratch: Buffer,
    pub(super) nearest: Sampler,
}

pub(super) struct ShTarget {
    group: BindGroup,
    pub(super) coefficients: Buffer,
}

impl ShProjection {
    pub(super) fn new(gpu: &GpuDevice, library: &ShaderLibrary) -> Result<Self, ShaderError> {
        let layout = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![
                BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: true },
                        view_dimension: TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                sampler_entry(1),
                storage_entry(2),
                storage_entry(3),
            ])
            .with_label("environment sh"),
        )?;
        let nearest = gpu.create_sampler(&SamplerDescriptor {
            label: Some("environment sh capture".into()),
            ..Default::default()
        })?;
        let scratch = gpu.create_buffer(&BufferDescriptor::labeled(
            "environment sh tiles",
            u64::from(TILES * TILES * 6) * SH_BYTES,
            BufferUsages::STORAGE,
        ))?;
        Ok(Self {
            tiles: capture_pipeline(gpu, library, "sky_capture_sh", "cs_tiles", &layout)?,
            sum: capture_pipeline(gpu, library, "sky_capture_sh", "cs_sum", &layout)?,
            layout,
            scratch,
            nearest,
        })
    }

    pub(super) fn target(&self, gpu: &GpuDevice, cube: &Texture) -> Result<ShTarget, ShaderError> {
        let faces = cube.create_view(&TextureViewDescriptor {
            label: Some("environment sh capture".into()),
            dimension: Some(TextureViewDimension::D2Array),
            array_layer_count: Some(6),
            ..Default::default()
        });
        let coefficients = gpu.create_buffer(&BufferDescriptor::labeled(
            "environment sh",
            SH_BYTES,
            BufferUsages::STORAGE | BufferUsages::UNIFORM | BufferUsages::COPY_SRC,
        ))?;
        let group = gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("environment sh"),
            layout: &self.layout,
            lifetime: acacia_rhi::BindGroupLifetime::Persistent,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&faces),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Sampler(&self.nearest),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: self.scratch.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: coefficients.as_entire_binding(),
                },
            ],
        })?;
        Ok(ShTarget { group, coefficients })
    }

    pub(super) fn dispatch(&self, pass: &mut ComputePass<'_>, target: &ShTarget) {
        pass.set_pipeline(&self.tiles);
        pass.set_bind_group(0, &target.group, &[]);
        pass.dispatch_workgroups(TILES, TILES, 6);
        pass.set_pipeline(&self.sum);
        pass.set_bind_group(0, &target.group, &[]);
        pass.dispatch_workgroups(1, 1, 1);
    }
}

fn storage_entry(binding: u32) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Storage { read_only: false },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}
