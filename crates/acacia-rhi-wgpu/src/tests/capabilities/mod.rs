use acacia_rhi::TextureFormat;

use super::{enableable_texture_formats, requested_limits, rhi_limits};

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
    let requested = requested_limits(
        &supported,
        wgpu::Features::MULTIVIEW | wgpu::Features::IMMEDIATES,
    );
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
    let formats =
        enableable_texture_formats(wgpu::Features::TEXTURE_COMPRESSION_BC).collect::<Vec<_>>();

    assert!(formats.contains(&TextureFormat::R8Unorm));
    assert!(formats.contains(&TextureFormat::Bc1RgbaUnorm));
    assert!(!formats.contains(&TextureFormat::R16Unorm));
    assert!(!formats.contains(&TextureFormat::Etc2Rgb8Unorm));
    assert!(!formats.contains(&TextureFormat::Depth32FloatStencil8));
}
