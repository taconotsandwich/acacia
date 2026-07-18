use crate::test_helpers::try_init_gpu;

#[test]
fn headless_init_or_skip() {
    let Some(gpu) = try_init_gpu() else { return };
    assert!(!gpu.is_device_lost());
}

#[test]
fn device_lost_starts_false() {
    let Some(gpu) = try_init_gpu() else { return };
    assert!(!gpu.is_device_lost());
}

#[test]
fn adapter_info_non_empty() {
    let Some(gpu) = try_init_gpu() else { return };
    let info = gpu.adapter_info();
    assert!(!info.name.is_empty());
}

#[test]
fn supports_f16_matches_enabled_feature() {
    let Some(gpu) = try_init_gpu() else { return };
    // `supports_f16()` must reflect whether SHADER_F16 was enabled on the
    // device. The value is adapter-dependent, so only assert consistency.
    assert_eq!(
        gpu.supports_f16(),
        gpu.features().contains(wgpu::Features::SHADER_F16),
    );
}

#[test]
fn supports_multi_draw_indirect_matches_downlevel_capability() {
    let Some(gpu) = try_init_gpu() else { return };
    let downlevel = gpu.adapter().get_downlevel_capabilities();
    assert_eq!(
        gpu.supports_multi_draw_indirect(),
        downlevel
            .flags
            .contains(wgpu::DownlevelFlags::INDIRECT_EXECUTION),
    );
}

#[test]
fn supports_cube_array_shadows_matches_downlevel_flags() {
    let Some(gpu) = try_init_gpu() else { return };
    let downlevel = gpu.adapter().get_downlevel_capabilities();
    assert_eq!(
        gpu.supports_cube_array_shadows(),
        downlevel
            .flags
            .contains(wgpu::DownlevelFlags::CUBE_ARRAY_TEXTURES)
            && downlevel
                .flags
                .contains(wgpu::DownlevelFlags::COMPARISON_SAMPLERS),
    );
}

#[test]
fn supports_multi_draw_indirect_count_matches_enabled_feature() {
    let Some(gpu) = try_init_gpu() else { return };
    assert_eq!(
        gpu.supports_multi_draw_indirect_count(),
        gpu.features()
            .contains(wgpu::Features::MULTI_DRAW_INDIRECT_COUNT),
    );
}

#[test]
fn terrain_texture_features_are_requested_when_available() {
    let Some(gpu) = try_init_gpu() else { return };
    let supported = gpu.adapter().features();
    for feature in [
        wgpu::Features::FLOAT32_FILTERABLE,
        wgpu::Features::TEXTURE_FORMAT_16BIT_NORM,
    ] {
        if supported.contains(feature) {
            assert!(
                gpu.features().contains(feature),
                "GpuDevice must request terrain texture feature {feature:?} when supported",
            );
        }
    }
}
