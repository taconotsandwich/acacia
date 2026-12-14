use acacia_ecs::World;
use acacia_gpu::api::{
    BindGroupLayout, ComputePass, ComputePipeline, ComputePipelineDescriptor, PipelineCompilationOptions,
    PipelineLayoutDescriptor, ShaderModuleDescriptor, TextureView,
};
use acacia_gpu::{GpuDevice, GpuError, api::ShaderArtifactPackage};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, ShaderStages, TextureFormat,
    TextureSampleType, TextureViewDimension,
};

pub(super) struct SsrShaderPackages {
    trace_f16: Option<ShaderArtifactPackage>,
    trace_f32: Option<ShaderArtifactPackage>,
    pub(super) hiz: Option<ShaderArtifactPackage>,
    pub(super) temporal: Option<ShaderArtifactPackage>,
    pub(super) history_copy: Option<ShaderArtifactPackage>,
    pub(super) depth_copy: Option<ShaderArtifactPackage>,
}

impl SsrShaderPackages {
    pub(super) fn from_world(world: &World) -> Self {
        Self {
            trace_f16: crate::shader_package::fixed(world, "ssr_f16"),
            trace_f32: crate::shader_package::fixed(world, "ssr_f32"),
            hiz: crate::shader_package::fixed(world, "hiz_build"),
            temporal: crate::shader_package::fixed(world, "ssr_temporal"),
            history_copy: crate::shader_package::fixed(world, "ssr_history_copy"),
            depth_copy: crate::shader_package::fixed(world, "ssao_history_copy"),
        }
    }

    pub(super) fn trace(&self, supports_f16: bool) -> Option<&ShaderArtifactPackage> {
        if supports_f16 {
            self.trace_f16.as_ref()
        } else {
            self.trace_f32.as_ref()
        }
    }
}

pub(super) struct SsrPipelines {
    pub(super) ssr_layout: BindGroupLayout,
    pub(super) ssr_pipeline: ComputePipeline,
}

impl SsrPipelines {
    pub(super) fn build(gpu: &GpuDevice, trace_package: &ShaderArtifactPackage) -> Result<Self, GpuError> {
        let uint_tex = |binding| BindGroupLayoutEntry {
            binding,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Texture {
                sample_type: TextureSampleType::Uint,
                view_dimension: TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let bgl = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![
                crate::temporal::compute_sampled_tex_entry(0),
                uint_tex(1),
                uint_tex(2),
                crate::temporal::compute_sampled_tex_entry(3),
                crate::temporal::compute_storage_tex_entry(4, TextureFormat::Rgba16Float),
                crate::temporal::compute_uniform_entry(5),
                crate::temporal::compute_sampled_tex_entry(6),
                BindGroupLayoutEntry {
                    binding: 8,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::Buffer {
                        ty: BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ])
            .with_label("ssr_bgl"),
        )?;
        let (ssr_layout, ssr_pipeline) = crate::temporal::create_compute_pipeline(gpu, "ssr", bgl, trace_package)?;
        Ok(Self {
            ssr_layout,
            ssr_pipeline,
        })
    }
}

const SSR_HIZ_MAX_MIPS: u32 = 10;

pub(super) fn ssr_hiz_mip_count(width: u32, height: u32) -> u32 {
    crate::hiz::mip_level_count(width, height, SSR_HIZ_MAX_MIPS)
}

pub(super) fn ssr_hiz_mip_offset(width: u32, height: u32, level: u32) -> u32 {
    crate::hiz::mip_offset_elements(width, height, level)
}

pub(super) fn ssr_hiz_buffer_size(width: u32, height: u32, levels: u32) -> u64 {
    crate::hiz::pyramid_buffer_size(width, height, levels)
}

pub(super) fn build_ssr_temporal_pipeline(
    gpu: &GpuDevice,
    shader_package: &ShaderArtifactPackage,
) -> Result<(BindGroupLayout, ComputePipeline), GpuError> {
    crate::temporal::create_temporal_resolve_pipeline(gpu, "ssr_temporal", TextureFormat::Rgba16Float, shader_package)
}

pub(super) struct TextureCopyDispatch<'a> {
    pub(super) src: &'a TextureView,
    pub(super) dst: &'a TextureView,
    pub(super) extent: [u32; 2],
    pub(super) format: TextureFormat,
    pub(super) shader_package: &'a ShaderArtifactPackage,
}

pub(super) fn build_ssr_copy_pipeline(
    gpu: &GpuDevice,
    shader_package: &ShaderArtifactPackage,
    format: TextureFormat,
) -> Result<(BindGroupLayout, ComputePipeline), GpuError> {
    crate::temporal::create_history_copy_pipeline(gpu, "ssr_history_copy", format, shader_package)
}

pub(super) fn run_texture_copy(
    gpu: &GpuDevice,
    pass: &mut ComputePass<'_>,
    dispatch: TextureCopyDispatch<'_>,
) -> Result<(), GpuError> {
    let TextureCopyDispatch {
        src,
        dst,
        extent: [width, height],
        format,
        shader_package,
    } = dispatch;
    let (bind_group_layout, pipeline) = build_ssr_copy_pipeline(gpu, shader_package, format)?;
    crate::temporal::dispatch_history_copy(
        gpu,
        pass,
        "ssr_history_copy_bg",
        &bind_group_layout,
        &pipeline,
        src,
        dst,
        width,
        height,
    )
}

pub(super) fn build_ssr_hiz_pipelines(
    gpu: &GpuDevice,
    shader_package: &ShaderArtifactPackage,
) -> Result<(BindGroupLayout, ComputePipeline, ComputePipeline), GpuError> {
    let layout = gpu.create_bind_group_layout(
        &BindGroupLayoutDescriptor::new(vec![
            crate::temporal::compute_uniform_entry(0),
            BindGroupLayoutEntry {
                binding: 1,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            crate::temporal::compute_sampled_tex_entry(2),
        ])
        .with_label("ssr_hiz_bgl"),
    )?;
    let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some("ssr_hiz_layout"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    })?;
    let shader_module = gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some("ssr_hiz_shader"),
        package: shader_package,
    })?;
    let mip0_pipeline = gpu.create_compute_pipeline(&ComputePipelineDescriptor {
        label: Some("ssr_hiz_mip0"),
        layout: Some(&pipeline_layout),
        module: &shader_module,
        entry_point: Some("cs_mip0"),
        compilation_options: PipelineCompilationOptions::default(),
        cache: None,
    })?;
    let down_pipeline = gpu.create_compute_pipeline(&ComputePipelineDescriptor {
        label: Some("ssr_hiz_down"),
        layout: Some(&pipeline_layout),
        module: &shader_module,
        entry_point: Some("cs_down"),
        compilation_options: PipelineCompilationOptions::default(),
        cache: None,
    })?;
    Ok((layout, mip0_pipeline, down_pipeline))
}
