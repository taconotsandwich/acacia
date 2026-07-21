use acacia_rhi::GraphicsLimitRequirements;

use super::requested_limits;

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
