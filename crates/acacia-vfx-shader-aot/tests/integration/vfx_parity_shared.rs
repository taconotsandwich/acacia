use std::sync::Arc;

use acacia_app::{App, FrameExecution, Time};
use acacia_core::ShaderBackend;
use acacia_shader::ShaderLibrary;
use acacia_shader_aot::build_shader_library;

pub(super) const DT: f32 = 1.0 / 30.0;
pub(super) const FRAMES: usize = 45;
pub(super) const SEED: u64 = 0x5eed;

pub(super) fn library(gpu: &acacia_gpu::GpuDevice) -> Arc<ShaderLibrary> {
    let backend = match gpu.backend().id {
        acacia_rhi::BackendId::METAL => ShaderBackend::Metal,
        acacia_rhi::BackendId::WGPU => ShaderBackend::Wgpu,
        acacia_rhi::BackendId::VULKAN => ShaderBackend::Ash,
        backend => panic!("unsupported particle fixture backend: {backend:?}"),
    };
    let registries: &[(&str, &[acacia_shader::ShaderVariantSet])] = &[
        ("acacia-vfx", acacia_vfx::engine::SHADER_VARIANT_SETS),
        ("acacia-render", &[acacia_render::shader_registry::KEYED_SORT_VARIANTS]),
    ];
    Arc::new(build_shader_library(registries, &[backend]).unwrap())
}

pub(super) fn step(app: &mut App) {
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>()).advance_seconds_before_schedule(DT);
    app.run_frame(FrameExecution::UpdateOnly);
    acacia_vfx::engine::run_gpu_particles(&mut app.world);
}

pub(super) fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 2e-3 * (1.0 + a.abs().max(b.abs()))
}
