use super::*;

pub(in crate::shadow_feature) fn depth_primitive_state_for(
    mode: acacia_core::ShadowCastingMode,
    mirrored_view: bool,
) -> acacia_rhi::PrimitiveState {
    acacia_rhi::PrimitiveState {
        front_face: if mirrored_view {
            acacia_core::FrontFace::Cw
        } else {
            acacia_core::FrontFace::Ccw
        },
        cull_mode: (!acacia_core::engine::shadow_casting_mode_is_two_sided(mode)).then_some(acacia_rhi::Face::Front),
        ..Default::default()
    }
}

#[cfg(test)]
pub(in crate::shadow_feature) fn depth_primitive_state() -> acacia_rhi::PrimitiveState {
    depth_primitive_state_for(acacia_core::ShadowCastingMode::On, false)
}

pub(in crate::shadow_feature) fn depth_bias_state_for(depth_bias: f32, slope_bias: f32) -> acacia_rhi::DepthBiasState {
    acacia_rhi::DepthBiasState {
        constant: (depth_bias * 1000.0).round() as i32,
        slope_scale: slope_bias,
        clamp: 0.0,
    }
}

#[cfg(test)]
pub(in crate::shadow_feature) fn depth_bias_state(config: &ShadowConfig) -> acacia_rhi::DepthBiasState {
    depth_bias_state_for(config.depth_bias, config.slope_bias)
}

pub(in crate::shadow_feature) fn effective_depth_bias(
    default_depth: f32,
    default_slope: f32,
    override_bias: Option<ShadowBias>,
    area: bool,
) -> acacia_rhi::DepthBiasState {
    let (depth, mut slope) = match override_bias {
        Some(bias) => (bias.depth, bias.slope),
        None => (default_depth, default_slope),
    };
    if area {
        // Normalize the wide area projection's pixel-depth slope to the
        // 90-degree local projection, retaining authored bias scale.
        slope /= acacia_light3d::shadow::AREA_SHADOW_TAN_HALF_ANGLE_SQUARED.sqrt();
    }
    depth_bias_state_for(depth, slope)
}

pub(in crate::shadow_feature) fn depth_shader_module(
    gpu: &GpuDevice,
    shaders: &ShaderLibrary,
    name: &str,
) -> Result<acacia_gpu::api::ShaderModule, ShaderError> {
    let package = crate::shader_package::variant(shaders, name, Default::default())?;
    Ok(gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
        label: Some(name),
        package: &package,
    })?)
}

#[allow(clippy::too_many_arguments)]
pub(in crate::shadow_feature) fn depth_pipeline_from_module(
    gpu: &GpuDevice,
    label: &str,
    module: &acacia_gpu::api::ShaderModule,
    layout: &acacia_gpu::api::PipelineLayout,
    bias: acacia_rhi::DepthBiasState,
    multiview_mask: Option<std::num::NonZeroU32>,
    mode: acacia_core::ShadowCastingMode,
    mirrored_view: bool,
) -> Result<acacia_gpu::api::RenderPipeline, acacia_gpu::GpuError> {
    let vertex_layout = SurfaceVertex::position_only_layout();
    gpu.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: acacia_gpu::api::VertexState {
            module,
            entry_point: Some("vs_main"),
            buffers: std::slice::from_ref(&vertex_layout),
            compilation_options: Default::default(),
        },
        fragment: None,
        primitive: depth_primitive_state_for(mode, mirrored_view),
        depth_stencil: Some(acacia_rhi::DepthStencilState {
            format: acacia_rhi::TextureFormat::Depth32Float,
            depth_write_enabled: Some(true),
            depth_compare: Some(acacia_core::CompareFunction::Less),
            stencil: Default::default(),
            bias,
        }),
        multisample: Default::default(),
        multiview_mask,
        cache: None,
    })
}
