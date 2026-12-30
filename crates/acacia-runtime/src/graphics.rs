use std::ffi::OsStr;
use std::sync::Arc;

use acacia_app::App;

use crate::RuntimeConfig;
use crate::graphics_backend_override::{GRAPHICS_BACKEND_ENV, parse_backend};

pub(crate) fn install(app: &mut App, config: &RuntimeConfig) -> Result<(), String> {
    let gpu_config = gpu_config(config, std::env::var_os(GRAPHICS_BACKEND_ENV).as_deref())?;
    let linked_backend = linked_backend(gpu_config.backend)?;
    let library = acacia_shader::ShaderLibrary::decode(include_bytes!(env!("ACACIA_SHADER_LIBRARY_PATH")))
        .map_err(|error| error.to_string())?;
    validate_library_backend(&library, &linked_backend)?;
    app.add_resource(gpu_config);
    app.add_plugin(acacia_shader::ShaderPlugin::new(Arc::new(library)));
    Ok(())
}

/// Draw with a device the host has already opened, and the shader library
/// baked for it, in place of opening one from the project's graphics settings.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn install_device(
    app: &mut App,
    device: acacia_gpu::GpuDevice,
    shaders: Arc<acacia_shader::ShaderLibrary>,
) -> Result<(), String> {
    validate_library_backend(&shaders, device.backend())?;
    app.add_plugin(acacia_shader::ShaderPlugin::new(shaders));
    acacia_gpu::GpuPlugin::insert_device(app, device);
    Ok(())
}

/// Load shader assets and CPU-side texture/compute registries for a player
/// that draws nothing: a script and a world may name shaders or create
/// runtime textures, render textures and compute buffers without a device,
/// and dropped handles still release on frame ticks.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn install_without_device(app: &mut App, config: &RuntimeConfig) {
    app.add_plugin(acacia_shader::ShaderPlugin::new(Arc::default()));
    if app.world.get_resource::<acacia_gpu::RuntimeTextureRegistry>().is_none() {
        app.add_resource(acacia_gpu::RuntimeTextureRegistry::new());
    }
    if app.world.get_resource::<acacia_gpu::RenderTextureRegistry>().is_none() {
        app.add_resource(acacia_gpu::RenderTextureRegistry::new());
    }
    app.schedule.add_system_to_set(
        acacia_ecs::Phase::PostRender,
        "TextureRelease",
        acacia_gpu::plugin::drain_dropped_textures_system,
    );
    let _ = config;
    #[cfg(feature = "acacia-compute")]
    if config.has_package("acacia-compute") {
        if app.world.get_resource::<acacia_gpu::ComputeShaderRegistry>().is_none() {
            app.add_resource(acacia_gpu::ComputeShaderRegistry::new());
        }
        if app.world.get_resource::<acacia_gpu::ComputeBufferRegistry>().is_none() {
            app.add_resource(acacia_gpu::ComputeBufferRegistry::new());
        }
        if app.world.get_resource::<acacia_gpu::ComputeDispatchQueue>().is_none() {
            app.add_resource(acacia_gpu::ComputeDispatchQueue::new());
        }
        if app.world.get_resource::<acacia_gpu::ReadbackRegistry>().is_none() {
            app.add_resource(acacia_gpu::ReadbackRegistry::new());
        }
        app.schedule.add_system_to_set(
            acacia_ecs::Phase::PostRender,
            "ComputeRelease",
            acacia_gpu::plugin::drain_dropped_compute_objects_system,
        );
    }
}

/// Logs which backend the opened graphics device runs on, and never the
/// adapter it opened.
pub(crate) fn log_active_backend(gpu: &acacia_gpu::GpuDevice) {
    log_backend(gpu.backend(), gpu.wgpu_api());
}

fn log_backend(backend: &acacia_gpu::LinkedBackend, wgpu_api: Option<&str>) {
    let kind = match wgpu_api {
        Some(api) => format!("wgpu on {api}"),
        None if backend.id == acacia_rhi::BackendId::METAL => "native Metal".to_owned(),
        None if backend.id == acacia_rhi::BackendId::VULKAN => "native Vulkan".to_owned(),
        None => backend.name.clone(),
    };
    tracing::info!("graphics backend: {kind}");
}

/// The project's graphics settings with the backend `ACACIA_GRAPHICS_BACKEND`
/// names, when it names one.
fn gpu_config(config: &RuntimeConfig, backend: Option<&OsStr>) -> Result<acacia_gpu::GraphicsConfig, String> {
    let mut gpu_config = config.graphics.to_gpu_config();
    if let Some(backend) = parse_backend(backend).map_err(|error| error.to_string())? {
        gpu_config.backend = backend;
    }
    Ok(gpu_config)
}

fn linked_backend(preference: acacia_core::GraphicsBackendPreference) -> Result<acacia_gpu::LinkedBackend, String> {
    acacia_gpu::linked_backend(preference).map_err(|error| error.to_string())
}

fn validate_library_backend(
    library: &acacia_shader::ShaderLibrary,
    backend: &acacia_gpu::LinkedBackend,
) -> Result<(), String> {
    for (key, package) in library.iter() {
        if package.artifact(backend.id).is_none() {
            let packaged = package
                .artifacts()
                .iter()
                .map(|artifact| artifact.artifact.backend.value())
                .collect::<Vec<_>>();
            return Err(format!(
                "baked shader '{}' variant {:?} has no {} artifact, found backend ids {packaged:?}",
                key.shader, key.defines, backend.name,
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/graphics/mod.rs"]
mod tests;
