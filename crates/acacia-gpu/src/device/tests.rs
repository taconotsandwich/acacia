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

use super::{
    adapter_is_acceptable, adapter_rank, initial_adapter_power_preference,
    select_best_adapter_index,
};
use wgpu::{DeviceType, PowerPreference};

const HARDWARE_TYPES: [DeviceType; 4] = [
    DeviceType::DiscreteGpu,
    DeviceType::IntegratedGpu,
    DeviceType::VirtualGpu,
    DeviceType::Other,
];

#[test]
fn browser_omits_power_preference_while_native_prefers_performance() {
    assert_eq!(
        initial_adapter_power_preference(true),
        PowerPreference::None
    );
    assert_eq!(
        initial_adapter_power_preference(false),
        PowerPreference::HighPerformance
    );
}

#[test]
fn cpu_adapter_rejected_by_default() {
    assert!(!adapter_is_acceptable(DeviceType::Cpu, false));
}

#[test]
fn cpu_adapter_accepted_when_allowed() {
    assert!(adapter_is_acceptable(DeviceType::Cpu, true));
}

#[test]
fn hardware_adapters_always_acceptable() {
    for device_type in HARDWARE_TYPES {
        assert!(adapter_is_acceptable(device_type, false));
        assert!(adapter_is_acceptable(device_type, true));
    }
}

#[test]
fn cpu_ranks_last() {
    let cpu = adapter_rank(DeviceType::Cpu);
    for device_type in HARDWARE_TYPES {
        assert!(
            adapter_rank(device_type) < cpu,
            "{device_type:?} must rank ahead of Cpu",
        );
    }
    // Full preference order: discrete < integrated < virtual < other < cpu.
    assert!(adapter_rank(DeviceType::DiscreteGpu) < adapter_rank(DeviceType::IntegratedGpu));
    assert!(adapter_rank(DeviceType::IntegratedGpu) < adapter_rank(DeviceType::VirtualGpu));
    assert!(adapter_rank(DeviceType::VirtualGpu) < adapter_rank(DeviceType::Other));
}

#[test]
fn selects_gpu_over_cpu_when_allowed() {
    // A real GPU must always win, even with CPU adapters permitted.
    let types = [DeviceType::Cpu, DeviceType::DiscreteGpu];
    assert_eq!(select_best_adapter_index(&types, true), Some(1));
}

#[test]
fn selects_discrete_over_integrated() {
    let types = [DeviceType::IntegratedGpu, DeviceType::DiscreteGpu];
    assert_eq!(select_best_adapter_index(&types, false), Some(1));
    assert_eq!(select_best_adapter_index(&types, true), Some(1));
}

#[test]
fn rejects_cpu_only_by_default() {
    let types = [DeviceType::Cpu];
    assert_eq!(select_best_adapter_index(&types, false), None);
}

#[test]
fn selects_cpu_only_when_allowed() {
    let types = [DeviceType::Cpu];
    assert_eq!(select_best_adapter_index(&types, true), Some(0));
}

#[test]
fn first_adapter_of_equal_rank_selected() {
    let types = [DeviceType::IntegratedGpu, DeviceType::IntegratedGpu];
    assert_eq!(select_best_adapter_index(&types, false), Some(0));
}
