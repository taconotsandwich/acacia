use std::path::{Component, Path, PathBuf};

use acacia_engine_packages::{package_spec, EnginePackageDomain};

use crate::build::BuildContext;
use crate::error::BuildError as CliError;

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct RuntimeManifest {
    pub(super) project_name: String,
    pub(super) startup_world: Option<String>,
    pub(super) startup_node_bin: Option<String>,
    pub(super) max_save_slots: u32,
    #[serde(default = "default_persistence_encryption")]
    pub(super) persistence_encryption: String,
    #[serde(default = "default_persistence_integrity")]
    pub(super) persistence_integrity: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) persistence_secret_key_env: Option<String>,
    #[serde(default)]
    pub(super) engine_packages: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) project_settings: Vec<String>,
    /// Project-configured isometric sort angle in degrees. When `Some`,
    /// the runtime installs `IsometricProjection::from_angle_degrees(angle)`
    /// before `SpritePlugin` runs. When `None`, the renderer falls back to
    /// the default `x + y` formula.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) isometric_angle: Option<f32>,
    /// Project-configured YSort/IsometricSort depth scale. When `Some`, the
    /// runtime installs `YSortScale(scale)` before `SpritePlugin` runs. When
    /// `None`, the renderer quantizes depth at `1.0` (whole world units).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) y_sort_scale: Option<f32>,
    /// RELEASE static linking (the design notes): names of native plugins
    /// force-linked into the host executable. The runtime registers each with
    /// the C# DllImport resolver under the `@main` sentinel. Empty for dev
    /// builds (which use the `native_plugins` dylib map instead). Listed before
    /// the `native_plugins` table so the table stays last in the TOML.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) static_native_plugins: Vec<String>,
    #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty")]
    pub(super) native_plugins: std::collections::HashMap<String, String>,
}

pub(super) fn step_write_runtime_manifest(ctx: &BuildContext) -> Result<(), CliError> {
    eprintln!("step 10/14: writing runtime metadata...");

    let data_dir = ctx.build_dir.join("data");
    std::fs::create_dir_all(&data_dir)?;
    let startup_world = ctx.manifest.build.startup_world.clone();
    let startup_node_bin = startup_world
        .as_deref()
        .map(packed_node_path_for_startup_world)
        .transpose()?;
    let persistence_encryption = ctx
        .manifest
        .persistence
        .encryption
        .parse::<acacia_storage::PersistenceEncryption>()
        .map_err(|err| CliError::Other(err.to_string()))?;
    let persistence_integrity = ctx
        .manifest
        .persistence
        .integrity
        .parse::<acacia_storage::PersistenceIntegrity>()
        .map_err(|err| CliError::Other(err.to_string()))?;
    let persistence_secret_key_env = ctx
        .manifest
        .persistence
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
        max_save_slots: ctx.manifest.persistence.max_save_slots,
        persistence_encryption: persistence_encryption.as_str().to_string(),
        persistence_integrity: persistence_integrity.as_str().to_string(),
        persistence_secret_key_env,
        engine_packages: runtime_manifest_engine_packages(ctx),
        project_settings: collect_project_settings_manifest_paths(ctx)?,
        isometric_angle: ctx.manifest.rendering_2d.isometric_angle,
        y_sort_scale: ctx.manifest.rendering_2d.y_sort_scale,
        static_native_plugins: ctx.native_plugin_statics.clone(),
        native_plugins: ctx.native_plugin_outputs.clone(),
    };
    let toml = toml::to_string_pretty(&manifest)
        .map_err(|e| CliError::Other(format!("failed to serialize runtime metadata: {e}")))?;
    std::fs::write(data_dir.join("runtime.toml"), toml)?;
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
    let src_dir = ctx.project_dir.join("ProjectSettings");
    if !src_dir.is_dir() {
        return Ok(Vec::new());
    }

    let mut paths = Vec::new();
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
            paths.push(format!("ProjectSettings/{file_name}"));
        }
    }
    paths.sort();
    Ok(paths)
}

/// Stage `<project>/ProjectSettings/*.acaciadata` into `<build>/data/ProjectSettings/`
/// so the runtime can apply project settings (e.g. the InputSettings action
/// map) at boot. The runtime's `load_all_settings` scans
/// `<data_dir>/ProjectSettings/`, and `step_link` copies `build/data` into the
/// staged payload, so this is where authored bindings need to land. Only
/// `.acaciadata` files are copied; other ProjectSettings artifacts (e.g.
/// `audio_mixer.toml`) are consumed by their own build steps.
pub(super) fn step_copy_project_settings(ctx: &BuildContext) -> Result<(), CliError> {
    eprintln!("step 11/14: staging project settings...");

    let src_dir = ctx.project_dir.join("ProjectSettings");
    if !src_dir.is_dir() {
        eprintln!("  no ProjectSettings/ directory, skipping");
        return Ok(());
    }

    let dst_dir = ctx.build_dir.join("data/ProjectSettings");
    std::fs::create_dir_all(&dst_dir)?;

    let mut count = 0;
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
            std::fs::copy(&path, dst_dir.join(file_name))?;
            count += 1;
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

fn default_persistence_encryption() -> String {
    "none".to_string()
}

fn default_persistence_integrity() -> String {
    "none".to_string()
}
