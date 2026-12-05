struct SsaoShaderPackages {
    main_f16: Option<ShaderArtifactPackage>,
    main_f32: Option<ShaderArtifactPackage>,
    blur: Option<ShaderArtifactPackage>,
    temporal: Option<ShaderArtifactPackage>,
    history_copy: Option<ShaderArtifactPackage>,
}

impl SsaoShaderPackages {
    fn from_world(world: &World) -> Self {
        Self {
            main_f16: crate::shader_package::fixed(world, "ssao_f16"),
            main_f32: crate::shader_package::fixed(world, "ssao_f32"),
            blur: crate::shader_package::fixed(world, "ssao_blur"),
            temporal: crate::shader_package::fixed(world, "ssao_temporal"),
            history_copy: crate::shader_package::fixed(world, "ssao_history_copy"),
        }
    }

    fn main(&self, supports_f16: bool) -> Option<&ShaderArtifactPackage> {
        if supports_f16 {
            self.main_f16.as_ref()
        } else {
            self.main_f32.as_ref()
        }
    }
}

/// Build-once GPU pipelines for the SSAO and SSAO-blur compute passes.
struct SsaoPipelines {
    main_layout: BindGroupLayout,
    main_pipeline: ComputePipeline,
    blur_layout: BindGroupLayout,
    blur_pipeline: ComputePipeline,
}

impl SsaoPipelines {
    fn build(
        gpu: &GpuDevice,
        main_package: &ShaderArtifactPackage,
        blur_package: &ShaderArtifactPackage,
    ) -> Result<Self, GpuError> {
        let main_bgl = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![
                crate::temporal::compute_sampled_tex_entry(0),
                BindGroupLayoutEntry {
                    binding: 1,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Uint,
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                crate::temporal::compute_storage_tex_entry(2, acacia_rhi::TextureFormat::R32Float),
                crate::temporal::compute_uniform_entry(3),
            ])
            .with_label("ssao_bgl"),
        )?;
        let (main_layout, main_pipeline) =
            crate::temporal::create_compute_pipeline(gpu, "ssao", main_bgl, main_package)?;

        let blur_bgl = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(blur_layout_entries()).with_label("ssao_blur_bgl"),
        )?;
        let (blur_layout, blur_pipeline) =
            crate::temporal::create_compute_pipeline(gpu, "ssao_blur", blur_bgl, blur_package)?;

        Ok(Self {
            main_layout,
            main_pipeline,
            blur_layout,
            blur_pipeline,
        })
    }
}

/// The blur shader's bindings: the AO it reads and the blurred AO it writes. A
/// binding the shader does not declare makes the pass's bind group invalid, so
/// the blur never runs and the lighting reads an empty occlusion texture.
fn blur_layout_entries() -> Vec<BindGroupLayoutEntry> {
    vec![
        crate::temporal::compute_sampled_tex_entry(0),
        crate::temporal::compute_storage_tex_entry(1, acacia_rhi::TextureFormat::R32Float),
    ]
}

fn ssao_pipelines(
    cell: &PostPipelineCell<SsaoPipelines>,
    gpu: &GpuDevice,
    packages: &SsaoShaderPackages,
) -> Result<Arc<SsaoPipelines>, String> {
    let main = packages
        .main(gpu.supports_f16())
        .ok_or_else(|| "baked SSAO shader package is missing".to_string())?;
    let blur = packages
        .blur
        .as_ref()
        .ok_or_else(|| "baked SSAO blur shader package is missing".to_string())?;
    cell.get_or_try_build(PostPipelineKey::variant_only(gpu.supports_f16(), gpu.id()), || {
        SsaoPipelines::build(gpu, main, blur)
    })
    .map_err(|error| error.to_string())
}

struct SsaoComputePipeline {
    layout: BindGroupLayout,
    pipeline: ComputePipeline,
}

fn ssao_temporal_pipeline(
    cell: &PostPipelineCell<SsaoComputePipeline>,
    gpu: &GpuDevice,
    package: &ShaderArtifactPackage,
) -> Result<Arc<SsaoComputePipeline>, GpuError> {
    cell.get_or_try_build(PostPipelineKey::variant_only(gpu.supports_f16(), gpu.id()), || {
        let (layout, pipeline) = crate::temporal::create_temporal_resolve_pipeline(
            gpu,
            "ssao_temporal",
            acacia_rhi::TextureFormat::R32Float,
            package,
        )?;
        Ok(SsaoComputePipeline { layout, pipeline })
    })
}

fn ssao_history_copy_pipeline(
    cell: &PostPipelineCell<SsaoComputePipeline>,
    gpu: &GpuDevice,
    package: &ShaderArtifactPackage,
) -> Result<Arc<SsaoComputePipeline>, GpuError> {
    cell.get_or_try_build(PostPipelineKey::variant_only(gpu.supports_f16(), gpu.id()), || {
        let (layout, pipeline) = crate::temporal::create_history_copy_pipeline(
            gpu,
            "ssao_history_copy",
            acacia_rhi::TextureFormat::R32Float,
            package,
        )?;
        Ok(SsaoComputePipeline { layout, pipeline })
    })
}

fn active_camera_projection(world: &World) -> (Mat4, Mat4, Mat4) {
    let (proj, view) = render_camera3d(world)
        .map(|(_, camera, transform)| (camera.projection_matrix(), camera.view_matrix(&transform)))
        .unwrap_or((Mat4::IDENTITY, Mat4::IDENTITY));
    (proj, proj.inverse(), view)
}

fn run_r32_copy(
    gpu: &GpuDevice,
    pass: &mut ComputePass<'_>,
    src: &TextureView,
    dst: &TextureView,
    width: u32,
    height: u32,
    pipeline: &SsaoComputePipeline,
) -> Result<(), GpuError> {
    crate::temporal::dispatch_history_copy(
        gpu,
        pass,
        "ssao_history_copy_bg",
        &pipeline.layout,
        &pipeline.pipeline,
        src,
        dst,
        width,
        height,
    )
}
