use acacia_rhi::{TextureFormat, TextureFormatFeatures, TextureFormatRequirement, TextureUsages};

use super::{enableable_texture_formats, requested_limits, required_format_features, rhi_limits};

/// An adapter that can do more than wgpu's downlevel defaults: more storage
/// buffers per stage, colour attachments and bind groups than their 4.
fn capable_adapter() -> wgpu::Limits {
    wgpu::Limits {
        max_storage_buffers_per_shader_stage: 16,
        max_color_attachments: 8,
        max_bind_groups: 8,
        max_multiview_view_count: 4,
        max_immediate_size: 128,
        ..wgpu::Limits::default()
    }
}

#[test]
fn devices_open_at_the_limits_their_adapter_reports() {
    let supported = capable_adapter();
    let requested = requested_limits(&supported, wgpu::Features::MULTIVIEW | wgpu::Features::IMMEDIATES);
    assert_eq!(requested.max_storage_buffers_per_shader_stage, 16);
    assert_eq!(requested.max_color_attachments, 8);
    assert_eq!(requested, supported);
}

#[test]
fn feature_limits_stay_closed_without_their_features() {
    let supported = capable_adapter();
    let requested = requested_limits(&supported, wgpu::Features::empty());
    assert_eq!(
        requested,
        wgpu::Limits {
            max_multiview_view_count: 0,
            max_immediate_size: 0,
            ..supported
        }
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

#[test]
fn formats_requiring_unavailable_native_features_are_omitted() {
    let formats = enableable_texture_formats(wgpu::Features::TEXTURE_COMPRESSION_BC).collect::<Vec<_>>();

    assert!(formats.contains(&TextureFormat::R8Unorm));
    assert!(formats.contains(&TextureFormat::Bc1RgbaUnorm));
    assert!(!formats.contains(&TextureFormat::R16Unorm));
    assert!(!formats.contains(&TextureFormat::Etc2Rgb8Unorm));
    assert!(!formats.contains(&TextureFormat::Depth32FloatStencil8));
}

#[test]
fn array_limits_preserve_wgpu_budgets_without_collapsing_to_storage_image_limits() {
    let native = wgpu::Limits {
        max_binding_array_elements_per_shader_stage: 512,
        max_binding_array_sampler_elements_per_shader_stage: 32,
        max_sampled_textures_per_shader_stage: 200,
        max_storage_textures_per_shader_stage: 16,
        ..wgpu::Limits::default()
    };
    let limits = rhi_limits(&native);
    assert_eq!(limits.max_binding_array_sampled_image_elements_per_shader_stage, 512);
    assert_eq!(limits.max_binding_array_storage_image_elements_per_shader_stage, 512);
    assert_eq!(limits.max_binding_array_uniform_buffer_elements_per_shader_stage, 512);
    assert_eq!(limits.max_binding_array_storage_buffer_elements_per_shader_stage, 512);
    assert_eq!(limits.max_binding_array_sampler_elements_per_shader_stage, 32);
}

#[test]
fn required_format_features_does_not_enable_float32_filterable_for_unorm8() {
    let (_, adapter, _, _) = crate::headless_tests::noop_adapter_and_device();
    let enabled = required_format_features(
        &[TextureFormatRequirement {
            format: TextureFormat::Rgba8Unorm,
            required_usages: TextureUsages::empty(),
            required_features: TextureFormatFeatures::FILTERABLE,
        }],
        &adapter,
        wgpu::Features::empty(),
    )
    .expect("rgba8 filtering does not require FLOAT32_FILTERABLE");
    assert!(!enabled.contains(wgpu::Features::FLOAT32_FILTERABLE));
}
