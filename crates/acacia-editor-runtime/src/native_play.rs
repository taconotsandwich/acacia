use std::path::{Path, PathBuf};

use acacia_app::App;
use acacia_editor_play::PlayError;
use acacia_project::native_plugins::{PrebuiltNativePlugin, ResolvedNativePlugin};
use acacia_runtime::NativeScriptHost;
use acacia_script_host::{registry::NativeDataRegistry, registry::NativeScriptRegistry};

/// The dev dylib a resolved plugin's compiled artifact lives at.
pub(super) fn dylib_path(plugin: &ResolvedNativePlugin) -> PathBuf {
    acacia_dylib::dylib_output_path(&plugin.crate_dir, &plugin.library_name, "debug")
}

/// Load native extensions, then register the Rust scripts linked into this image.
/// A crate with the script API is linked into this image, so its C exports are too.
/// A library the project ships built loads where it is, under its key.
pub(super) fn load_and_wire(
    app: &mut App,
    plugins: &[ResolvedNativePlugin],
    prebuilt: &[PrebuiltNativePlugin],
) -> Result<(), PlayError> {
    let linked = plugins
        .iter()
        .filter(|plugin| plugin.links_script_api)
        .map(|plugin| plugin.key.as_str())
        .collect::<Vec<_>>();
    if !linked.is_empty() {
        app.load_linked_native_plugins(linked)
            .map_err(|error| PlayError::backend(format!("load a linked plugin: {error}")))?;
    }
    for plugin in plugins {
        if plugin.links_script_api {
            continue;
        }
        // The refusal names the package (what the user typed into Cargo.toml),
        // but the artifact on disk is named after the crate's `[lib].name` -
        // which only defaults to the dash-replaced package name.
        let name = &plugin.package_name;
        let dylib = dylib_path(plugin);
        if !dylib.exists() {
            // Typed, not phrased: the editor shell answers this one refusal by
            // offering to build the plugin, and it matches the variant.
            return Err(PlayError::NativePluginNotBuilt {
                plugin: name.clone(),
                dylib,
                crate_dir: plugin.crate_dir.clone(),
            });
        }
        app.load_dylib_plugin(&plugin.key, &dylib).map_err(|error| {
            PlayError::backend(format!("load native plugin '{name}' from {}: {error}", dylib.display()))
        })?;
    }
    for plugin in prebuilt {
        app.load_dylib_plugin(&plugin.key, &plugin.path).map_err(|error| {
            PlayError::backend(format!(
                "load native plugin '{}' from {}: {error}",
                plugin.key,
                plugin.path.display()
            ))
        })?;
    }

    NativeScriptHost::wire(app).map_err(|error| PlayError::backend(error.to_string()))?;
    Ok(())
}

/// Emit the native behavior and data manifests for whatever `app` has wired.
/// The registries are independent because a plugin may declare data types
/// without declaring any scripts.
pub(super) fn write_manifest(app: &App, scripts_dir: &Path) -> Result<(), String> {
    let scripts = NativeScriptHost::registry(app);
    let data = NativeScriptHost::data_registry(app);
    write_registries(scripts.as_deref(), data.as_deref(), scripts_dir)
}

pub(super) fn write_registries(
    scripts: Option<&NativeScriptRegistry>,
    data: Option<&NativeDataRegistry>,
    scripts_dir: &Path,
) -> Result<(), String> {
    let empty_scripts = NativeScriptRegistry::new();
    let empty_data = NativeDataRegistry::new();
    let document = acacia_script_host::manifest_json::render_manifest_from_registries(
        scripts.unwrap_or(&empty_scripts),
        data.unwrap_or(&empty_data),
    );
    if scripts.is_some() {
        acacia_editor_manifest::native_manifest::write_behavior(&document.scripts, scripts_dir)
            .map_err(|error| error.to_string())?;
    }
    if data.is_some() {
        acacia_editor_manifest::native_manifest::write_data(&document.data, scripts_dir)
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/native_play/mod.rs"]
mod tests;
