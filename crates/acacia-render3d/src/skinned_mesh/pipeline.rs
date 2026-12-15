use std::collections::BTreeSet;

use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, ComputePipeline, ComputePipelineDescriptor,
    PipelineCompilationOptions, PipelineLayoutDescriptor, ShaderModuleDescriptor,
};
use acacia_gpu::{BufferStore, GpuBufferId, GpuDevice, GpuError, ShaderArtifactPackage};
use acacia_rhi::{BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, ShaderStages};
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};

/// Error building GPU compute pipelines for [`SkinnedMeshDeformerGpu`].
#[derive(Debug)]
pub enum SkinnedMeshPipelineError {
    Shader(ShaderError),
    Gpu(GpuError),
}

impl std::fmt::Display for SkinnedMeshPipelineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Shader(error) => error.fmt(f),
            Self::Gpu(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for SkinnedMeshPipelineError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Shader(error) => Some(error),
            Self::Gpu(error) => Some(error),
        }
    }
}

impl From<ShaderError> for SkinnedMeshPipelineError {
    fn from(error: ShaderError) -> Self {
        Self::Shader(error)
    }
}

impl From<GpuError> for SkinnedMeshPipelineError {
    fn from(error: GpuError) -> Self {
        Self::Gpu(error)
    }
}

/// The deformation kernel, which morphs and skins vertices, and the
/// surface-frame kernel, which rebuilds normals and tangents from deformed
/// positions.
#[derive(Clone)]
pub struct SkinnedMeshDeformerGpu {
    deform_layout: BindGroupLayout,
    deform_pipeline: ComputePipeline,
    surface_layout: BindGroupLayout,
    surface_pipeline: ComputePipeline,
}

/// The buffers one deformation dispatch binds.
pub(super) struct DeformBindings {
    pub(super) base_vertices: GpuBufferId,
    pub(super) inputs: GpuBufferId,
    pub(super) output: GpuBufferId,
    pub(super) previous: GpuBufferId,
    pub(super) params: GpuBufferId,
    pub(super) morph_deltas: GpuBufferId,
}

/// The buffers one surface-frame dispatch binds.
pub(super) struct SurfaceBindings {
    pub(super) topology: GpuBufferId,
    pub(super) output: GpuBufferId,
    pub(super) params: GpuBufferId,
    /// Three floats per vertex, read only with the position-stream flag.
    pub(super) positions: GpuBufferId,
}

impl SkinnedMeshDeformerGpu {
    pub fn from_library(gpu: &GpuDevice, shaders: &ShaderLibrary) -> Result<Self, SkinnedMeshPipelineError> {
        let package = |name: &str| shaders.package(&VariantKey::new(name, BTreeSet::new()));
        let deform = package("skinned_deform")?;
        let surface = package("skinned_surface_frame")?;
        Ok(Self::new(gpu, deform, surface)?)
    }

    fn new(gpu: &GpuDevice, deform: &ShaderArtifactPackage, surface: &ShaderArtifactPackage) -> Result<Self, GpuError> {
        let (deform_layout, deform_pipeline) = compute_pipeline(
            gpu,
            "skinned_mesh_deform",
            deform,
            vec![
                storage_layout_entry(0, true),
                storage_layout_entry(1, true),
                storage_layout_entry(2, false),
                uniform_layout_entry(3),
                storage_layout_entry(4, false),
                storage_layout_entry(5, true),
            ],
        )?;
        let (surface_layout, surface_pipeline) = compute_pipeline(
            gpu,
            "mesh_surface_frame",
            surface,
            vec![
                storage_layout_entry(0, true),
                storage_layout_entry(1, false),
                uniform_layout_entry(2),
                storage_layout_entry(3, true),
            ],
        )?;
        Ok(Self {
            deform_layout,
            deform_pipeline,
            surface_layout,
            surface_pipeline,
        })
    }

    pub(super) fn create_bind_group(
        &self,
        gpu: &GpuDevice,
        buffers: &BufferStore,
        bindings: &DeformBindings,
    ) -> Result<BindGroup, GpuError> {
        gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("skinned_mesh_deform"),
            layout: &self.deform_layout,
            entries: &[
                buffer_entry(0, buffers.get(bindings.base_vertices)?),
                buffer_entry(1, buffers.get(bindings.inputs)?),
                buffer_entry(2, buffers.get(bindings.output)?),
                buffer_entry(3, buffers.get(bindings.params)?),
                buffer_entry(4, buffers.get(bindings.previous)?),
                buffer_entry(5, buffers.get(bindings.morph_deltas)?),
            ],
        })
    }

    pub(super) fn create_surface_bind_group(
        &self,
        gpu: &GpuDevice,
        buffers: &BufferStore,
        bindings: &SurfaceBindings,
    ) -> Result<BindGroup, GpuError> {
        gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("mesh_surface_frame"),
            layout: &self.surface_layout,
            entries: &[
                buffer_entry(0, buffers.get(bindings.topology)?),
                buffer_entry(1, buffers.get(bindings.output)?),
                buffer_entry(2, buffers.get(bindings.params)?),
                buffer_entry(3, buffers.get(bindings.positions)?),
            ],
        })
    }

    pub(super) fn pipeline(&self) -> &ComputePipeline {
        &self.deform_pipeline
    }

    pub(super) fn surface_pipeline(&self) -> &ComputePipeline {
        &self.surface_pipeline
    }
}

fn compute_pipeline(
    gpu: &GpuDevice,
    label: &'static str,
    package: &ShaderArtifactPackage,
    entries: Vec<BindGroupLayoutEntry>,
) -> Result<(BindGroupLayout, ComputePipeline), GpuError> {
    let bind_group_layout = gpu.create_bind_group_layout(&BindGroupLayoutDescriptor::new(entries).with_label(label))?;
    let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[Some(&bind_group_layout)],
        immediate_size: 0,
    })?;
    let shader = gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some(label),
        package,
    })?;
    let pipeline = gpu.create_compute_pipeline(&ComputePipelineDescriptor {
        label: Some(label),
        layout: Some(&pipeline_layout),
        module: &shader,
        entry_point: Some("cs_main"),
        compilation_options: PipelineCompilationOptions::default(),
        cache: None,
    })?;
    Ok((bind_group_layout, pipeline))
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

fn uniform_layout_entry(binding: u32) -> BindGroupLayoutEntry {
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

fn buffer_entry(binding: u32, buffer: &acacia_gpu::api::Buffer) -> BindGroupEntry<'_> {
    BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
    }
}
