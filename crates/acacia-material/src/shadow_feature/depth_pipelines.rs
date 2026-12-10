use super::*;

pub(in crate::shadow_feature) fn depth_primitive_state() -> acacia_rhi::PrimitiveState {
    acacia_rhi::PrimitiveState {
        cull_mode: Some(acacia_rhi::Face::Front),
        ..Default::default()
    }
}

pub(in crate::shadow_feature) fn depth_bias_state(config: &ShadowConfig) -> acacia_rhi::DepthBiasState {
    acacia_rhi::DepthBiasState {
        constant: (config.depth_bias * 1000.0).round() as i32,
        slope_scale: config.slope_bias,
        clamp: 0.0,
    }
}

pub(in crate::shadow_feature) fn depth_pipeline(
    gpu: &GpuDevice,
    shaders: &ShaderLibrary,
    name: &str,
    layout: &acacia_gpu::api::PipelineLayout,
    config: &ShadowConfig,
    multiview_mask: Option<std::num::NonZeroU32>,
) -> Result<acacia_gpu::api::RenderPipeline, ShaderError> {
    let package = crate::shader_package::variant(shaders, name, Default::default())?;
    let module = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
        label: Some(name),
        package: &package,
    })?;
    let vertex_layout = SurfaceVertex::position_only_layout();
    Ok(gpu.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
        label: Some(name),
        layout: Some(layout),
        vertex: acacia_gpu::api::VertexState {
            module: &module,
            entry_point: Some("vs_main"),
            buffers: std::slice::from_ref(&vertex_layout),
            compilation_options: Default::default(),
        },
        fragment: None,
        primitive: depth_primitive_state(),
        depth_stencil: Some(acacia_rhi::DepthStencilState {
            format: acacia_rhi::TextureFormat::Depth32Float,
            depth_write_enabled: Some(true),
            depth_compare: Some(acacia_core::CompareFunction::Less),
            stencil: Default::default(),
            bias: depth_bias_state(config),
        }),
        multisample: Default::default(),
        multiview_mask,
        cache: None,
    })?)
}
