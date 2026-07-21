use acacia_rhi::GraphicsLimitRequirements;

use super::{requested_limits, rhi_limits};

#[test]
fn empty_requirements_do_not_request_capability_defaults() {
    let supported = wgpu::Limits::default();
    let requested = requested_limits(
        &GraphicsLimitRequirements::default(),
        &supported,
        wgpu::Features::empty(),
    )
    .expect("empty requirements are supported");
    assert_eq!(requested.max_texture_dimension_2d, 0);
    assert_eq!(requested.max_buffer_size, 0);
    assert_eq!(requested.max_non_sampler_bindings, 0);
    assert_eq!(
        requested.min_uniform_buffer_offset_alignment,
        supported.min_uniform_buffer_offset_alignment
    );
}

#[test]
fn immediate_limit_is_requested_only_when_enabled() {
    let supported = wgpu::Limits {
        max_immediate_size: 128,
        ..wgpu::Limits::default()
    };
    let required = GraphicsLimitRequirements {
        max_immediate_data_size: 64,
        ..GraphicsLimitRequirements::default()
    };
    let requested = requested_limits(&required, &supported, wgpu::Features::IMMEDIATES)
        .expect("immediate requirement is supported");
    assert_eq!(requested.max_immediate_size, 64);
}

#[test]
fn inter_stage_component_requirements_round_up_to_native_variables() {
    let supported = wgpu::Limits::default();
    let required = GraphicsLimitRequirements {
        max_inter_stage_shader_components: 5,
        max_inter_stage_shader_variables: 1,
        ..GraphicsLimitRequirements::default()
    };
    let requested = requested_limits(&required, &supported, wgpu::Features::empty())
        .expect("inter-stage requirements are supported");
    assert_eq!(requested.max_inter_stage_shader_variables, 2);
}

#[test]
fn native_inter_stage_variables_expand_to_rhi_component_capacity() {
    let native = wgpu::Limits {
        max_inter_stage_shader_variables: 7,
        ..wgpu::Limits::default()
    };
    let limits = rhi_limits(&native);
    assert_eq!(limits.max_inter_stage_shader_variables, 7);
    assert_eq!(limits.max_inter_stage_shader_components, 28);
}
