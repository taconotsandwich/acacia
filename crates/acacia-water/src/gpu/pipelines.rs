use std::collections::BTreeSet;

use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, Buffer, ComputePipeline,
    ComputePipelineDescriptor, PipelineCompilationOptions, PipelineLayoutDescriptor, ShaderModuleDescriptor,
};
use acacia_gpu::{GpuDevice, GpuError};
use acacia_rhi::{BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, ShaderStages};
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};

pub(crate) struct WavePipelines {
    pub(crate) layout: BindGroupLayout,
    pub(crate) evolve: ComputePipeline,
    pub(crate) rows: ComputePipeline,
    pub(crate) columns: ComputePipeline,
}

impl WavePipelines {
    pub(crate) fn new(gpu: &GpuDevice, library: &ShaderLibrary) -> Result<Self, ShaderError> {
        let entry = |binding, ty| BindGroupLayoutEntry {
            binding,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Buffer {
                ty,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![
                entry(0, BufferBindingType::Uniform),
                entry(1, BufferBindingType::Storage { read_only: true }),
                entry(2, BufferBindingType::Storage { read_only: false }),
                entry(3, BufferBindingType::Storage { read_only: true }),
            ])
            .with_label("water cascades"),
        )?;
        let package = library.package(&VariantKey::new("water_cascades", BTreeSet::new()))?;
        let module = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("water/cascades.wgsl"),
            package,
        })?;
        let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("water cascades"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        })?;
        let make = |entry_point| {
            gpu.create_compute_pipeline(&ComputePipelineDescriptor {
                label: Some(entry_point),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some(entry_point),
                compilation_options: PipelineCompilationOptions::default(),
                cache: None,
            })
        };
        Ok(Self {
            evolve: make("evolve")?,
            rows: make("rows")?,
            columns: make("columns")?,
            layout,
        })
    }

    pub(crate) fn bind(
        &self,
        gpu: &GpuDevice,
        parameters: &Buffer,
        source: &Buffer,
        destination: &Buffer,
        phases: &Buffer,
    ) -> Result<BindGroup, GpuError> {
        fn entry(binding: u32, buffer: &Buffer) -> BindGroupEntry<'_> {
            BindGroupEntry {
                binding,
                resource: buffer.as_entire_binding(),
            }
        }
        gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("water cascade transform"),
            layout: &self.layout,
            lifetime: acacia_rhi::BindGroupLifetime::Persistent,
            entries: &[
                entry(0, parameters),
                entry(1, source),
                entry(2, destination),
                entry(3, phases),
            ],
        })
    }
}
