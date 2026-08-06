use std::path::Path;

use acacia_app::{app::DylibRegistry, App};
use acacia_project::native_plugins::ResolvedNativePlugin;
use acacia_runtime::NativeScriptHost;

pub(super) fn setup(
    app: &mut App,
    plugins: &[ResolvedNativePlugin],
    scripts_dir: &Path,
) -> Result<(), String> {
    let mut loaded = Vec::with_capacity(plugins.len());
    for plugin in plugins {
        // Messages name the package (what the user typed into Cargo.toml), but
        // the artifact on disk is named after the crate's `[lib].name` - which
        // only defaults to the dash-replaced package name.
        let name = &plugin.package_name;
        let crate_dir = plugin.crate_dir.as_path();
        let dylib = acacia_dylib::dylib_output_path(crate_dir, &plugin.library_name, "debug");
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
    NativeScriptHost::attach_authored(app)?;
    if let Some(registry) = NativeScriptHost::registry(app) {
        super::native_manifest::write(&registry, scripts_dir)?;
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
