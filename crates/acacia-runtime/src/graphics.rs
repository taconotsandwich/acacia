use std::sync::Arc;

use acacia_app::App;

use crate::RuntimeConfig;

pub(crate) fn install(app: &mut App, config: &RuntimeConfig) -> Result<(), String> {
    let gpu_config = config.graphics.to_gpu_config();
    let linked_backend = linked_backend(gpu_config.backend)?;
    let library =
        acacia_shader::ShaderLibrary::decode(include_bytes!(env!("ACACIA_SHADER_LIBRARY_PATH")))
            .map_err(|error| error.to_string())?;
    validate_library_backend(&library, &linked_backend)?;
    app.add_resource(gpu_config);
    app.add_plugin(acacia_shader::ShaderPlugin::new(Arc::new(library)));
    Ok(())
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
        let artifacts = package.artifacts();
        if artifacts.len() != 1 || artifacts[0].artifact.backend != backend.id {
            let packaged = artifacts
                .iter()
                .map(|artifact| artifact.artifact.backend.get())
                .collect::<Vec<_>>();
            return Err(format!(
                "baked shader '{}' variant {:?} must contain exactly the linked {} artifact, found backend ids {packaged:?}",
                key.shader, key.defines, backend.name,
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/graphics/mod.rs"]
mod tests;
