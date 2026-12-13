use acacia_core::{CompareFunction, FilterMode};
use acacia_gpu::api::{
    BindGroupLayout, Buffer, BufferInitDescriptor, ComputePipeline, ComputePipelineDescriptor,
    PipelineCompilationOptions, PipelineLayoutDescriptor, Sampler, ShaderModuleDescriptor, TextureView,
};
use acacia_gpu::{GpuDevice, GpuError, api::ShaderArtifactPackage};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, BufferUsages, Extent3d,
    SamplerBindingType, SamplerDescriptor, ShaderStages, StorageTextureAccess, TextureDescriptor, TextureDimension,
    TextureFormat, TextureSampleType, TextureUsages, TextureViewDescriptor, TextureViewDimension,
};

use super::resources::SHADOW_UNIFORMS_BYTES;

// The compute pipelines the fog dispatches. Each is built on the first frame
// that needs it, through a `PostPipelineCell` the feature owns, and every
// later frame dispatches the same one.

fn compute_buffer_entry(binding: u32, ty: BufferBindingType) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

/// The `cs_main` pipeline of `package` over one bind group of `layout`.
fn volumetric_compute_pipeline(
    gpu: &GpuDevice,
    label: &str,
    layouts: &[Option<&BindGroupLayout>],
    package: &ShaderArtifactPackage,
) -> Result<ComputePipeline, GpuError> {
    let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: layouts,
        immediate_size: 0,
    })?;
    let module = gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some(label),
        package,
    })?;
    gpu.create_compute_pipeline(&ComputePipelineDescriptor {
        label: Some(label),
        layout: Some(&pipeline_layout),
        module: &module,
        entry_point: Some("cs_main"),
        compilation_options: PipelineCompilationOptions::default(),
        cache: None,
    })
}

/// Copies `forward_plus_params` (storage) into a uniform-capable buffer.
pub(super) struct VolumetricClusterParamsPipeline {
    pub(super) layout: BindGroupLayout,
    pub(super) pipeline: ComputePipeline,
}

impl VolumetricClusterParamsPipeline {
    pub(super) fn build(gpu: &GpuDevice, package: &ShaderArtifactPackage) -> Result<Self, GpuError> {
        let layout_desc = BindGroupLayoutDescriptor::new(vec![
            compute_buffer_entry(0, BufferBindingType::Storage { read_only: true }),
            compute_buffer_entry(1, BufferBindingType::Storage { read_only: false }),
        ])
        .with_label("volumetric_cluster_params_bgl");
        let layout = gpu.create_bind_group_layout(&layout_desc)?;
        let pipeline = volumetric_compute_pipeline(gpu, "volumetric_cluster_params", &[Some(&layout)], package)?;
        Ok(Self { layout, pipeline })
    }
}

/// Scatters the lights into the froxel grid, for one light-list variant,
/// with what it binds in place of missing shadows.
pub(super) struct VolumetricScatterPipeline {
    pub(super) layout: BindGroupLayout,
    pub(super) environment_layout: BindGroupLayout,
    pub(super) no_sky: Buffer,
    pub(super) pipeline: ComputePipeline,
    /// A 1x1 depth texture bound when the frame has no shadow atlas.
    pub(super) no_shadow_atlas: TextureView,
    pub(super) no_shadow_array: TextureView,
    pub(super) no_shadow_cubes: TextureView,
    /// Zeroed shadow uniforms bound when the world has none.
    pub(super) no_shadow_uniforms: Buffer,
    pub(super) shadow_sampler: Sampler,
}

impl VolumetricScatterPipeline {
    pub(super) fn build(gpu: &GpuDevice, package: &ShaderArtifactPackage, clustered: bool) -> Result<Self, GpuError> {
        let storage_read = BufferBindingType::Storage { read_only: true };
        // Bindings 0..5: params, lights, froxel grid, shadow atlas, shadow
        // sampler, shadow uniforms (matching `ShadowBuffer`).
        let mut entries = vec![
            compute_buffer_entry(0, BufferBindingType::Uniform),
            compute_buffer_entry(1, storage_read),
            compute_buffer_entry(2, BufferBindingType::Storage { read_only: false }),
            BindGroupLayoutEntry {
                binding: 3,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Depth,
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 4,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Sampler(SamplerBindingType::Comparison),
                count: None,
            },
            compute_buffer_entry(5, BufferBindingType::Uniform),
        ];
        // The clustered variant adds bindings 6..8: the uniform copy of
        // forward_plus_params, then the Forward+ clusters and light indices.
        if clustered {
            entries.push(compute_buffer_entry(6, BufferBindingType::Uniform));
            entries.push(compute_buffer_entry(7, storage_read));
            entries.push(compute_buffer_entry(8, storage_read));
        }
        for (binding, dimension) in [
            (9, TextureViewDimension::D2Array),
            (10, TextureViewDimension::CubeArray),
            (11, TextureViewDimension::D2Array),
        ] {
            entries.push(BindGroupLayoutEntry {
                binding,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Depth,
                    view_dimension: dimension,
                    multisampled: false,
                },
                count: None,
            });
        }
        let layout = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(entries.to_vec()).with_label("volumetric_scatter_bgl"),
        )?;
        let env_desc = BindGroupLayoutDescriptor::new(vec![
            compute_buffer_entry(20, BufferBindingType::Uniform),
            compute_buffer_entry(18, BufferBindingType::Uniform),
        ])
        .with_label("volumetric_environment");
        let environment_layout = gpu.create_bind_group_layout(&env_desc)?;
        let no_sky = gpu.create_buffer_init(&BufferInitDescriptor {
            label: Some("volumetric_no_sky"),
            contents: &[0; acacia_light3d::ENVIRONMENT_SH_COEFFICIENTS * 16],
            usage: BufferUsages::UNIFORM,
        })?;
        let pipeline = volumetric_compute_pipeline(
            gpu,
            "volumetric_scatter",
            &[Some(&layout), Some(&environment_layout)],
            package,
        )?;
        let fallback = |dimension, layers| -> Result<TextureView, GpuError> {
            let desc = TextureDescriptor::new(
                Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: layers,
                },
                TextureDimension::D2,
                TextureFormat::Depth32Float,
                TextureUsages::TEXTURE_BINDING,
            )
            .with_label("volumetric_scatter_no_shadow");
            Ok(gpu.create_texture(&desc)?.create_view(&TextureViewDescriptor {
                dimension: Some(dimension),
                ..Default::default()
            }))
        };
        let no_shadow_atlas = fallback(TextureViewDimension::D2, 1)?;
        let no_shadow_array = fallback(TextureViewDimension::D2Array, 1)?;
        let no_shadow_cubes = fallback(TextureViewDimension::CubeArray, 6)?;
        let no_shadow_uniforms = gpu.create_buffer_init(&BufferInitDescriptor {
            label: Some("volumetric_scatter_no_shadow_uniforms"),
            contents: &[0u8; SHADOW_UNIFORMS_BYTES],
            usage: acacia_rhi::BufferUsages::UNIFORM,
        })?;
        let shadow_sampler = gpu.create_sampler(&SamplerDescriptor {
            label: Some("volumetric_scatter_shadow_sampler".into()),
            compare: Some(CompareFunction::LessEqual),
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        })?;
        Ok(Self {
            layout,
            pipeline,
            environment_layout,
            no_sky,
            no_shadow_atlas,
            no_shadow_array,
            no_shadow_cubes,
            no_shadow_uniforms,
            shadow_sampler,
        })
    }
}

/// Integrates each froxel column into the volume texture.
pub(super) struct VolumetricIntegratePipeline {
    pub(super) layout: BindGroupLayout,
    pub(super) pipeline: ComputePipeline,
}

impl VolumetricIntegratePipeline {
    pub(super) fn build(gpu: &GpuDevice, package: &ShaderArtifactPackage) -> Result<Self, GpuError> {
        let layout = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![
                compute_buffer_entry(0, BufferBindingType::Uniform),
                compute_buffer_entry(1, BufferBindingType::Storage { read_only: true }),
                BindGroupLayoutEntry {
                    binding: 2,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::StorageTexture {
                        access: StorageTextureAccess::WriteOnly,
                        format: TextureFormat::Rgba16Float,
                        view_dimension: TextureViewDimension::D3,
                    },
                    count: None,
                },
            ])
            .with_label("volumetric_integrate_bgl"),
        )?;
        let pipeline = volumetric_compute_pipeline(gpu, "volumetric_integrate", &[Some(&layout)], package)?;
        Ok(Self { layout, pipeline })
    }
}
