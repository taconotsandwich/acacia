use std::collections::BTreeSet;

use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, BufferInitDescriptor,
    ComputePass, ComputePipeline, ComputePipelineDescriptor, PipelineLayoutDescriptor, ShaderModuleDescriptor,
    TextureView,
};
use acacia_gpu::{GpuDevice, GpuError};
use acacia_light3d::GpuCloudShadow;
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, BufferUsages, ShaderStages,
    StorageTextureAccess, TextureFormat, TextureViewDimension,
};
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};

use crate::cloud_render::{CloudField, inputs::CloudInputs};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GridParameters {
    view: GpuCloudShadow,
    sun: [f32; 4],
}
const _: () = assert!(std::mem::size_of::<GridParameters>() == 80);

#[derive(Clone)]
pub(super) struct Dispatch {
    inputs: BindGroup,
    grid: BindGroup,
    side: u32,
}

pub(super) struct ShadowGpu {
    inputs: CloudInputs,
    grid: BindGroupLayout,
    pipeline: ComputePipeline,
}

impl ShadowGpu {
    pub fn new(gpu: &GpuDevice, library: &ShaderLibrary) -> Result<Self, ShaderError> {
        let inputs = CloudInputs::new(gpu)?;
        let grid = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![
                BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::Buffer {
                        ty: BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: 1,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::StorageTexture {
                        access: StorageTextureAccess::WriteOnly,
                        format: TextureFormat::R32Float,
                        view_dimension: TextureViewDimension::D3,
                    },
                    count: None,
                },
            ])
            .with_label("cloud shadow grid"),
        )?;
        let module = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("cloud shadow cache"),
            package: library.package(&VariantKey::new("cloud_shadow_cache", BTreeSet::new()))?,
        })?;
        let layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("cloud shadow cache"),
            bind_group_layouts: &[Some(&grid), Some(&inputs.layout)],
            immediate_size: 0,
        })?;
        let pipeline = gpu.create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("cloud shadow cache"),
            layout: Some(&layout),
            module: &module,
            entry_point: Some("cs_main"),
            compilation_options: Default::default(),
            cache: None,
        })?;
        Ok(Self { inputs, grid, pipeline })
    }

    pub fn snapshot(
        &self,
        gpu: &GpuDevice,
        field: &CloudField,
        metadata: GpuCloudShadow,
        sun: glam::Vec3,
        volume: &TextureView,
    ) -> Result<Dispatch, GpuError> {
        let inputs = self
            .inputs
            .snapshot(gpu, &field.key.params, field.noise.as_ref(), &field.weather, None)?;
        let parameters = GridParameters {
            view: metadata,
            sun: sun.extend(0.0).to_array(),
        };
        let buffer = gpu.create_buffer_init(&BufferInitDescriptor {
            label: Some("cloud shadow grid snapshot"),
            contents: bytemuck::bytes_of(&parameters),
            usage: BufferUsages::UNIFORM,
        })?;
        let grid = gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("cloud shadow grid"),
            layout: &self.grid,
            lifetime: acacia_rhi::BindGroupLifetime::Persistent,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(volume),
                },
            ],
        })?;
        Ok(Dispatch {
            inputs,
            grid,
            side: metadata.tile[3],
        })
    }

    pub fn dispatch(&self, pass: &mut ComputePass<'_>, fields: &[Dispatch]) {
        pass.set_pipeline(&self.pipeline);
        for field in fields {
            pass.set_bind_group(0, &field.grid, &[]);
            pass.set_bind_group(1, &field.inputs, &[]);
            let groups = field.side.div_ceil(4);
            pass.dispatch_workgroups(groups, groups, groups);
        }
    }
}
