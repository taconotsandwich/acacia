use std::collections::BTreeSet;

use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, ComputePipeline, ComputePipelineDescriptor,
    PipelineCompilationOptions, PipelineLayoutDescriptor, ShaderModuleDescriptor,
};
use acacia_gpu::{BufferStore, GpuBufferId, GpuDevice, GpuError};
use acacia_rhi::{BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, ShaderStages};
use acacia_shader::{ShaderLibrary, VariantKey};

#[derive(Clone)]
pub struct SkinnedMeshDeformerGpu {
    bind_group_layout: BindGroupLayout,
    pipeline: ComputePipeline,
}

impl SkinnedMeshDeformerGpu {
    pub fn from_library(gpu: &GpuDevice, shaders: &ShaderLibrary) -> Result<Self, String> {
        let package = shaders
            .package(&VariantKey::new("skinned_deform", BTreeSet::new()))
            .map_err(|error| error.to_string())?;
        Self::new(gpu, package).map_err(|error| error.to_string())
    }

    fn new(gpu: &GpuDevice, package: &acacia_gpu::ShaderArtifactPackage) -> Result<Self, GpuError> {
        let bind_group_layout = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![
                storage_layout_entry(0, true),
                storage_layout_entry(1, true),
                storage_layout_entry(2, false),
                storage_layout_entry(4, false),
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
            ])
            .with_label("skinned_mesh_deform"),
        )?;
        let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("skinned_mesh_deform"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        })?;
        let shader = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("skinned_mesh_deform"),
            package,
        })?;
        let pipeline = gpu.create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("skinned_mesh_deform"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some("cs_main"),
            compilation_options: PipelineCompilationOptions::default(),
            cache: None,
        })?;
        Ok(Self {
            bind_group_layout,
            pipeline,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn create_bind_group(
        &self,
        gpu: &GpuDevice,
        buffers: &BufferStore,
        base_vertices: GpuBufferId,
        deformation_inputs: GpuBufferId,
        output_vertices: GpuBufferId,
        previous_vertices: GpuBufferId,
        params: GpuBufferId,
    ) -> Result<BindGroup, GpuError> {
        gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("skinned_mesh_deform"),
            layout: &self.bind_group_layout,
            entries: &[
                buffer_entry(0, buffers.get(base_vertices)?),
                buffer_entry(1, buffers.get(deformation_inputs)?),
                buffer_entry(2, buffers.get(output_vertices)?),
                buffer_entry(4, buffers.get(previous_vertices)?),
                buffer_entry(3, buffers.get(params)?),
            ],
        })
    }

    pub(super) fn pipeline(&self) -> &ComputePipeline {
        &self.pipeline
    }
}

fn storage_layout_entry(binding: u32, read_only: bool) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn buffer_entry(binding: u32, buffer: &acacia_gpu::api::Buffer) -> BindGroupEntry<'_> {
    BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
    }
}
