use acacia_rhi::GraphicsLimitRequirements;

use super::{requested_limits, rhi_limits};

#[test]
fn empty_requirements_keep_the_downlevel_profile_and_adapter_resolution() {
    let supported = wgpu::Limits::default();
    let baseline = wgpu::Limits::downlevel_defaults().using_resolution(supported.clone());
    let requested = requested_limits(
        &GraphicsLimitRequirements::default(),
        &supported,
        wgpu::Features::empty(),
    )
    .expect("empty requirements are supported");
    assert_eq!(
        requested.max_texture_dimension_2d,
        supported.max_texture_dimension_2d
    );
    assert_eq!(requested.max_buffer_size, baseline.max_buffer_size);
    assert_eq!(
        requested.max_non_sampler_bindings,
        baseline.max_non_sampler_bindings
    );
    assert_eq!(
        requested.min_uniform_buffer_offset_alignment,
        supported.min_uniform_buffer_offset_alignment
    );
}

#[test]
fn enabled_immediates_request_the_advertised_limit() {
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
    assert_eq!(requested.max_immediate_size, supported.max_immediate_size);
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
    assert_eq!(
        requested.max_inter_stage_shader_variables,
        wgpu::Limits::downlevel_defaults()
            .max_inter_stage_shader_variables
            .max(2)
    );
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
