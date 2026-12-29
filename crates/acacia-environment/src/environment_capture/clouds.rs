use std::collections::BTreeSet;

use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindingResource, Buffer, ComputePass, ComputePipeline,
    ComputePipelineDescriptor, PipelineLayoutDescriptor, Sampler, ShaderModuleDescriptor, TextureView,
};
use acacia_gpu::{GpuDevice, GpuError};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, ShaderStages, StorageTextureAccess, TextureFormat,
    TextureSampleType, TextureViewDimension,
};
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};

use crate::cloud_render::{CloudField, inputs::CloudInputs};

pub(super) struct CloudCapture {
    inputs: CloudInputs,
    pipeline: ComputePipeline,
    output: BindGroup,
}

impl CloudCapture {
    pub(super) fn new(
        gpu: &GpuDevice,
        library: &ShaderLibrary,
        clear: &TextureView,
        capture: &TextureView,
        sampler: &Sampler,
    ) -> Result<Self, ShaderError> {
        let inputs = CloudInputs::new(gpu)?;
        let output_layout = gpu.create_bind_group_layout(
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
                BindGroupLayoutEntry {
                    binding: 1,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::StorageTexture {
                        access: StorageTextureAccess::WriteOnly,
                        format: TextureFormat::Rgba16Float,
                        view_dimension: TextureViewDimension::D2Array,
                    },
                    count: None,
                },
                super::gpu::sampler_entry(2),
            ])
            .with_label("cloud capture"),
        )?;
        let module = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("cloud capture"),
            package: library.package(&VariantKey::new("cloud_capture", BTreeSet::new()))?,
        })?;
        let layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("cloud capture"),
            bind_group_layouts: &[Some(&output_layout), Some(&inputs.layout)],
            immediate_size: 0,
        })?;
        let pipeline = gpu.create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("cloud capture"),
            layout: Some(&layout),
            module: &module,
            entry_point: Some("cs_main"),
            compilation_options: Default::default(),
            cache: None,
        })?;
        let output = gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("cloud capture"),
            layout: &output_layout,
            lifetime: acacia_rhi::BindGroupLifetime::Persistent,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(clear),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(capture),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::Sampler(sampler),
                },
            ],
        })?;
        Ok(Self {
            inputs,
            pipeline,
            output,
        })
    }

    pub(super) fn prepare(&self, gpu: &GpuDevice, field: &CloudField, sky: &Buffer) -> Result<BindGroup, GpuError> {
        self.inputs
            .prepare(gpu, &field.key.params, &field.noise, &field.weather, Some(sky))
    }

    pub(super) fn dispatch(&self, pass: &mut ComputePass<'_>, inputs: &BindGroup, groups: u32) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.output, &[]);
        pass.set_bind_group(1, inputs, &[]);
        pass.dispatch_workgroups(groups, groups, 6);
    }
}
