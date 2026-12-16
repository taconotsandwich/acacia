//! The compute pipeline that measures a view's luminance.

use std::sync::Arc;

use acacia_ecs::{Resource, World};
use acacia_gpu::GpuDevice;
use acacia_gpu::api::{
    BindGroupLayout, ComputePipeline, ComputePipelineDescriptor, PipelineCompilationOptions, PipelineLayoutDescriptor,
    ShaderModuleDescriptor,
};
use acacia_rhi::ShaderStages;
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, TextureSampleType,
    TextureViewDimension,
};
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache};

/// The pipeline [`AcaciaExposureMeterFeature`](super::AcaciaExposureMeterFeature) measures
/// with. Clones share it.
#[derive(Clone)]
pub struct ExposureMeterPipeline(pub(super) Arc<Pipeline>);

pub(super) struct Pipeline {
    pub(super) layout: BindGroupLayout,
    pub(super) pipeline: ComputePipeline,
}

impl Resource for ExposureMeterPipeline {}

/// Build [`ExposureMeterPipeline`] from the world's GPU device and baked
/// shader library, once, so the exposure meter can measure. A world without a
/// complete GPU context is left untouched.
pub fn install_exposure_meter(world: &mut World) {
    if world.get_resource::<ExposureMeterPipeline>().is_some() {
        return;
    }
    let Some(shaders) = world
        .get_resource::<ShaderVariantCache>()
        .map(|cache| cache.library().clone())
    else {
        return;
    };
    let pipeline = {
        let Some(gpu) = world.get_resource::<GpuDevice>() else {
            return;
        };
        ExposureMeterPipeline::new(&gpu, &shaders).unwrap_or_else(|error| {
            panic!("exposure meter GPU initialization rejected its baked shader package: {error}")
        })
    };
    world.insert_resource(pipeline);
}

impl ExposureMeterPipeline {
    fn new(gpu: &GpuDevice, shaders: &ShaderLibrary) -> Result<Self, ShaderError> {
        let layout = gpu.create_bind_group_layout(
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
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: false },
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: 2,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::Buffer {
                        ty: BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ])
            .with_label("exposure_histogram"),
        )?;
        let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("exposure_histogram"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        })?;
        let package = crate::shader_package::library_fixed(shaders, "exposure_histogram")?;
        let module = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("exposure_histogram"),
            package: &package,
        })?;
        let pipeline = gpu.create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("exposure_histogram"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("cs_main"),
            compilation_options: PipelineCompilationOptions::default(),
            cache: None,
        })?;
        Ok(Self(Arc::new(Pipeline { layout, pipeline })))
    }
}
