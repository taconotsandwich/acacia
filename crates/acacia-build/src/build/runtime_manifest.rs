use std::path::{Component, Path, PathBuf};

use acacia_app::SettingsScope;
use acacia_engine_packages::{package_spec, EnginePackageDomain};
use acacia_loader::{GraphicsManifest, GraphicsPreference, RuntimeManifest, SoftwareAdapterPolicy};
use acacia_project::manifest::{load_persistence_settings, load_rendering_2d_settings};

use crate::build::BuildContext;
use crate::error::BuildError as CliError;

pub(super) fn step_write_runtime_manifest(ctx: &BuildContext) -> Result<(), CliError> {
    eprintln!("step 10/14: writing runtime metadata...");

    let data_dir = ctx.build_dir.join("data");
    std::fs::create_dir_all(&data_dir)?;
    let startup_world = ctx.manifest.build.startup_world.clone();
    let startup_node_bin = startup_world
        .as_deref()
        .map(packed_node_path_for_startup_world)
        .transpose()?;
    let persistence = load_persistence_settings(&ctx.project_dir)?;
    let rendering_2d = load_rendering_2d_settings(&ctx.project_dir)?;
    let persistence_encryption = persistence
        .encryption
        .parse::<acacia_storage::PersistenceEncryption>()
        .map_err(|err| CliError::Other(err.to_string()))?;
    let persistence_integrity = persistence
        .integrity
        .parse::<acacia_storage::PersistenceIntegrity>()
        .map_err(|err| CliError::Other(err.to_string()))?;
    let persistence_secret_key_env = persistence
        .secret_key_env
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    if (persistence_encryption != acacia_storage::PersistenceEncryption::None
        || persistence_integrity != acacia_storage::PersistenceIntegrity::None)
        && persistence_secret_key_env.is_none()
    {
        return Err(CliError::Other(
            "persistence protection requires secret_key_env".to_string(),
        ));
    }

    let manifest = RuntimeManifest {
        project_name: ctx.manifest.project.name.clone(),
        startup_world,
        startup_node_bin,
        engine_packages: runtime_manifest_engine_packages(ctx),
        project_settings: collect_project_settings_manifest_paths(ctx)?,
        graphics: GraphicsManifest {
            backend: ctx.graphics_backend.as_str().to_string(),
            device_preference: graphics_preference_from_name(
                ctx.manifest.graphics.device_preference.as_str(),
            )?,
            software_adapter: software_policy_from_name(
                ctx.manifest.graphics.software_adapter.as_str(),
            )?,
            adapter_index: ctx.manifest.graphics.adapter_index,
        },
        isometric_angle: rendering_2d.isometric_angle,
        y_sort_scale: rendering_2d.y_sort_scale,
        max_save_slots: persistence.max_save_slots,
        persistence_encryption: persistence_encryption.as_str().to_string(),
        persistence_integrity: persistence_integrity.as_str().to_string(),
        persistence_secret_key_env,
        static_native_plugins: ctx.native_plugin_statics.clone(),
        native_plugins: sorted_native_plugins(&ctx.native_plugin_outputs),
    };
    let bytes = acacia_loader::binary_manifest::encode(&manifest);
    std::fs::write(data_dir.join("runtime.bin"), bytes)?;
    Ok(())
}

fn runtime_manifest_engine_packages(ctx: &BuildContext) -> Vec<String> {
    ctx.engine_packages
        .enabled()
        .iter()
        .filter(|package| match package_spec(package.as_str()) {
            Some(spec) => !matches!(
                spec.domain,
                EnginePackageDomain::Tooling
                    | EnginePackageDomain::BuildFoundation
                    | EnginePackageDomain::Platform
            ),
            None => true,
        })
        .cloned()
        .collect()
}

fn collect_project_settings_manifest_paths(ctx: &BuildContext) -> Result<Vec<String>, CliError> {
    let mut paths = Vec::new();
    for scope in SettingsScope::RUNTIME {
        let src_dir = scope.directory(&ctx.project_dir);
        if !src_dir.is_dir() {
            continue;
        }
        for entry in std::fs::read_dir(&src_dir)? {
            let entry = entry?;
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            if path.extension().and_then(|e| e.to_str()) != Some("acaciadata") {
                continue;
            }
            if let Some(file_name) = path.file_name().and_then(|name| name.to_str()) {
                paths.push(format!("settings/{}/{file_name}", scope.directory_name()));
            }
        }
    }
    paths.sort();
    Ok(paths)
}

/// Stage runtime-authoritative project and player settings into the build data
/// directory so the runtime can apply them at boot. User scope is editor-only.
pub(super) fn step_copy_project_settings(ctx: &BuildContext) -> Result<(), CliError> {
    eprintln!("step 11/14: staging project settings...");

    let mut count = 0;
    for scope in SettingsScope::RUNTIME {
        let src_dir = scope.directory(&ctx.project_dir);
        if !src_dir.is_dir() {
            continue;
        }
        let dst_dir = scope.directory(&ctx.build_dir.join("data"));
        std::fs::create_dir_all(&dst_dir)?;
        for entry in std::fs::read_dir(&src_dir)? {
            let entry = entry?;
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            if path.extension().and_then(|e| e.to_str()) != Some("acaciadata") {
                continue;
            }
            if let Some(file_name) = path.file_name() {
                let text = std::fs::read_to_string(&path)?;
                let table: toml::Table = text.parse().map_err(|e| {
                    CliError::Other(format!("failed to parse settings {}: {e}", path.display()))
                })?;
                let bytes = acacia_loader::binary_value::encode(&toml::Value::Table(table));
                std::fs::write(dst_dir.join(file_name), bytes)?;
                count += 1;
            }
        }
    }

    eprintln!("  staged {count} project settings files");
    Ok(())
}

fn packed_node_path_for_startup_world(path: &str) -> Result<String, CliError> {
    let project_relative = validated_startup_world_path(path)?;
    let mut packed = project_relative
        .strip_prefix("assets")
        .map(Path::to_path_buf)
        .map_err(|_| CliError::Other("startup_world must be under assets/".to_string()))?;
    if packed.as_os_str().is_empty() {
        return Err(CliError::Other(
            "startup_world must point to a .acacia file under assets/".to_string(),
        ));
    }
    packed.set_extension("bin");
    Ok(packed.to_string_lossy().replace('\\', "/"))
}

pub(super) fn validated_startup_world_path(path: &str) -> Result<PathBuf, CliError> {
    let source = Path::new(path);
    if source.as_os_str().is_empty() {
        return Err(CliError::Other(
            "startup_world must not be empty".to_string(),
        ));
    }
    if source.is_absolute() {
        return Err(CliError::Other(
            "startup_world must be project-relative".to_string(),
        ));
    }
    if source.extension().and_then(|value| value.to_str()) != Some("acacia") {
        return Err(CliError::Other(
            "startup_world must point to a .acacia node file".to_string(),
        ));
    }

    let mut normalized = PathBuf::new();
    for component in source.components() {
        match component {
            Component::Normal(value) => normalized.push(value),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(CliError::Other(
                    "startup_world must stay inside the project".to_string(),
                ));
            }
        }
    }
    Ok(normalized)
}

fn graphics_preference_from_name(name: &str) -> Result<GraphicsPreference, CliError> {
    match name {
        "auto" => Ok(GraphicsPreference::Auto),
        "performance" => Ok(GraphicsPreference::Performance),
        "efficiency" => Ok(GraphicsPreference::Efficiency),
        other => Err(CliError::Other(format!(
            "unknown graphics preference '{other}' in runtime manifest"
        ))),
    }
}

fn software_policy_from_name(name: &str) -> Result<SoftwareAdapterPolicy, CliError> {
    match name {
        "forbid" => Ok(SoftwareAdapterPolicy::Forbid),
        "allow_fallback" => Ok(SoftwareAdapterPolicy::AllowFallback),
        "require" => Ok(SoftwareAdapterPolicy::Require),
        other => Err(CliError::Other(format!(
            "unknown software adapter policy '{other}' in runtime manifest"
        ))),
    }
}

/// Flatten the native-plugin dylib map into `(name, path)` pairs sorted by
/// name, so [`acacia_loader::binary_manifest::encode`] emits a deterministic
/// manifest regardless of `HashMap` iteration order.
fn sorted_native_plugins(
    outputs: &std::collections::HashMap<String, String>,
) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = outputs
        .iter()
        .map(|(name, path)| (name.clone(), path.clone()))
        .collect();
    pairs.sort_by(|a, b| a.0.cmp(&b.0));
    pairs
}
