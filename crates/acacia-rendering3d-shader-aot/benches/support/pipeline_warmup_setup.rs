use std::{path::Path, sync::Arc};

use acacia_gpu::GpuDevice;
use acacia_shader::ShaderLibrary;
use acacia_shader_aot::{ShaderBackend, build_shader_library};
use acacia_shader_groups::CrateRegistry;

const REGISTRIES: &[CrateRegistry] = &[
    (
        "acacia-material",
        acacia_material::shader_registry::SHADER_VARIANT_SETS,
    ),
    (
        "acacia-light3d",
        acacia_light3d::shader_registry::VARIANT_SETS,
    ),
    (
        "acacia-render3d",
        acacia_render3d::shader_registry::VARIANT_SETS,
    ),
    (
        "acacia-render",
        acacia_render::shader_registry::VARIANT_SETS,
    ),
    (
        "acacia-post",
        acacia_post::shader_registry::SHARED_VARIANT_SETS,
    ),
    (
        "acacia-post/post3d",
        acacia_post::shader_registry::POST3D_VARIANT_SETS,
    ),
    ("acacia-line", acacia_line::shader_registry::VARIANT_SETS),
];

fn backend(gpu: &GpuDevice) -> ShaderBackend {
    match gpu.backend().id {
        acacia_gpu::BackendId::WGPU => ShaderBackend::Wgpu,
        acacia_gpu::BackendId::METAL => ShaderBackend::Metal,
        acacia_gpu::BackendId::VULKAN => ShaderBackend::Ash,
        backend => panic!("unsupported pipeline warmup backend: {backend:?}"),
    }
}

pub(crate) fn prepare(destination: &Path) -> Result<(), String> {
    if !destination.is_absolute() || destination.exists() {
        return Err("pipeline warmup preparation requires a fresh absolute directory".into());
    }
    let gpu = GpuDevice::new_with_config(&acacia_gpu_test_support::gpu_test_graphics_config())
        .map_err(|error| error.to_string())?;
    let backend = backend(&gpu);
    let shaders =
        build_shader_library(REGISTRIES, &[backend]).map_err(|error| error.to_string())?;
    std::fs::create_dir_all(destination).map_err(|error| error.to_string())?;
    std::fs::write(
        destination.join("shaders.acsl"),
        shaders.encode().map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    std::fs::write(destination.join("backend"), backend.name()).map_err(|error| error.to_string())
}

pub(crate) fn load(destination: &Path, gpu: &GpuDevice) -> Result<Arc<ShaderLibrary>, String> {
    let expected =
        std::fs::read_to_string(destination.join("backend")).map_err(|error| error.to_string())?;
    if expected != backend(gpu).name() {
        return Err("prepared pipeline warmup backend changed".into());
    }
    ShaderLibrary::decode(
        &std::fs::read(destination.join("shaders.acsl")).map_err(|error| error.to_string())?,
    )
    .map(Arc::new)
    .map_err(|error| error.to_string())
}
