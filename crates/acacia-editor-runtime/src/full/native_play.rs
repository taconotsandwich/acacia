use std::path::{Path, PathBuf};

use acacia_app::{app::DylibRegistry, App};
use acacia_editor_play::PlayError;
use acacia_project::native_plugins::ResolvedNativePlugin;
use acacia_runtime::NativeScriptHost;
use acacia_script_rs::{NativeDataRegistry, NativeScriptRegistry};

pub(super) fn setup(
    app: &mut App,
    plugins: &[ResolvedNativePlugin],
    scripts_dir: &Path,
) -> Result<(), PlayError> {
    load_and_wire(app, plugins)?;
    NativeScriptHost::attach_authored(app).map_err(PlayError::backend)?;
    write_manifest(app, scripts_dir).map_err(PlayError::backend)
}

/// The dev dylib a resolved plugin's compiled artifact lives at.
pub(super) fn dylib_path(plugin: &ResolvedNativePlugin) -> PathBuf {
    acacia_dylib::dylib_output_path(&plugin.crate_dir, &plugin.library_name, "debug")
}

/// Load every plugin's prebuilt dev dylib into `app` and wire the Rust scripts
/// they register.
///
/// The script-bearing libraries are retained for the life of the process: the
/// wired registry holds pointers into their code, so unloading one would leave
/// those pointers dangling.
pub(super) fn load_and_wire(
    app: &mut App,
    plugins: &[ResolvedNativePlugin],
) -> Result<(), PlayError> {
    let mut loaded = Vec::with_capacity(plugins.len());
    for plugin in plugins {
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
        let loaded_name = app.load_dylib_plugin(&dylib).map_err(|error| {
            PlayError::backend(format!(
                "load native plugin '{name}' from {}: {error}",
                dylib.display()
            ))
        })?;
        loaded.push(loaded_name);
    }

    NativeScriptHost::wire(app, &[]).map_err(PlayError::backend)?;
    retain_script_libraries(app, &loaded);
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
    if let Some(registry) = scripts {
        super::native_manifest::write_behavior(registry, scripts_dir)?;
    }
    if let Some(registry) = data {
        super::native_manifest::write_data(registry, scripts_dir)?;
    }
    Ok(())
}

fn retain_script_libraries(app: &mut App, loaded: &[String]) {
    let script_libraries = loaded
        .iter()
        .filter(|name| NativeScriptHost::plugin_bears_scripts(app, name))
        .cloned()
        .collect::<Vec<_>>();
    if let Some(registry) = app.world.get_resource_mut::<DylibRegistry>() {
        for name in script_libraries {
            registry.leak_library(&name);
        }
    }
}

#[cfg(test)]
#[path = "../tests/full/native_play/mod.rs"]
mod tests;
