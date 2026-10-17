use std::ffi::OsStr;
use std::sync::Arc;

use acacia_app::App;

use crate::RuntimeConfig;

const GRAPHICS_BACKEND_ENV: &str = "ACACIA_GRAPHICS_BACKEND";

pub(crate) fn install(app: &mut App, config: &RuntimeConfig) -> Result<(), String> {
    let gpu_config = gpu_config(config, std::env::var_os(GRAPHICS_BACKEND_ENV).as_deref())?;
    let linked_backend = linked_backend(gpu_config.backend)?;
    let library =
        acacia_shader::ShaderLibrary::decode(include_bytes!(env!("ACACIA_SHADER_LIBRARY_PATH")))
            .map_err(|error| error.to_string())?;
    validate_library_backend(&library, &linked_backend)?;
    app.add_resource(gpu_config);
    app.add_plugin(acacia_shader::ShaderPlugin::new(Arc::new(library)));
    Ok(())
}

/// Logs which backend the opened graphics device runs on, and never the
/// adapter it opened.
pub(crate) fn log_active_backend(gpu: &acacia_gpu::GpuDevice) {
    log_backend(gpu.backend(), gpu.wgpu_api());
}

fn log_backend(backend: &acacia_gpu::LinkedBackend, wgpu_api: Option<&str>) {
    let kind = match wgpu_api {
        Some(api) => format!("wgpu on {api}"),
        None if backend.id == acacia_gpu::BackendId::METAL => "native Metal".to_owned(),
        None if backend.id == acacia_gpu::BackendId::VULKAN => "native Vulkan".to_owned(),
        None => backend.name.clone(),
    };
    tracing::info!("graphics backend: {kind}");
}

/// The project's graphics settings with the backend `ACACIA_GRAPHICS_BACKEND`
/// names, when it names one. The launcher sets it for the editor it starts.
fn gpu_config(
    config: &RuntimeConfig,
    backend: Option<&OsStr>,
) -> Result<acacia_gpu::GraphicsConfig, String> {
    let mut gpu_config = config.graphics.to_gpu_config();
    if let Some(value) = backend {
        gpu_config.backend = match value.to_str() {
            Some("native") => acacia_gpu::GraphicsBackendPreference::Native,
            Some("wgpu") => acacia_gpu::GraphicsBackendPreference::Wgpu,
            _ => {
                return Err(format!(
                    "{GRAPHICS_BACKEND_ENV} must be 'native' or 'wgpu', found {value:?}"
                ))
            }
        };
    }
    Ok(gpu_config)
}

fn linked_backend(
    preference: acacia_gpu::GraphicsBackendPreference,
) -> Result<acacia_gpu::LinkedBackend, String> {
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
                .map(|artifact| artifact.artifact.backend.get())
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
