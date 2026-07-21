use std::sync::Arc;

use acacia_app::App;

use crate::RuntimeConfig;

pub(crate) fn install(app: &mut App, config: &RuntimeConfig) -> Result<(), String> {
    let gpu_config = config.graphics.to_gpu_config()?;
    validate_linked_backend(&config.graphics.backend)?;
    let library =
        acacia_shader::ShaderLibrary::decode(include_bytes!(env!("ACACIA_SHADER_LIBRARY_PATH")))
            .map_err(|error| error.to_string())?;
    validate_library_backend(&library, &config.graphics.backend)?;
    app.add_resource(gpu_config);
    app.add_plugin(acacia_shader::ShaderPlugin::new(Arc::new(library)));
    Ok(())
}

fn validate_linked_backend(requested: &str) -> Result<(), String> {
    backend_id(requested)?;
    let compiled = acacia_gpu::BackendRegistry::with_linked_backends()
        .map_err(|error| error.to_string())?
        .linked_backends()
        .into_iter()
        .map(|backend| backend.name)
        .collect::<Vec<_>>();
    if !compiled.iter().any(|backend| backend == requested) {
        return Err(format!(
            "runtime graphics metadata selects '{requested}', but the executable links {compiled:?}"
        ));
    }
    Ok(())
}

fn validate_library_backend(
    library: &acacia_shader::ShaderLibrary,
    requested: &str,
) -> Result<(), String> {
    let id = backend_id(requested)?;
    for (key, package) in library.iter() {
        if package.artifact(id).is_none() {
            return Err(format!(
                "baked shader '{}' variant {:?} has no {requested} artifact",
                key.shader, key.defines
            ));
        }
    }
    Ok(())
}

fn backend_id(backend: &str) -> Result<acacia_gpu::BackendId, String> {
    match backend {
        "wgpu" => Ok(acacia_gpu::BackendId::WGPU),
        "metal" => Ok(acacia_gpu::BackendId::METAL),
        _ => Err(format!("unknown graphics backend '{backend}'")),
    }
}

#[cfg(test)]
mod tests {
    use acacia_gpu::StartupBackend;

    use super::backend_id;
    use crate::config::RuntimeGraphicsConfig;

    #[test]
    fn runtime_metadata_accepts_only_implemented_backends() {
        assert_eq!(backend_id("wgpu").unwrap(), acacia_gpu::BackendId::WGPU);
        assert_eq!(backend_id("metal").unwrap(), acacia_gpu::BackendId::METAL);
        assert!(backend_id("ash").is_err());
    }

    #[test]
    fn baked_backend_is_the_only_runtime_selection() {
        let graphics = RuntimeGraphicsConfig {
            backend: "metal".to_string(),
            ..RuntimeGraphicsConfig::default()
        };
        assert_eq!(
            graphics.to_gpu_config().unwrap().selection.startup,
            StartupBackend::Named("metal".to_string())
        );

        let unknown = RuntimeGraphicsConfig {
            backend: "ash".to_string(),
            ..RuntimeGraphicsConfig::default()
        };
        assert!(unknown.to_gpu_config().is_err());
    }
}
