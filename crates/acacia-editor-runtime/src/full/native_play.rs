use std::path::{Path, PathBuf};

use acacia_app::{app::DylibRegistry, App};
use acacia_project::native_plugins::ResolvedNativePlugin;
use acacia_runtime::NativeScriptHost;

pub(super) fn setup(
    app: &mut App,
    plugins: &[ResolvedNativePlugin],
    scripts_dir: &Path,
) -> Result<(), String> {
    load_and_wire(app, plugins)?;
    NativeScriptHost::attach_authored(app)?;
    write_manifest(app, scripts_dir)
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
pub(super) fn load_and_wire(app: &mut App, plugins: &[ResolvedNativePlugin]) -> Result<(), String> {
    let mut loaded = Vec::with_capacity(plugins.len());
    for plugin in plugins {
        // Messages name the package (what the user typed into Cargo.toml), but
        // the artifact on disk is named after the crate's `[lib].name` - which
        // only defaults to the dash-replaced package name.
        let name = &plugin.package_name;
        let crate_dir = plugin.crate_dir.as_path();
        let dylib = dylib_path(plugin);
        if !dylib.exists() {
            return Err(format!(
                "native plugin '{name}' has no compiled dylib at {}; build it with `cargo build` in {} before entering play",
                dylib.display(),
                crate_dir.display()
            ));
        }
        let loaded_name = app.load_dylib_plugin(&dylib).map_err(|error| {
            format!(
                "load native plugin '{name}' from {}: {error}",
                dylib.display()
            )
        })?;
        loaded.push(loaded_name);
    }

    NativeScriptHost::wire(app, &[])?;
    retain_script_libraries(app, &loaded);
    Ok(())
}

/// Emit the native behaviour manifest for whatever `app` has wired. A world with
/// no native script registry at all writes nothing rather than an empty manifest,
/// so a project that carries only non-script plugins keeps its manifest state.
pub(super) fn write_manifest(app: &App, scripts_dir: &Path) -> Result<(), String> {
    let Some(registry) = NativeScriptHost::registry(app) else {
        return Ok(());
    };
    super::native_manifest::write(&registry, scripts_dir)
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
mod tests {
    use super::*;

    /// The refusal an unbuilt native plugin produces is a cross-crate contract:
    /// the editor shell recognizes it by the phrase pinned here and offers to
    /// build the plugin instead of showing a dead end. The matching side is
    /// `acacia-editor-shell/src/app/play_runtime.rs`; changing this wording
    /// without changing that one silently disables the recovery.
    #[test]
    fn unbuilt_plugin_refusal_carries_the_phrase_the_shell_matches() {
        let plugin = ResolvedNativePlugin {
            key: "ghost".to_owned(),
            package_name: "ghost".to_owned(),
            library_name: "ghost".to_owned(),
            crate_dir: PathBuf::from("/nonexistent/plugins/ghost"),
            cargo_manifest: toml::Value::Table(toml::Table::new()),
        };

        let error = load_and_wire(&mut App::new(), std::slice::from_ref(&plugin))
            .expect_err("a plugin with no compiled dylib must be refused");

        assert!(
            error.contains("has no compiled dylib at"),
            "the shell keys its rebuild offer on this phrase: {error}"
        );
        assert!(
            error.contains("native plugin 'ghost'"),
            "the refusal must name the plugin package: {error}"
        );
        assert!(
            error.contains(&dylib_path(&plugin).display().to_string()),
            "the refusal must name the path that was missing: {error}"
        );
    }
}
