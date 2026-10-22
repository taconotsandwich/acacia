use super::*;

pub(super) fn depth_pipelines(
    gpu: &GpuDevice,
    shaders: &ShaderLibrary,
    name: &str,
    layout: &acacia_gpu::api::PipelineLayout,
    config: &ShadowConfig,
    multiview_mask: Option<std::num::NonZeroU32>,
) -> Result<[acacia_gpu::api::RenderPipeline; 2], ShaderError> {
    let build = |storage: bool| {
        let defines = if storage {
            std::collections::BTreeSet::from(["STORAGE_INSTANCES".to_string()])
        } else {
            std::collections::BTreeSet::new()
        };
        let package = crate::shader_package::variant(shaders, name, defines)?;
        let module = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
            label: Some(name),
            package: &package,
        })?;
        let vertex_layout = SurfaceVertex::position_only_layout();
        Ok::<_, ShaderError>(gpu.create_render_pipeline(
            &acacia_gpu::api::RenderPipelineDescriptor {
                label: Some(name),
                layout: Some(layout),
                vertex: acacia_gpu::api::VertexState {
                    module: &module,
                    entry_point: Some("vs_main"),
                    buffers: std::slice::from_ref(&vertex_layout),
                    compilation_options: Default::default(),
                },
                fragment: None,
                primitive: acacia_gpu::api::PrimitiveState {
                    topology: acacia_gpu::api::PrimitiveTopology::TriangleList,
                    front_face: acacia_gpu::api::FrontFace::Ccw,
                    cull_mode: Some(acacia_gpu::api::Face::Front),
                    ..Default::default()
                },
                depth_stencil: Some(acacia_gpu::api::DepthStencilState {
                    format: acacia_gpu::api::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(acacia_gpu::api::CompareFunction::Less),
                    stencil: Default::default(),
                    bias: acacia_gpu::api::DepthBiasState {
                        constant: (config.depth_bias * 1000.0).round() as i32,
                        slope_scale: config.slope_bias,
                        clamp: 0.0,
                    },
                }),
                multisample: Default::default(),
                multiview_mask,
                cache: None,
            },
        )?)
    };
    Ok([build(false)?, build(true)?])
}
